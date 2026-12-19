//! "Recent Clips: only while driving" for the archive.
//!
//! Idea and first implementation by Kamil Keski (Sentry-USB-Rusty #263).
//!
//! archiveloop hands over its list of files to archive. For each RecentClips
//! recording, the front camera's Tesla data decides for all of its cameras:
//! out of Park at any point (Drive, Reverse, Neutral, including stops) keeps
//! it, Park the whole time skips it. Everything else in the list passes
//! through untouched. A RecentClips name that is not a clip is classified by
//! its symlink target, and dropped when that target does not resolve. When
//! the front file cannot be read, telemetry for that minute decides; a source
//! that is provably gone is dropped. Keep only when neither source answers.
//! Every readable recording is checked, including the newest remaining candidate.
//! The newest may have been mid-recording at the snapshot, so a Park or no-data
//! verdict read from it isn't remembered: the complete file is read next run.
//!
//! Cars without Tesla data (older hardware or software) have none in any clip,
//! so a recording with no data is only skipped after this device has observed
//! Tesla data. Remember that evidence across runs, even after its clip is archived.
//!
//! Skipped recordings stay on the archive's list until their snapshot goes, so
//! their verdicts are remembered in a small text file to avoid rereading them
//! every run. RecentClips files don't change once written.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Driving,
    Parked,
    NoData,
}

impl Verdict {
    fn word(self) -> &'static str {
        match self { Verdict::Driving => "driving", Verdict::Parked => "parked", Verdict::NoData => "nodata" }
    }
    fn parse(word: &str) -> Option<Self> {
        match word { "driving" => Some(Verdict::Driving), "parked" => Some(Verdict::Parked), "nodata" => Some(Verdict::NoData), _ => None }
    }
}

/// Reads one front camera file.
pub fn front_verdict(path: &Path) -> anyhow::Result<Verdict> {
    let scan = crate::extract::scan_sei_frames(&path.to_string_lossy())?;
    Ok(if scan.gear_frames == 0 { Verdict::NoData } else if scan.out_of_park_frames > 0 { Verdict::Driving } else { Verdict::Parked })
}

/// One telemetry row used when a clip has no in-clip gear.
/// Odometer is miles. Coordinates are only used when odometer is absent.
#[derive(Clone, Copy, Debug)]
pub struct MotionSample {
    pub ts: i64,
    pub odometer_mi: Option<f64>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

/// Odometer change, in miles, that counts as the car moving during a clip.
const ODO_MOVE_MI: f64 = 0.01;
/// GPS displacement, in meters, that counts as moving when no odometer exists.
const GPS_MOVE_M: f64 = 80.0;
/// GPS displacement at or under this, with the window bracketed, counts as parked.
const GPS_STILL_M: f64 = 40.0;

/// Classify a one-minute clip from telemetry when the file itself has no gear.
///
/// `start`/`end` are unix seconds. Returns `None` when the window is not
/// covered: the caller keeps the safe no-data behavior. Samples must be
/// sorted by `ts`. Movement is measured on `[start-30s, end+30s]` so the
/// next minute is not charged to this clip.
pub fn classify_window(start: i64, end: i64, samples: &[MotionSample]) -> Option<Verdict> {
    if end <= start { return None; }
    let motion: Vec<&MotionSample> = samples.iter().filter(|s| s.ts >= start - 30 && s.ts <= end + 30).collect();
    if motion.len() < 2 { return None; }
    let bracketed = samples.iter().any(|s| s.ts >= start - 90 && s.ts <= start + 30)
        && samples.iter().any(|s| s.ts >= end - 30 && s.ts <= end + 90);
    let odo: Vec<f64> = motion.iter().filter_map(|s| s.odometer_mi).filter(|m| m.is_finite() && *m >= 0.0).collect();
    if odo.len() >= 2 {
        let min = odo.iter().copied().fold(f64::MAX, f64::min);
        let max = odo.iter().copied().fold(f64::MIN, f64::max);
        if max - min > ODO_MOVE_MI { return Some(Verdict::Driving); }
        if bracketed { return Some(Verdict::Parked); }
        return None;
    }
    let gps: Vec<(f64, f64)> = motion.iter().filter_map(|s| match (s.latitude, s.longitude) {
        (Some(lat), Some(lon)) if lat.is_finite() && lon.is_finite() && (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) => Some((lat, lon)),
        _ => None,
    }).collect();
    if gps.len() < 2 { return None; }
    let mut farthest = 0.0_f64;
    for (i, a) in gps.iter().enumerate() {
        for b in gps.iter().skip(i + 1) { farthest = farthest.max(haversine_m(*a, *b)); }
    }
    if farthest > GPS_MOVE_M { return Some(Verdict::Driving); }
    if bracketed && farthest <= GPS_STILL_M { return Some(Verdict::Parked); }
    None
}

fn haversine_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    let r = 6_371_000.0;
    let (lat1, lon1) = (a.0.to_radians(), a.1.to_radians());
    let (lat2, lon2) = (b.0.to_radians(), b.1.to_radians());
    let dlat = lat2 - lat1;
    let dlon = lon2 - lon1;
    let h = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    2.0 * r * h.sqrt().asin()
}

/// Accept the dated snapshot index and flat RecentClips paths.
/// Return the recording path without its camera suffix.
fn recording(line: &str) -> Option<&str> {
    let (dir, name) = line.rsplit_once('/')?;
    let stamp = name.get(..19)?;
    if name.as_bytes().get(19) != Some(&b'-') || !name.ends_with(".mp4") {
        return None;
    }
    chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d_%H-%M-%S").ok()?;
    if dir != "RecentClips" && dir.strip_prefix("RecentClips/")? != &stamp[..10] {
        return None;
    }
    Some(&line[..dir.len() + 1 + stamp.len()])
}

#[derive(Default)]
pub struct Known {
    pub verdicts: BTreeMap<String, Verdict>,
    /// In-clip gear seen on this device. Telemetry verdicts do not set this.
    pub has_data: bool,
    /// Recordings whose verdict came from odometer or GPS, not in-clip gear.
    pub telemetry: BTreeSet<String>,
}

pub struct Outcome {
    pub kept: Vec<String>,
    /// Verdicts to remember: only recordings still on the list.
    pub remembered: Known,
    pub driving: usize,
    pub parked: usize,
    pub no_data: usize,
    pub unsure: usize,
    /// Lines resolved from a symlink target, plus recordings telemetry classified
    /// because the front file could not be read.
    pub resolved: usize,
}

/// `known` is what earlier runs remembered; `read` checks one recording's
/// front file (None when it can't be read).
pub fn select(candidates: &str, known: &Known, mut read: impl FnMut(&str) -> Option<Verdict>) -> Outcome {
    select_tagged(candidates, known, |rec| match read(rec) {
        Some(verdict) => Answer::Gear(verdict),
        None => Answer::Unknown,
    }, |_| None)
}

enum Answer {
    Gear(Verdict),
    /// Front file missing or unreadable; odometer or GPS decided.
    Telemetry(Verdict),
    /// The snapshot or file is provably gone. Drop it, and do not remember a gear verdict.
    Gone,
    /// Neither the clip nor telemetry answered.
    Unknown,
}

enum Row {
    /// Not a RecentClips path. Archive it as before.
    Other,
    /// A RecentClips name that is not a clip and does not resolve.
    Drop,
    Rec(String),
}

fn recent_clips_entry(line: &str) -> bool {
    line.starts_with("RecentClips/")
}

/// The bool is true when the verdict came from telemetry rather than in-clip gear.
fn select_tagged(
    candidates: &str,
    known: &Known,
    mut read: impl FnMut(&str) -> Answer,
    mut resolve: impl FnMut(&str) -> Option<String>,
) -> Outcome {
    let mut rows = Vec::new();
    let mut resolved_targets = 0usize;
    for line in candidates.lines() {
        if let Some(rec) = recording(line) {
            rows.push(Row::Rec(rec.to_owned()));
        } else if recent_clips_entry(line) {
            match resolve(line) {
                Some(rec) => {
                    resolved_targets += 1;
                    rows.push(Row::Rec(rec));
                }
                None => rows.push(Row::Drop),
            }
        } else {
            rows.push(Row::Other);
        }
    }
    let recordings: BTreeSet<&str> = rows.iter().filter_map(|row| match row {
        Row::Rec(rec) => Some(rec.as_str()),
        _ => None,
    }).collect();
    // The newest recording may still have been recording when the snapshot
    // was taken. A Park or no-data verdict read from that partial copy is
    // used for this run but not remembered, so the complete file is read
    // again next run (the car may have pulled away later that minute).
    let newest = recordings.last().copied();
    let mut verdicts = BTreeMap::new();
    let mut remembered = BTreeMap::new();
    let mut remembered_telemetry = BTreeSet::new();
    let mut sei_evidence = false;
    let mut unsure = 0;
    let mut gone = BTreeSet::new();
    let mut telemetry_hits = 0usize;
    for &rec in &recordings {
        let (verdict, fresh, from_telemetry) = match known.verdicts.get(rec) {
            Some(&v) => (Some(v), false, known.telemetry.contains(rec)),
            None => match read(rec) {
                Answer::Gear(v) => (Some(v), true, false),
                Answer::Telemetry(v) => {
                    telemetry_hits += 1;
                    (Some(v), true, true)
                }
                Answer::Gone => {
                    gone.insert(rec);
                    (None, true, false)
                }
                Answer::Unknown => (None, true, false),
            },
        };
        match verdict {
            Some(v) => {
                verdicts.insert(rec, v);
                let keep_memory = !(fresh && Some(rec) == newest && v != Verdict::Driving);
                if keep_memory {
                    remembered.insert(rec.to_owned(), v);
                    if from_telemetry { remembered_telemetry.insert(rec.to_owned()); }
                }
                if !from_telemetry && v != Verdict::NoData { sei_evidence = true; }
            }
            None if gone.contains(rec) => {}
            None => unsure += 1,
        }
    }
    let car_has_data = known.has_data || sei_evidence;
    let keep = |rec: &str| {
        if gone.contains(rec) { return false; }
        match verdicts.get(rec) {
            None | Some(Verdict::Driving) => true,
            Some(Verdict::Parked) => false,
            Some(Verdict::NoData) => !car_has_data,
        }
    };
    let kept = candidates.lines().zip(rows.iter()).filter_map(|(line, row)| {
        let keep_line = match row {
            Row::Other => true,
            Row::Drop => false,
            Row::Rec(rec) => keep(rec),
        };
        keep_line.then(|| line.to_owned())
    }).collect();
    let count = |want| verdicts.values().filter(|&&v| v == want).count();
    Outcome {
        kept,
        remembered: Known { verdicts: remembered, has_data: car_has_data, telemetry: remembered_telemetry },
        driving: count(Verdict::Driving), parked: count(Verdict::Parked), no_data: count(Verdict::NoData), unsure,
        resolved: resolved_targets + telemetry_hits,
    }
}

const HAS_DATA_MARKER: &str = "# tesla-data-seen";

fn read_known(path: &Path) -> Known {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut verdicts = BTreeMap::new();
    let mut telemetry = BTreeSet::new();
    for line in text.lines() {
        let Some((rec, word)) = line.split_once(' ') else { continue };
        let (base, from_telemetry) = match word.strip_suffix("-telemetry") {
            Some(base) => (base, true),
            None => (word, false),
        };
        let Some(verdict) = Verdict::parse(base) else { continue };
        if from_telemetry { telemetry.insert(rec.to_owned()); }
        verdicts.insert(rec.to_owned(), verdict);
    }
    // Old cache files have no marker, but their gear verdicts are still evidence.
    // A parked-telemetry line is not: that clip had no in-clip gear.
    let has_data = text.lines().any(|line| line == HAS_DATA_MARKER)
        || verdicts.iter().any(|(rec, v)| *v != Verdict::NoData && !telemetry.contains(rec));
    Known { verdicts, has_data, telemetry }
}

fn verdict_word(rec: &str, verdict: Verdict, telemetry: &BTreeSet<String>) -> &'static str {
    match (verdict, telemetry.contains(rec)) {
        (Verdict::Driving, true) => "driving-telemetry",
        (Verdict::Parked, true) => "parked-telemetry",
        _ => verdict.word(),
    }
}

fn classify_recording(rec: &str, samples: &[MotionSample]) -> Option<Verdict> {
    let (start, end) = crate::aggregate_telemetry::window_for_route_file(rec)?;
    classify_window(start, end, samples)
}

fn load_motion(path: &Path) -> Vec<MotionSample> {
    let Ok(conn) = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) else { return Vec::new() };
    let _ = conn.busy_timeout(std::time::Duration::from_secs(3));
    let _ = conn.pragma_update(None, "query_only", true);
    if let Some(rows) = query_motion(&conn, true) { return rows; }
    query_motion(&conn, false).unwrap_or_default()
}

fn query_motion(conn: &Connection, with_gps: bool) -> Option<Vec<MotionSample>> {
    let sql = if with_gps {
        "SELECT ts, odometer_mi, latitude, longitude FROM telemetry_samples ORDER BY ts"
    } else {
        "SELECT ts, odometer_mi, NULL, NULL FROM telemetry_samples ORDER BY ts"
    };
    let mut stmt = conn.prepare(sql).ok()?;
    let rows = stmt.query_map([], |row| {
        Ok(MotionSample { ts: row.get(0)?, odometer_mi: row.get(1)?, latitude: row.get(2)?, longitude: row.get(3)? })
    }).ok()?;
    let mut out = Vec::new();
    for row in rows { out.push(row.ok()?); }
    Some(out)
}

/// The `filter-recent-driving` command. Writes the filtered list to `output`
/// and returns a one-line summary for the archive log.
pub fn filter_file(root: &Path, input: &Path, output: &Path, remember: &Path) -> anyhow::Result<String> {
    let db = PathBuf::from(crate::db::DEFAULT_DATA_PATH);
    filter_file_with(root, input, output, remember, if db.is_file() { Some(db.as_path()) } else { None })
}

fn filter_file_with(root: &Path, input: &Path, output: &Path, remember: &Path, db: Option<&Path>) -> anyhow::Result<String> {
    anyhow::ensure!(input != output, "input and output must differ");
    let candidates = std::fs::read_to_string(input)?;
    let motion = db.map(load_motion).unwrap_or_default();
    // A cached nodata line is not final. It may be from before this check
    // consulted telemetry, or from a minute that had no samples yet. Ask again.
    // A clip that is still unclassified is written back as nodata.
    let mut known = read_known(remember);
    let retry: Vec<String> = known.verdicts.iter()
        .filter(|(rec, verdict)| **verdict == Verdict::NoData && !known.telemetry.contains(*rec))
        .map(|(rec, _)| (*rec).clone())
        .collect();
    for rec in retry { known.verdicts.remove(&rec); }
    let outcome = select_tagged(&candidates, &known, |rec| {
        let front = root.join(format!("{rec}-front.mp4"));
        match front_verdict(&front) {
            Ok(v @ Verdict::Driving) | Ok(v @ Verdict::Parked) => Answer::Gear(v),
            Ok(Verdict::NoData) => match classify_recording(rec, &motion) {
                Some(v) => Answer::Telemetry(v),
                None => Answer::Gear(Verdict::NoData),
            },
            Err(_) if source_is_gone(&front) => Answer::Gone,
            Err(_) => match classify_recording(rec, &motion) {
                Some(v) => Answer::Telemetry(v),
                None => Answer::Unknown,
            },
        }
    }, |line| resolve_recent_target(root, line));
    let mut list = outcome.kept.join("\n");
    if !list.is_empty() { list.push('\n') }
    std::fs::write(output, list)?;
    // Best effort: losing this file requires relearning whether the car emits data.
    let mut lines = if outcome.remembered.has_data { format!("{HAS_DATA_MARKER}\n") } else { String::new() };
    lines.extend(outcome.remembered.verdicts.iter().map(|(rec, v)| {
        format!("{rec} {}\n", verdict_word(rec, *v, &outcome.remembered.telemetry))
    }));
    let tmp = remember.with_extension("tmp");
    if std::fs::write(&tmp, lines).is_ok() { let _ = std::fs::rename(&tmp, remember); }
    let skipped = candidates.lines().count() - outcome.kept.len();
    Ok(format!("Recent Clips: {} driving, {} parked, {} without Tesla data, {} kept to be safe, {} resolved by target or telemetry; skipping {skipped} files",
        outcome.driving, outcome.parked, outcome.no_data, outcome.unsure, outcome.resolved))
}

/// A RecentClips name that is not itself a clip: use the symlink target's file name.
fn resolve_recent_target(root: &Path, line: &str) -> Option<String> {
    let target = std::fs::read_link(root.join(line)).ok()?;
    if let Some(rec) = target.to_str().and_then(|text| text.rfind("RecentClips/").and_then(|idx| recording(&text[idx..]))) {
        return Some(rec.to_owned());
    }
    let name = target.file_name()?.to_str()?;
    let (dir, _) = line.rsplit_once('/')?;
    recording(&format!("{dir}/{name}")).map(str::to_owned)
}

/// True only when the file is missing and its snapshot is provably gone,
/// matching archiveloop's `classify_missing_entries`. An unmounted
/// `/backingfiles` proves nothing, so the caller can still ask telemetry.
fn source_is_gone(path: &Path) -> bool {
    if std::fs::metadata(path).is_ok() {
        return false;
    }
    let Ok(target) = std::fs::read_link(path) else { return false };
    let text = target.to_string_lossy();
    let Some(rest) = text.strip_prefix("/backingfiles/snapshots/").or_else(|| text.strip_prefix("/tmp/snapshots/")) else {
        return false;
    };
    if !backingfiles_mounted() {
        return false;
    }
    let snap = rest.split('/').next().unwrap_or("");
    if snap.is_empty() {
        return false;
    }
    let snap_dir = Path::new("/backingfiles/snapshots").join(snap);
    if !snap_dir.is_dir() {
        return true;
    }
    if snap_dir.join("mnt/TeslaCam").is_dir() {
        return std::fs::metadata(path).is_err_and(|err| err.kind() == std::io::ErrorKind::NotFound);
    }
    false
}

fn backingfiles_mounted() -> bool {
    std::fs::read_to_string("/proc/self/mounts")
        .map(|text| text.contains(" /backingfiles "))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(ts: &str) -> String { format!("RecentClips/2026-11-09/2026-11-09_{ts}") }
    fn cams(ts: &str) -> String {
        ["front", "back", "left_repeater", "right_repeater", "left_pillar", "right_pillar"].iter()
            .map(|c| format!("{}-{c}.mp4\n", rec(ts))).collect()
    }
    fn run(list: &str, verdicts: &[(&str, Option<Verdict>)]) -> Outcome {
        let map: BTreeMap<String, Option<Verdict>> = verdicts.iter().map(|(ts, v)| (rec(ts), *v)).collect();
        select(list, &Known::default(), |r| *map.get(r).expect("only listed recordings are read"))
    }
    fn kept_recordings(outcome: &Outcome) -> BTreeSet<String> {
        outcome.kept.iter().filter_map(|l| recording(l).map(str::to_owned)).collect()
    }
    fn mp4(gear: Option<u8>) -> Vec<u8> {
        // No GPS or speed: a Tesla SEI gear is sufficient; a video NAL has no SEI.
        let nal = match gear { Some(0) => vec![0x06, 0x05, 0, 0x42, 0x69, 0x08, 1, 0x80], Some(g) => vec![0x06, 0x05, 0, 0x42, 0x69, 0x08, 1, 0x10, g, 0x80], None => vec![0x65, 0x80] };
        let mut bytes = ((12 + nal.len()) as u32).to_be_bytes().to_vec();
        bytes.extend(b"mdat");
        bytes.extend((nal.len() as u32).to_be_bytes());
        bytes.extend(nal);
        bytes
    }

    #[test]
    fn driving_keeps_every_camera_and_parked_is_skipped() {
        let list = format!("SentryClips/event/front.mp4\nSavedClips/event/front.mp4\nTeslaTrackMode/event/front.mp4\n{}{}", cams("10-00-00"), cams("10-01-00"));
        let out = run(&list, &[("10-00-00", Some(Verdict::Driving)), ("10-01-00", Some(Verdict::Parked))]);
        assert_eq!(kept_recordings(&out), [rec("10-00-00")].into());
        assert_eq!(out.kept.len(), 9, "all six driving cameras and all other categories pass through");
    }

    #[test]
    fn newest_candidate_is_checked_and_parked_backlog_never_drains() {
        let list = format!("{}{}{}", cams("10-00-00"), cams("10-01-00"), cams("10-02-00"));
        let mut reads = 0;
        let first = select(&list, &Known::default(), |_| { reads += 1; Some(Verdict::Parked) });
        assert_eq!(reads, 3);
        assert!(first.kept.is_empty());
        let mut known = first.remembered;
        for _ in 0..3 {
            // Older Park verdicts are cached; only the newest is read again.
            let out = select(&list, &known, |r| { assert_eq!(r, rec("10-02-00")); Some(Verdict::Parked) });
            assert!(out.kept.is_empty());
            known = out.remembered;
        }
    }

    #[test]
    fn a_park_verdict_from_the_newest_recording_is_not_remembered() {
        // Snapshot taken mid-recording: the partial newest clip is all Park.
        let first = run(&(cams("10-00-00") + &cams("10-01-00")), &[("10-00-00", Some(Verdict::Driving)), ("10-01-00", Some(Verdict::Parked))]);
        assert_eq!(kept_recordings(&first), [rec("10-00-00")].into());
        assert!(!first.remembered.verdicts.contains_key(&rec("10-01-00")));
        // Next run the complete file shows the car pulled away: archive it.
        let next = select(&(cams("10-01-00") + &cams("10-02-00")), &first.remembered, |r| {
            Some(if r == rec("10-01-00") { Verdict::Driving } else { Verdict::Parked })
        });
        assert_eq!(kept_recordings(&next), [rec("10-01-00")].into());
        assert_eq!(next.remembered.verdicts.get(&rec("10-01-00")), Some(&Verdict::Driving));
    }

    #[test]
    fn unreadable_front_files_are_kept_and_retried() {
        let list = cams("10-00-00");
        let out = run(&list, &[("10-00-00", None)]);
        assert_eq!(out.kept.len(), 6);
        assert!(out.remembered.verdicts.is_empty());
        let retry = select(&list, &out.remembered, |_| Some(Verdict::Parked));
        assert!(retry.kept.is_empty());
    }

    #[test]
    fn no_data_is_kept_until_gear_has_been_seen() {
        let list = format!("{}{}", cams("10-00-00"), cams("10-01-00"));
        let with_data = run(&list, &[("10-00-00", Some(Verdict::NoData)), ("10-01-00", Some(Verdict::Driving))]);
        assert_eq!(kept_recordings(&with_data), [rec("10-01-00")].into());
        let old_car = run(&list, &[("10-00-00", Some(Verdict::NoData)), ("10-01-00", Some(Verdict::NoData))]);
        assert_eq!(old_car.kept.len(), 12);
        assert!(!old_car.remembered.has_data);
        let again = select(&list, &old_car.remembered, |r| { assert_eq!(r, rec("10-01-00"), "reuse older no-data evidence"); Some(Verdict::NoData) });
        assert_eq!(again.kept.len(), 12);
    }

    #[test]
    fn no_data_stays_skipped_after_driving_candidates_are_archived() {
        let first = run(&(cams("10-00-00") + &cams("10-01-00")), &[("10-00-00", Some(Verdict::NoData)), ("10-01-00", Some(Verdict::Driving))]);
        let second = select(&cams("10-00-00"), &first.remembered, |_| panic!("reuse cached evidence"));
        assert!(second.kept.is_empty());
        assert!(second.remembered.has_data);
        assert_eq!(second.remembered.verdicts.len(), 1, "archived clip is pruned");
        let empty = select("", &second.remembered, |_| panic!("empty list"));
        assert!(empty.remembered.verdicts.is_empty());
        let later = select(&cams("11-00-00"), &empty.remembered, |_| Some(Verdict::NoData));
        assert!(later.kept.is_empty(), "capability evidence outlives all old candidates");
    }

    #[test]
    fn old_text_cache_preserves_capability_when_stale_entries_drop() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("checked");
        std::fs::write(&path, format!("{} parked\n", rec("08-00-00"))).unwrap();
        let known = read_known(&path);
        let out = select(&(cams("10-00-00") + &cams("10-01-00")), &known, |_| Some(Verdict::NoData));
        assert!(out.kept.is_empty());
        assert!(out.remembered.has_data);
        assert_eq!(out.remembered.verdicts.keys().cloned().collect::<Vec<_>>(), [rec("10-00-00")]);
    }

    #[test]
    fn filter_file_checks_dated_fronts_and_remembers_data_across_restarts() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("RecentClips/2026-11-09")).unwrap();
        let mut list = String::new();
        for (ts, gear) in [("10-00-00", Some(1)), ("10-01-00", Some(2)), ("10-02-00", Some(3)), ("10-03-00", Some(0)), ("10-04-00", None)] {
            std::fs::write(dir.path().join(format!("{}-front.mp4", rec(ts))), mp4(gear)).unwrap();
            list.push_str(&cams(ts));
        }
        let (input, output, remember) = (dir.path().join("in"), dir.path().join("out"), dir.path().join("checked"));
        std::fs::write(&input, list).unwrap();
        let summary = filter_file(dir.path(), &input, &output, &remember).unwrap();
        assert_eq!(std::fs::read_to_string(&output).unwrap(), cams("10-00-00") + &cams("10-01-00") + &cams("10-02-00"));
        assert!(summary.contains("3 driving, 1 parked, 1 without Tesla data"), "{summary}");
        // Next run: only the no-SEI recording still needs an archive decision.
        std::fs::write(&input, cams("10-04-00")).unwrap();
        filter_file(dir.path(), &input, &output, &remember).unwrap();
        assert!(std::fs::read_to_string(&output).unwrap().is_empty());
        let known = read_known(&remember);
        assert!(known.has_data);
        assert!(known.verdicts.is_empty(), "the newest recording's no-data verdict is read again next run");
        assert!(std::fs::read_to_string(&remember).unwrap().starts_with(HAS_DATA_MARKER));
        // The front stays authoritative when only a repeater remains a candidate.
        std::fs::write(&input, format!("{}-right_repeater.mp4\n", rec("10-03-00"))).unwrap();
        filter_file(dir.path(), &input, &output, &remember).unwrap();
        assert!(std::fs::read_to_string(&output).unwrap().is_empty());
    }

    #[test]
    fn metadata_free_old_car_and_missing_fronts_are_kept_on_disk_path() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("RecentClips/2026-11-09")).unwrap();
        std::fs::write(dir.path().join(format!("{}-front.mp4", rec("10-00-00"))), mp4(None)).unwrap();
        let (input, output, remember) = (dir.path().join("in"), dir.path().join("out"), dir.path().join("checked"));
        let list = cams("10-00-00") + &cams("10-01-00"); // second front absent
        std::fs::write(&input, &list).unwrap();
        filter_file(dir.path(), &input, &output, &remember).unwrap();
        assert_eq!(std::fs::read_to_string(output).unwrap(), list);
        assert!(!read_known(&remember).has_data);
    }

    #[test]
    fn dated_and_flat_paths_are_recognized_but_unrelated_paths_are_not() {
        for dir in ["RecentClips", "RecentClips/2026-11-09"] {
            let rec = format!("{dir}/2026-11-09_10-00-00");
            assert_eq!(recording(&format!("{rec}-front.mp4")), Some(rec.as_str()));
            let list = format!("{rec}-front.mp4\n{rec}-right_repeater.mp4\n");
            let out = select(&list, &Known::default(), |r| { assert_eq!(r, rec); Some(Verdict::Parked) });
            assert!(out.kept.is_empty());
        }
        for other in ["SavedClips/2026-11-09_10-00-00/2026-11-09_10-00-00-front.mp4", "RecentClips/../2026-11-09_10-00-00-front.mp4", "RecentClips/x.mp4", "RecentClips/sub/2026-11-09_10-00-00-front.mp4", "RecentClips/2026-11-08/2026-11-09_10-00-00-front.mp4", "RecentClips/2026-99-99_10-00-00-front.mp4"] {
            assert_eq!(recording(other), None, "{other}");
        }
    }

    fn at(ts: i64, odo: Option<f64>) -> MotionSample {
        MotionSample { ts, odometer_mi: odo, latitude: None, longitude: None }
    }

    #[test]
    fn flat_odometer_across_a_gearless_clip_is_parked() {
        let start = 1_700_000_000;
        let samples = [at(start - 10, Some(100.0)), at(start + 50, Some(100.004))];
        assert_eq!(classify_window(start, start + 60, &samples), Some(Verdict::Parked));
    }

    #[test]
    fn odometer_increase_across_a_gearless_clip_is_driving() {
        let start = 1_700_000_000;
        let samples = [at(start, Some(100.0)), at(start + 45, Some(100.2))];
        assert_eq!(classify_window(start, start + 60, &samples), Some(Verdict::Driving));
    }

    #[test]
    fn a_single_sample_or_a_window_that_misses_the_end_stays_unclassified() {
        let start = 1_700_000_000;
        assert_eq!(classify_window(start, start + 60, &[at(start + 10, Some(100.0))]), None);
        let early = [at(start, Some(100.0)), at(start + 10, Some(100.0))];
        assert_eq!(classify_window(start, start + 60, &early), None);
    }

    #[test]
    fn gps_movement_classifies_when_odometer_is_absent() {
        let start = 1_700_000_000;
        let still_a = MotionSample { ts: start, odometer_mi: None, latitude: Some(40.0), longitude: Some(-74.0) };
        let still_b = MotionSample { ts: start + 50, odometer_mi: None, latitude: Some(40.0001), longitude: Some(-74.0) };
        assert_eq!(classify_window(start, start + 60, &[still_a, still_b]), Some(Verdict::Parked));
        let moved = MotionSample { ts: start + 50, odometer_mi: None, latitude: Some(40.01), longitude: Some(-74.0) };
        assert_eq!(classify_window(start, start + 60, &[still_a, moved]), Some(Verdict::Driving));
    }

    #[test]
    fn gearless_clips_follow_odometer_and_a_gap_stays_archived() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("RecentClips/2026-11-09")).unwrap();
        for ts in ["10-00-00", "10-01-00", "10-02-00"] {
            std::fs::write(dir.path().join(format!("{}-front.mp4", rec(ts))), mp4(None)).unwrap();
        }
        let db_path = dir.path().join("drive-data.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch("CREATE TABLE telemetry_samples (ts INTEGER PRIMARY KEY, odometer_mi REAL, latitude REAL, longitude REAL);").unwrap();
        let parked = rec("10-00-00");
        let driving = rec("10-01-00");
        let (p0, p1) = crate::aggregate_telemetry::window_for_route_file(&parked).unwrap();
        let (d0, d1) = crate::aggregate_telemetry::window_for_route_file(&driving).unwrap();
        for (ts, odo) in [(p0, 10.0), (p1 - 5, 10.0), (d0, 10.0), (d1 - 5, 10.4)] {
            conn.execute("INSERT INTO telemetry_samples (ts, odometer_mi) VALUES (?1, ?2)", rusqlite::params![ts, odo]).unwrap();
        }
        let list = cams("10-00-00") + &cams("10-01-00") + &cams("10-02-00");
        let (input, output, remember) = (dir.path().join("in"), dir.path().join("out"), dir.path().join("checked"));
        std::fs::write(&input, &list).unwrap();
        let summary = filter_file_with(dir.path(), &input, &output, &remember, Some(&db_path)).unwrap();
        let kept = std::fs::read_to_string(&output).unwrap();
        assert!(!kept.contains("10-00-00"), "flat odometer is parked and skipped: {kept}");
        assert!(kept.contains("10-01-00"), "moving odometer is archived");
        assert!(kept.contains("10-02-00"), "a minute with no telemetry is still archived");
        assert!(summary.contains("1 driving, 1 parked, 1 without Tesla data"), "{summary}");
        let known = read_known(&remember);
        assert!(!known.has_data, "telemetry must not count as in-clip gear");
        let cache = std::fs::read_to_string(&remember).unwrap();
        assert!(cache.contains("parked-telemetry"), "{cache}");
        assert!(cache.contains("driving-telemetry"), "{cache}");
        assert!(!cache.contains("# tesla-data-seen"));
    }

    #[test]
    fn a_cached_nodata_clip_is_reclassified_when_telemetry_covers_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("RecentClips/2026-11-09")).unwrap();
        for ts in ["10-00-00", "10-01-00"] {
            std::fs::write(dir.path().join(format!("{}-front.mp4", rec(ts))), mp4(None)).unwrap();
        }
        let db_path = dir.path().join("drive-data.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch("CREATE TABLE telemetry_samples (ts INTEGER PRIMARY KEY, odometer_mi REAL, latitude REAL, longitude REAL);").unwrap();
        let parked = rec("10-00-00");
        let (start, end) = crate::aggregate_telemetry::window_for_route_file(&parked).unwrap();
        for (ts, odo) in [(start, 10.0_f64), (end - 5, 10.0)] {
            conn.execute("INSERT INTO telemetry_samples (ts, odometer_mi) VALUES (?1, ?2)", rusqlite::params![ts, odo]).unwrap();
        }
        let (input, output, remember) = (dir.path().join("in"), dir.path().join("out"), dir.path().join("checked"));
        std::fs::write(&remember, format!("{parked} nodata\n")).unwrap();
        std::fs::write(&input, format!("{}{}", cams("10-00-00"), cams("10-01-00"))).unwrap();
        filter_file_with(dir.path(), &input, &output, &remember, Some(&db_path)).unwrap();
        let kept = std::fs::read_to_string(&output).unwrap();
        assert!(!kept.contains("10-00-00"), "cached nodata is parked once telemetry covers it: {kept}");
        assert!(kept.contains("10-01-00"), "a later minute with no telemetry is still archived");
        let cache = std::fs::read_to_string(&remember).unwrap();
        assert!(cache.contains("parked-telemetry"), "{cache}");
    }

    fn link_junk(dir: &Path, ts: &str, gear: Option<u8>) {
        let folder = dir.join("RecentClips/2026-11-09");
        std::fs::create_dir_all(&folder).unwrap();
        let real = format!("2026-11-09_{ts}-front.mp4");
        std::fs::write(folder.join(&real), mp4(gear)).unwrap();
        std::os::unix::fs::symlink(&real, folder.join("CuKgeGDO")).unwrap();
    }

    #[test]
    fn a_junk_named_symlink_follows_its_target() {
        let dir = tempfile::tempdir().unwrap();
        let (input, output, remember) = (dir.path().join("in"), dir.path().join("out"), dir.path().join("checked"));
        link_junk(dir.path(), "10-00-00", Some(1));
        std::fs::write(&input, "RecentClips/2026-11-09/CuKgeGDO\n").unwrap();
        let driving = filter_file(dir.path(), &input, &output, &remember).unwrap();
        assert_eq!(std::fs::read_to_string(&output).unwrap(), "RecentClips/2026-11-09/CuKgeGDO\n");
        assert!(driving.contains("1 resolved by target or telemetry"), "{driving}");

        std::fs::remove_file(dir.path().join("RecentClips/2026-11-09/CuKgeGDO")).unwrap();
        link_junk(dir.path(), "10-01-00", Some(0));
        std::fs::write(&input, "RecentClips/2026-11-09/CuKgeGDO\n").unwrap();
        let parked = filter_file(dir.path(), &input, &output, &remember).unwrap();
        assert!(std::fs::read_to_string(&output).unwrap().is_empty(), "{parked}");

        std::fs::remove_file(dir.path().join("RecentClips/2026-11-09/CuKgeGDO")).unwrap();
        std::os::unix::fs::symlink("not-a-clip", dir.path().join("RecentClips/2026-11-09/CuKgeGDO")).unwrap();
        std::fs::write(&input, "RecentClips/2026-11-09/CuKgeGDO\n").unwrap();
        filter_file(dir.path(), &input, &output, &remember).unwrap();
        assert!(std::fs::read_to_string(&output).unwrap().is_empty(), "an unresolvable name is dropped");
    }

    fn motion_db(dir: &Path, rec_path: &str, odo_end: f64) -> PathBuf {
        let db_path = dir.join("drive-data.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch("CREATE TABLE telemetry_samples (ts INTEGER PRIMARY KEY, odometer_mi REAL, latitude REAL, longitude REAL);").unwrap();
        let (start, end) = crate::aggregate_telemetry::window_for_route_file(rec_path).unwrap();
        for (ts, odo) in [(start, 10.0_f64), (end - 5, odo_end)] {
            conn.execute("INSERT INTO telemetry_samples (ts, odometer_mi) VALUES (?1, ?2)", rusqlite::params![ts, odo]).unwrap();
        }
        db_path
    }

    #[test]
    fn an_unreadable_front_file_follows_telemetry_or_stays() {
        let parked_dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(parked_dir.path().join("RecentClips/2026-11-09")).unwrap();
        let db = motion_db(parked_dir.path(), &rec("10-00-00"), 10.0);
        let (input, output, remember) = (parked_dir.path().join("in"), parked_dir.path().join("out"), parked_dir.path().join("checked"));
        // A later real clip keeps this minute from being the newest, so the
        // parked telemetry verdict is allowed into the cache.
        std::fs::write(parked_dir.path().join(format!("{}-front.mp4", rec("10-01-00"))), mp4(Some(1))).unwrap();
        std::fs::write(&input, cams("10-00-00") + &cams("10-01-00")).unwrap();
        let parked = filter_file_with(parked_dir.path(), &input, &output, &remember, Some(&db)).unwrap();
        let parked_kept = std::fs::read_to_string(&output).unwrap();
        assert!(!parked_kept.contains("10-00-00"), "{parked_kept}");
        assert!(parked_kept.contains("10-01-00"));
        assert!(parked.contains("resolved by target or telemetry"), "{parked}");
        assert!(std::fs::read_to_string(&remember).unwrap().contains("parked-telemetry"));

        let driving_dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(driving_dir.path().join("RecentClips/2026-11-09")).unwrap();
        let db = motion_db(driving_dir.path(), &rec("10-00-00"), 10.4);
        let (input, output, remember) = (driving_dir.path().join("in"), driving_dir.path().join("out"), driving_dir.path().join("checked"));
        std::fs::write(&input, cams("10-00-00")).unwrap();
        let driving = filter_file_with(driving_dir.path(), &input, &output, &remember, Some(&db)).unwrap();
        assert_eq!(std::fs::read_to_string(&output).unwrap(), cams("10-00-00"));
        assert!(driving.contains("1 resolved by target or telemetry"), "{driving}");

        let quiet = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(quiet.path().join("RecentClips/2026-11-09")).unwrap();
        let (input, output, remember) = (quiet.path().join("in"), quiet.path().join("out"), quiet.path().join("checked"));
        std::fs::write(&input, cams("10-00-00")).unwrap();
        let kept = filter_file_with(quiet.path(), &input, &output, &remember, None).unwrap();
        assert_eq!(std::fs::read_to_string(&output).unwrap(), cams("10-00-00"));
        assert!(kept.contains("1 kept to be safe"), "{kept}");
        assert!(kept.contains("0 resolved by target or telemetry"), "{kept}");
    }
}
