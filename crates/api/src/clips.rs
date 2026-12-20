//! Clip listing and telemetry.

use std::path::Path;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};

use crate::router::AppState;

const TESLACAM_DIR: &str = "/mutable/TeslaCam";

#[derive(Deserialize)]
pub struct ClipParams {
    category: Option<String>,
    limit: Option<usize>,
    before: Option<String>,
    /// `1` returns day summaries without file names. The viewer asks for one
    /// day when that day is opened.
    summary: Option<String>,
    /// One dated folder (`YYYY-MM-DD` or an event folder). Returns its files.
    day: Option<String>,
}

#[derive(Serialize)]
struct ClipEntry {
    date: String,
    path: String,
    files: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    event: Option<EventMeta>,
    /// Distinct one-minute clips in this folder. Set on a summary row.
    #[serde(skip_serializing_if = "Option::is_none")]
    minutes: Option<u32>,
    /// Sentry event folders whose name starts with this day.
    #[serde(skip_serializing_if = "Option::is_none")]
    sentry: Option<u32>,
    /// Saved event folders whose name starts with this day.
    #[serde(skip_serializing_if = "Option::is_none")]
    saved: Option<u32>,
    /// Lock and door state recorded when Sentry context is turned on.
    #[serde(skip_serializing_if = "Option::is_none")]
    context: Option<serde_json::Value>,
}

#[derive(Serialize, Deserialize)]
struct EventMeta {
    #[serde(skip_serializing_if = "Option::is_none")]
    timestamp: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    city: Option<String>,
    /// Often written as an empty string; passed through as-is.
    #[serde(skip_serializing_if = "Option::is_none")]
    street: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    camera: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    latitude: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    longitude: Option<String>,
}

/// Read a `RecentClips/`, `SavedClips/`, or `SentryClips/` directory and return
/// its dated subfolders, newest first.
///
/// All three categories share this layout under `/mutable/TeslaCam`: the
/// snapshot symlink builder (`sentryusb_gadget::snapshot`) date-buckets the
/// car's flat RecentClips files into `YYYY-MM-DD/` folders, matching the
/// `YYYY-MM-DD_HH-MM-SS/` event folders SavedClips/SentryClips already use.
/// `path().is_dir()` follows symlinks — required, since each entry is a
/// symlink into a reflink snapshot.
fn enumerate_event_dirs(base: &Path) -> Vec<String> {
    let mut dirs: Vec<String> = match std::fs::read_dir(base) {
        Ok(entries) => entries
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect(),
        Err(_) => return Vec::new(),
    };
    dirs.sort_by(|a, b| b.cmp(a));
    dirs
}

/// A clip folder name the viewer may ask for. Dates and event timestamps only.
fn safe_clip_dir(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

const CAMERA_SUFFIXES: &[&str] = &[
    "-front.mp4",
    "-back.mp4",
    "-left_repeater.mp4",
    "-right_repeater.mp4",
    "-left_pillar.mp4",
    "-right_pillar.mp4",
];

/// `2026-12-16_14-30-00` from `2026-12-16_14-30-00-left_repeater.mp4`.
fn clip_stamp(name: &str) -> Option<&str> {
    CAMERA_SUFFIXES
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .filter(|stamp| stamp.len() >= 19)
}

fn clip_minutes(files: &[String]) -> u32 {
    let mut stamps = std::collections::HashSet::new();
    for name in files {
        if let Some(stamp) = clip_stamp(name) {
            stamps.insert(stamp);
        }
    }
    stamps.len() as u32
}

/// Count event folders by the `YYYY-MM-DD` they start with.
fn event_counts_by_day(teslacam_dir: &Path, category: &str) -> std::collections::HashMap<String, u32> {
    let mut counts = std::collections::HashMap::new();
    let Ok(entries) = std::fs::read_dir(teslacam_dir.join(category)) else {
        return counts;
    };
    for entry in entries.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.len() >= 10 && name.as_bytes().get(4) == Some(&b'-') && name.as_bytes().get(7) == Some(&b'-') {
            *counts.entry(name[..10].to_string()).or_insert(0) += 1;
        }
    }
    counts
}

fn mp4_names(dir: &Path) -> Vec<String> {
    let mut files = Vec::new();
    if let Ok(items) = std::fs::read_dir(dir) {
        for item in items.flatten() {
            let name = item.file_name().to_string_lossy().to_string();
            if name.ends_with(".mp4") {
                files.push(name);
            }
        }
    }
    files.sort();
    files
}

/// Build Viewer JSON for one category of dated clip folders.
///
/// `summary` omits file names (a Recent day can hold thousands) and adds
/// minutes plus Sentry/Saved counts. `day` returns that one folder's files.
fn list_clips_in(
    teslacam_dir: &Path,
    category: &str,
    limit: usize,
    before: Option<&str>,
    day: Option<&str>,
    summary: bool,
) -> serde_json::Value {
    let base = teslacam_dir.join(category);
    if !base.exists() {
        return serde_json::json!([{
            "name": category,
            "clips": [],
            "hasMore": false,
        }]);
    }

    let mut event_dirs = enumerate_event_dirs(&base);
    if let Some(day) = day {
        event_dirs.retain(|d| d == day);
    } else if let Some(before) = before {
        event_dirs.retain(|d| d.as_str() < before);
    }
    let has_more = day.is_none() && event_dirs.len() > limit;
    if day.is_none() {
        event_dirs.truncate(limit);
    }

    let (sentry_days, saved_days) = if summary {
        (
            event_counts_by_day(teslacam_dir, "SentryClips"),
            event_counts_by_day(teslacam_dir, "SavedClips"),
        )
    } else {
        (std::collections::HashMap::new(), std::collections::HashMap::new())
    };

    let mut entries = Vec::with_capacity(event_dirs.len());
    for dir_name in event_dirs {
        let dir_path = base.join(&dir_name);
        let files = mp4_names(&dir_path);
        let event = std::fs::read_to_string(dir_path.join("event.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<EventMeta>(&s).ok());
        let (minutes, sentry, saved, listed) = if summary && day.is_none() {
            let day_key = if dir_name.len() >= 10 { &dir_name[..10] } else { dir_name.as_str() };
            (
                Some(clip_minutes(&files)),
                Some(*sentry_days.get(day_key).unwrap_or(&0)),
                Some(*saved_days.get(day_key).unwrap_or(&0)),
                Vec::new(),
            )
        } else {
            (None, None, None, files)
        };

        let context = if category == "SentryClips" { sentry_context_for(&dir_name) } else { None };
        entries.push(ClipEntry {
            date: dir_name.clone(),
            path: format!("/TeslaCam/{}/{}", category, dir_name),
            files: listed,
            event,
            minutes,
            sentry,
            saved,
            context,
        });
    }

    serde_json::json!([{
        "name": category,
        "clips": entries,
        "hasMore": has_more,
    }])
}

/// Nearest lock and door reading within ten minutes of the event folder.
/// The file holds no coordinates.
fn sentry_context_for(dir_name: &str) -> Option<serde_json::Value> {
    let event_ts = chrono::NaiveDateTime::parse_from_str(dir_name, "%Y-%m-%d_%H-%M-%S").ok()?.and_utc().timestamp();
    let text = std::fs::read_to_string("/mutable/sentryusb-sentry-context.jsonl").ok()?;
    let mut best: Option<(i64, serde_json::Value)> = None;
    for line in text.lines() {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        let Some(ts) = value.get("ts").and_then(|v| v.as_i64()) else { continue };
        let delta = (ts - event_ts).abs();
        if delta > 600 { continue }
        if best.as_ref().is_none_or(|(seen, _)| delta < *seen) {
            best = Some((delta, serde_json::json!({
                "locked": value.get("locked").cloned().unwrap_or(serde_json::Value::Null),
                "door_open": value.get("door_open").cloned().unwrap_or(serde_json::Value::Null),
            })));
        }
    }
    best.map(|(_, value)| value)
}

fn stamp_unix(stamp: &str) -> Option<i64> {
    chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d_%H-%M-%S")
        .ok()
        .map(|time| time.and_utc().timestamp())
}

/// Clip names are the car's local clock. Telemetry timestamps are Unix time.
fn stamp_local_unix(stamp: &str) -> Option<i64> {
    let naive = chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d_%H-%M-%S").ok()?;
    naive.and_local_timezone(chrono::Local).single().map(|time| time.timestamp())
}

/// Miles from the first and last odometer readings inside the drive, when the
/// telemetry log has them. Coordinates are not read.
fn drive_miles(start: &str, end: &str) -> Option<f64> {
    let from = stamp_local_unix(start)?;
    let to = stamp_local_unix(end)? + 60;
    let path = std::path::Path::new(sentryusb_drives::DEFAULT_DB_PATH);
    if !path.is_file() {
        return None;
    }
    let conn = rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let _ = conn.busy_timeout(std::time::Duration::from_secs(2));
    let first: f64 = conn
        .query_row(
            "SELECT odometer_mi FROM telemetry_samples WHERE ts >= ?1 AND ts <= ?2 AND odometer_mi IS NOT NULL ORDER BY ts ASC LIMIT 1",
            rusqlite::params![from, to],
            |row| row.get(0),
        )
        .ok()?;
    let last: f64 = conn
        .query_row(
            "SELECT odometer_mi FROM telemetry_samples WHERE ts >= ?1 AND ts <= ?2 AND odometer_mi IS NOT NULL ORDER BY ts DESC LIMIT 1",
            rusqlite::params![from, to],
            |row| row.get(0),
        )
        .ok()?;
    let miles = last - first;
    (miles > 0.05).then_some((miles * 10.0).round() / 10.0)
}

fn event_reason(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("event.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| value.get("reason").and_then(|reason| reason.as_str()).map(str::to_string))
        .unwrap_or_default()
}

/// Saved clips, Sentry alerts, and honks that fall inside the drive.
fn drive_markers(start: &str, end: &str) -> Vec<serde_json::Value> {
    let Some(from) = stamp_unix(start) else { return Vec::new() };
    let Some(to) = stamp_unix(end).map(|stamp| stamp + 60) else { return Vec::new() };
    let mut markers = Vec::new();
    for (category, fallback) in [("SavedClips", "saved"), ("SentryClips", "sentry")] {
        let root = Path::new(TESLACAM_DIR).join(category);
        for name in enumerate_event_dirs(&root) {
            let Some(at) = stamp_unix(&name) else { continue };
            if at < from || at > to {
                continue;
            }
            let reason = event_reason(&root.join(&name)).to_ascii_lowercase();
            let kind = if reason.contains("honk") { "honk" } else { fallback };
            markers.push(serde_json::json!({
                "kind": kind,
                "stamp": name,
                "offset_sec": at - from,
            }));
        }
    }
    markers.sort_by_key(|marker| marker.get("offset_sec").and_then(|value| value.as_i64()).unwrap_or(0));
    markers
}

#[derive(Deserialize)]
pub struct DriveClipParams {
    limit: Option<usize>,
    before: Option<String>,
    from: Option<String>,
    to: Option<String>,
    min_minutes: Option<u32>,
    match_start: Option<String>,
    match_end: Option<String>,
    id: Option<String>,
}

/// The drive whose footage overlaps the trip the most. No overlap means no footage.
fn best_overlap(drives: &[serde_json::Value], start: &str, end: &str) -> Option<serde_json::Value> {
    let trip_start = wall_secs(start)?;
    let trip_end = wall_secs(end)?;
    let mut best: Option<(i64, serde_json::Value)> = None;
    for drive in drives {
        let Some(from) = drive.get("start").and_then(|v| v.as_str()).and_then(wall_secs) else { continue };
        let Some(last) = drive.get("end").and_then(|v| v.as_str()).and_then(wall_secs) else { continue };
        let to = last + 60;
        let overlap = trip_end.min(to) - trip_start.max(from);
        if overlap <= 0 {
            continue;
        }
        if best.as_ref().is_none_or(|(score, _)| overlap > *score) {
            best = Some((overlap, drive.clone()));
        }
    }
    best.map(|(_, drive)| drive)
}

fn wall_secs(value: &str) -> Option<i64> {
    let key = wall_key(value)?;
    chrono::NaiveDateTime::parse_from_str(&key, "%Y%m%d%H%M%S").ok().map(|time| time.and_utc().timestamp())
}

fn wall_key(value: &str) -> Option<String> {
    let digits: String = value.chars().filter(|c| c.is_ascii_digit()).collect();
    (digits.len() >= 14).then(|| digits[..14].to_string())
}

fn drive_fingerprint(root: &std::path::Path) -> String {
    let mut count = 0u64;
    let mut newest = 0u64;
    for day in enumerate_event_dirs(root) {
        let dir = root.join(&day);
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            count += 1;
            if let Ok(modified) = entry.metadata().and_then(|meta| meta.modified()) {
                if let Ok(age) = modified.duration_since(std::time::UNIX_EPOCH) {
                    newest = newest.max(age.as_secs());
                }
            }
        }
    }
    format!("v2-{count}-{newest}")
}

fn drive_cache_path() -> std::path::PathBuf {
    std::path::PathBuf::from(sentryusb_config::mutable_dir()).join("sentryusb-drive-groups.json")
}

fn read_drive_cache(fingerprint: &str) -> Option<Vec<serde_json::Value>> {
    let bytes = std::fs::read(drive_cache_path()).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    if value.get("fingerprint").and_then(|v| v.as_str()) != Some(fingerprint) {
        return None;
    }
    value.get("drives")?.as_array().cloned()
}

fn write_drive_cache(fingerprint: &str, drives: &[serde_json::Value]) {
    let body = serde_json::json!({ "fingerprint": fingerprint, "drives": drives });
    if let Ok(bytes) = serde_json::to_vec(&body) {
        let _ = std::fs::write(drive_cache_path(), bytes);
    }
}

/// Driving footage grouped into drives. A new drive starts after five minutes
/// with no clip. Read-only: clips are not moved.
pub async fn get_drive_clips(Query(params): Query<DriveClipParams>) -> (StatusCode, Json<serde_json::Value>) {
    let root = std::path::Path::new(TESLACAM_DIR).join("RecentClips");
    let mut stamps: Vec<(String, String, Vec<String>)> = Vec::new();
    for day in enumerate_event_dirs(&root) {
        let files = mp4_names(&root.join(&day));
        let mut by_stamp: std::collections::BTreeMap<String, Vec<String>> = std::collections::BTreeMap::new();
        for file in files {
            if let Some(stamp) = clip_stamp(&file) {
                by_stamp.entry(stamp.to_string()).or_default().push(format!("{day}/{file}"));
            }
        }
        for (stamp, files) in by_stamp {
            stamps.push((stamp, day.clone(), files));
        }
    }
    stamps.sort_by(|a, b| a.0.cmp(&b.0));
    let fingerprint = drive_fingerprint(&root);
    if let Some(cached) = read_drive_cache(&fingerprint) {
        return page_drives(cached, &params);
    }
    let mut drives = Vec::new();
    let mut current: Vec<(String, Vec<String>)> = Vec::new();
    let mut last: Option<i64> = None;
    for (stamp, _day, files) in stamps {
        let ts = chrono::NaiveDateTime::parse_from_str(&stamp, "%Y-%m-%d_%H-%M-%S").ok().map(|t| t.and_utc().timestamp());
        if let (Some(prev), Some(now)) = (last, ts) {
            if now - prev > 5 * 60 && !current.is_empty() {
                drives.push(drive_entry(&current));
                current.clear();
            }
        }
        current.push((stamp, files));
        if ts.is_some() { last = ts; }
    }
    if !current.is_empty() { drives.push(drive_entry(&current)); }
    drives = split_parked(drives);
    drives.reverse();
    write_drive_cache(&fingerprint, &drives);
    page_drives(drives, &params)
}

fn page_drives(mut drives: Vec<serde_json::Value>, params: &DriveClipParams) -> (StatusCode, Json<serde_json::Value>) {
    if let Some(id) = params.id.as_deref() {
        let found = drives.into_iter().find(|drive| drive.get("id").and_then(|v| v.as_str()) == Some(id));
        return (StatusCode::OK, Json(serde_json::json!({ "drive": found })));
    }
    if let (Some(start), Some(end)) = (params.match_start.as_deref(), params.match_end.as_deref()) {
        let found = best_overlap(&drives, start, end);
        return (StatusCode::OK, Json(serde_json::json!({ "drive": found })));
    }
    drives.retain(|drive| {
        let start = drive.get("start").and_then(|v| v.as_str()).unwrap_or("");
        let day = start.get(..10).unwrap_or("");
        let minutes = drive.get("driving_minutes").and_then(|v| v.as_u64()).or_else(|| drive.get("minutes").and_then(|v| v.as_u64())).unwrap_or(0) as u32;
        params.from.as_deref().is_none_or(|from| day >= from)
            && params.to.as_deref().is_none_or(|to| day <= to)
            && params.min_minutes.is_none_or(|min| minutes >= min)
            && params.before.as_deref().is_none_or(|before| start < before)
    });
    let limit = params.limit.unwrap_or(20).clamp(1, 40);
    let has_more = drives.len() > limit;
    drives.truncate(limit);
    (StatusCode::OK, Json(serde_json::json!({ "drives": drives, "hasMore": has_more })))
}

/// Split a footage group where telemetry says the car stayed in Park.
/// A minute with no telemetry stays with the span around it.
fn split_parked(drives: Vec<serde_json::Value>) -> Vec<serde_json::Value> {
    let samples = odometer_samples();
    let mut out = Vec::new();
    for drive in drives {
        let files = drive.get("files").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let mut stamps: Vec<String> = files.iter().filter_map(|file| {
            let name = file.as_str()?.rsplit('/').next()?;
            clip_stamp(name).map(str::to_string)
        }).collect();
        stamps.sort();
        stamps.dedup();
        if stamps.is_empty() || samples.is_empty() {
            out.push(drive);
            continue;
        }
        let mut run: Vec<String> = Vec::new();
        let mut run_parked: Option<bool> = None;
        let flush = |run: &mut Vec<String>, parked: Option<bool>, out: &mut Vec<serde_json::Value>| {
            if run.is_empty() { return; }
            let parts: Vec<(String, Vec<String>)> = run.iter().map(|stamp| {
                let mine: Vec<String> = files.iter().filter_map(|file| file.as_str()).filter(|file| file.rsplit('/').next().and_then(clip_stamp) == Some(stamp.as_str())).map(str::to_string).collect();
                (stamp.clone(), mine)
            }).collect();
            let mut entry = drive_entry(&parts);
            let driving = if parked == Some(true) { 0 } else { parts.len() as u64 };
            entry["parked"] = serde_json::json!(parked == Some(true));
            entry["driving_minutes"] = serde_json::json!(driving);
            out.push(entry);
            run.clear();
        };
        for stamp in stamps {
            let parked = minute_parked(&stamp, &samples);
            if let (Some(prev), Some(now)) = (run_parked, parked) {
                if prev != now {
                    flush(&mut run, run_parked, &mut out);
                }
            }
            if parked.is_some() { run_parked = parked; }
            run.push(stamp);
        }
        flush(&mut run, run_parked, &mut out);
    }
    out
}

fn odometer_samples() -> Vec<(i64, f64)> {
    let path = std::path::Path::new(sentryusb_drives::DEFAULT_DB_PATH);
    if !path.is_file() { return Vec::new(); }
    let Ok(conn) = rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY) else { return Vec::new() };
    let Ok(mut stmt) = conn.prepare("SELECT ts, odometer_mi FROM telemetry_samples WHERE odometer_mi IS NOT NULL ORDER BY ts") else { return Vec::new() };
    let Ok(rows) = stmt.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?))) else { return Vec::new() };
    rows.flatten().collect()
}

fn minute_parked(stamp: &str, samples: &[(i64, f64)]) -> Option<bool> {
    let start = stamp_local_unix(stamp)?;
    let end = start + 60;
    let window: Vec<f64> = samples.iter().filter(|(ts, _)| *ts >= start && *ts <= end).map(|(_, miles)| *miles).collect();
    if window.len() < 2 { return None; }
    let min = window.iter().copied().fold(f64::MAX, f64::min);
    let max = window.iter().copied().fold(f64::MIN, f64::max);
    Some(max - min <= 0.01)
}

/// A small JPEG for one drive, cached under /mutable. The footage file is only read.
pub async fn drive_thumb(Query(params): Query<std::collections::HashMap<String, String>>) -> Response {
    let Some(stamp) = params.get("drive").cloned() else {
        return crate::json_error(StatusCode::BAD_REQUEST, "Name the drive.").into_response();
    };
    if stamp.len() != 19 || !stamp.chars().all(|c| c.is_ascii_digit() || c == '-' || c == '_') {
        return crate::json_error(StatusCode::BAD_REQUEST, "That drive is not usable.").into_response();
    }
    let cache = std::path::PathBuf::from(sentryusb_config::mutable_dir()).join("sentryusb-drive-thumbs").join(format!("{stamp}.jpg"));
    let miss = cache.with_extension("miss");
    if !cache.is_file() {
        let source = find_front_clip(&stamp);
        let Some(source) = source else {
            if let Some(dir) = miss.parent() { let _ = std::fs::create_dir_all(dir); }
            let _ = std::fs::write(&miss, b"");
            return crate::json_error(StatusCode::NOT_FOUND, "No front camera for that drive.").into_response();
        };
        let _ = std::fs::remove_file(&miss);
        if let Some(dir) = cache.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        static THUMB_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _guard = THUMB_LOCK.lock().await;
        if cache.is_file() {
            // Another request finished this thumb while this one waited.
        } else {
        let ffmpeg = if std::path::Path::new("/root/bin/ffmpeg").is_file() { "/root/bin/ffmpeg" } else { "ffmpeg" };
        let made = tokio::process::Command::new("ionice")
            .args(["-c", "3", "nice", "-n", "15", ffmpeg, "-y", "-ss", "2", "-i"])
            .arg(&source)
            .args(["-frames:v", "1", "-vf", "scale=320:-2", "-q:v", "6"])
            .arg(&cache)
            .output()
            .await;
        if !matches!(made, Ok(output) if output.status.success() && cache.is_file()) {
            let _ = std::fs::remove_file(&cache);
            return crate::json_error(StatusCode::NOT_FOUND, "No thumbnail for that drive.").into_response();
        }
        }
    }
    match std::fs::read(&cache) {
        Ok(bytes) => (StatusCode::OK, [(header::CONTENT_TYPE, "image/jpeg")], bytes).into_response(),
        Err(_) => crate::json_error(StatusCode::NOT_FOUND, "No thumbnail for that drive.").into_response(),
    }
}

fn find_front_clip(stamp: &str) -> Option<std::path::PathBuf> {
    let day = stamp.get(..10)?;
    let path = std::path::Path::new(TESLACAM_DIR).join("RecentClips").join(day).join(format!("{stamp}-front.mp4"));
    // Snapshot drives are symlinks. Read the target; never write through it.
    let real = std::fs::canonicalize(&path).ok()?;
    real.is_file().then_some(real)
}

fn drive_entry(parts: &[(String, Vec<String>)]) -> serde_json::Value {
    let start = parts.first().map(|p| p.0.clone()).unwrap_or_default();
    let end = parts.last().map(|p| p.0.clone()).unwrap_or_default();
    let files: Vec<String> = parts.iter().flat_map(|p| p.1.clone()).collect();
    let miles = drive_miles(&start, &end);
    let markers = drive_markers(&start, &end);
    serde_json::json!({
        "id": start,
        "start": start,
        "end": end,
        "minutes": parts.len(),
        "path": "/TeslaCam/RecentClips",
        "files": files,
        "distance_mi": miles,
        "markers": markers,
        "thumb": format!("/api/clips/drive-thumb?drive={start}"),
    })
}

/// GET /api/clips?category=RecentClips&limit=20[&before=<date>]
pub async fn get_clips(
    State(_s): State<AppState>,
    Query(params): Query<ClipParams>,
) -> (StatusCode, Json<serde_json::Value>) {
    let category = params.category.as_deref().unwrap_or("SavedClips");
    if !matches!(category, "SavedClips" | "SentryClips" | "RecentClips") {
        return crate::json_error(StatusCode::BAD_REQUEST, "invalid category");
    }
    let limit = params.limit.unwrap_or(20).min(200);
    if params.day.as_ref().is_some_and(|day| !safe_clip_dir(day)) {
        return crate::json_error(StatusCode::BAD_REQUEST, "invalid day");
    }
    let summary = matches!(params.summary.as_deref(), Some("1" | "true" | "yes"));

    // Autofs snapshot mounts can make the first directory read block.
    let category = category.to_string();
    let before = params.before;
    let day = params.day;
    let response = tokio::task::spawn_blocking(move || {
        list_clips_in(
            Path::new(TESLACAM_DIR),
            &category,
            limit,
            before.as_deref(),
            day.as_deref(),
            summary,
        )
    })
    .await
    .unwrap_or_else(|_| serde_json::json!([]));
    (StatusCode::OK, Json(response))
}

/// GET /api/clips/telemetry?path=/TeslaCam/SentryClips/<event>&file=<camera>.mp4
///
/// Response shape expected by the web UI:
/// { frames: [{t, lat, lng, speed_mps, gear, autopilot, accel_pos}], duration_sec, has_gps, has_autopilot }
pub async fn get_clip_telemetry(
    State(_state): State<AppState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Response {
    // One parse at a time, so telemetry does not pile up behind itself.
    static TELEMETRY_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = TELEMETRY_LOCK.lock().await;
    let started = std::time::Instant::now();
    let (status, Json(body), cache) = tokio::task::spawn_blocking(move || clip_telemetry_blocking(params))
        .await
        .unwrap_or_else(|_| {
            let (status, json) = crate::json_error(StatusCode::INTERNAL_SERVER_ERROR, "telemetry task failed");
            (status, json, "miss")
        });
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    (
        status,
        [
            (header::HeaderName::from_static("x-sentryusb-telemetry-cache"), cache.to_string()),
            (header::HeaderName::from_static("server-timing"), format!("telemetry;dur={elapsed:.1}")),
        ],
        Json(body),
    ).into_response()
}

fn clip_telemetry_blocking(
    params: std::collections::HashMap<String, String>,
) -> (StatusCode, Json<serde_json::Value>, &'static str) {
    let file = match params.get("file") {
        Some(f) => f,
        None => {
            let (status, body) = crate::json_error(StatusCode::BAD_REQUEST, "missing file parameter");
            return (status, body, "miss");
        }
    };
    let clip_path = params.get("path").map(|s| s.as_str()).unwrap_or("");
    let clip_rel = clip_path.trim_start_matches('/').trim_start_matches("TeslaCam/");

    let full_path = if clip_rel.is_empty() {
        format!("{}/{}", TESLACAM_DIR, file)
    } else {
        format!("{}/{}/{}", TESLACAM_DIR, clip_rel, file)
    };

    // Reject lexical traversal or absolute rewrites outside TESLACAM_DIR.
    let cleaned = {
        let mut p = std::path::PathBuf::from("/");
        for component in std::path::Path::new(&full_path).components() {
            match component {
                std::path::Component::Normal(c) => p.push(c),
                std::path::Component::RootDir => p = std::path::PathBuf::from("/"),
                std::path::Component::ParentDir => {
                    let (status, body) = crate::json_error(
                        StatusCode::FORBIDDEN,
                        "path must be under TeslaCam",
                    );
                    return (status, body, "miss");
                }
                _ => {}
            }
        }
        p
    };
    let cleaned_str = cleaned.to_string_lossy();
    if !cleaned_str.starts_with(TESLACAM_DIR) {
        let (status, body) = crate::json_error(StatusCode::FORBIDDEN, "path must be under TeslaCam");
        return (status, body, "miss");
    }

    let readable = std::fs::canonicalize(cleaned_str.as_ref()).unwrap_or_else(|_| std::path::PathBuf::from(cleaned_str.as_ref()));
    let readable_str = readable.to_string_lossy().into_owned();
    if let Some(cached) = read_telemetry_cache(&readable) {
        return (StatusCode::OK, Json(cached), "hit");
    }

    // Deduplication would destroy the frame-to-time overlay mapping.
    let scan = match sentryusb_drives::extract::scan_sei_frames(&readable_str) {
        Ok(scan) => scan,
        Err(_) => {
            let body = serde_json::json!({ "frames": [], "duration_sec": 0, "has_gps": false, "has_autopilot": false });
            write_telemetry_cache(&readable, &body);
            return (StatusCode::OK, Json(body), "miss");
        }
    };
    let (points, gear_states, ap_states, speeds, accel_positions, flag_bytes, accel_x, accel_y) =
        &scan.arrays;

    let video_duration = mp4_duration_sec(&readable_str).unwrap_or(0.0);
    let sample_times = sentryusb_drives::mp4_samples::video_sample_times(&readable_str).ok();
    let num_points = points.len();
    let mut frames = Vec::with_capacity(num_points);
    let mut has_gps = false;
    let mut has_autopilot = false;
    for (i, pt) in points.iter().enumerate() {
        let ap = *ap_states.get(i).unwrap_or(&sentryusb_drives::extract::AUTOPILOT_OFF);
        let gear = *gear_states.get(i).unwrap_or(&0);
        let speed = *speeds.get(i).unwrap_or(&0.0);
        let accel = *accel_positions.get(i).unwrap_or(&0.0);
        if pt[0] != 0.0 || pt[1] != 0.0 {
            has_gps = true;
        }
        if ap != sentryusb_drives::extract::AUTOPILOT_OFF {
            has_autopilot = true;
        }
        let t = sample_time(&scan, sample_times.as_ref(), i, video_duration);
        // Bitfield: 1 left blinker, 2 right blinker, 4 brake, 8 accelerator.
        let flags = *flag_bytes.get(i).unwrap_or(&0);
        // IMU lateral/longitudinal acceleration; absent SEI fields yield zero.
        let gx = *accel_x.get(i).unwrap_or(&0.0);
        let gy = *accel_y.get(i).unwrap_or(&0.0);
        let steering = *scan.steering_deg.get(i).unwrap_or(&0.0);
        frames.push((t, serde_json::json!({
            "t": t,
            "lat": pt[0],
            "lng": pt[1],
            "speed_mps": speed,
            "gear": gear,
            "autopilot": ap,
            "accel_pos": accel,
            "flags": flags,
            "accel_mps2_x": gx,
            "accel_mps2_y": gy,
            "steering_angle_deg": steering,
        })));
    }
    // Decode order differs from presentation order when a clip has B-frames.
    frames.sort_by(|a, b| a.0.total_cmp(&b.0));
    let frames: Vec<serde_json::Value> = frames.into_iter().map(|(_, frame)| frame).collect();
    let duration_sec = if video_duration > 0.0 { video_duration } else { 0.0 };

    let body = serde_json::json!({
        "frames": frames,
        "duration_sec": duration_sec,
        "has_gps": has_gps,
        "has_autopilot": has_autopilot,
    });
    write_telemetry_cache(&readable, &body);
    (StatusCode::OK, Json(body), "miss")
}

const TELEMETRY_CACHE_CAP: u64 = 32 * 1024 * 1024;

fn telemetry_cache_file(source: &std::path::Path) -> Option<std::path::PathBuf> {
    let meta = std::fs::metadata(source).ok();
    let modified = meta.as_ref().and_then(|meta| meta.modified().ok()).and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok()).map(|age| age.as_secs()).unwrap_or(0);
    let len = meta.as_ref().map(|meta| meta.len()).unwrap_or(0);
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in source.to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    let dir = std::path::PathBuf::from(sentryusb_config::mutable_dir()).join("sentryusb-telemetry-cache");
    Some(dir.join(format!("{hash:x}-{modified}-{len}.json")))
}

fn read_telemetry_cache(source: &std::path::Path) -> Option<serde_json::Value> {
    let path = telemetry_cache_file(source)?;
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write_telemetry_cache(source: &std::path::Path, body: &serde_json::Value) {
    let Some(path) = telemetry_cache_file(source) else { return };
    let Some(dir) = path.parent() else { return };
    let _ = std::fs::create_dir_all(dir);
    if let Ok(bytes) = serde_json::to_vec(body) {
        let _ = std::fs::write(&path, bytes);
    }
    trim_telemetry_cache(dir);
}

fn trim_telemetry_cache(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, std::path::PathBuf)> = entries.flatten().filter_map(|entry| {
        let meta = entry.metadata().ok()?;
        Some((meta.modified().ok()?, meta.len(), entry.path()))
    }).collect();
    let mut total: u64 = files.iter().map(|file| file.1).sum();
    if total <= TELEMETRY_CACHE_CAP { return; }
    files.sort_by_key(|file| file.0);
    for (_, size, path) in files {
        if total <= TELEMETRY_CACHE_CAP { break; }
        if std::fs::remove_file(&path).is_ok() { total = total.saturating_sub(size); }
    }
}

/// Seconds from the start of the video at which SEI sample `i` is shown.
///
/// Tesla writes telemetry SEI only into frames it has telemetry for (parked
/// footage carries none), so a sample's time is its own frame's time, never
/// its position among the samples. The frame's presentation time comes
/// from the MP4 sample tables; if those can't be read, from the frame's
/// index at the file's average frame rate. Only a file with no countable
/// frames falls back to spreading the samples evenly.
fn sample_time(
    scan: &sentryusb_drives::extract::SeiScan,
    sample_times: Option<&sentryusb_drives::mp4_samples::VideoSampleTimes>,
    i: usize,
    video_duration: f64,
) -> f64 {
    if let Some(t) = sample_times.zip(scan.sei_offsets.get(i)).and_then(|(times, &offset)| {
        times.time_at_offset(offset)
    }) {
        return t;
    }
    if let (Some(&frame), true) = (scan.frame_indexes.get(i), scan.frame_count > 0 && video_duration > 0.0) {
        let frame = frame.min(scan.frame_count - 1);
        return video_duration * frame as f64 / scan.frame_count as f64;
    }
    let n = scan.arrays.0.len();
    if n > 1 && video_duration > 0.0 {
        video_duration * (i as f64) / ((n - 1) as f64)
    } else {
        0.0
    }
}

fn mp4_duration_sec(path: &str) -> Option<f64> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let file_size = f.metadata().ok()?.len();
    let mut pos: u64 = 0;
    let mut buf8 = [0u8; 8];
    while pos < file_size {
        f.seek(SeekFrom::Start(pos)).ok()?;
        f.read_exact(&mut buf8).ok()?;
        let mut box_size = u32::from_be_bytes([buf8[0], buf8[1], buf8[2], buf8[3]]) as u64;
        let box_type = [buf8[4], buf8[5], buf8[6], buf8[7]];
        if box_size == 1 {
            let mut ext = [0u8; 8];
            f.read_exact(&mut ext).ok()?;
            box_size = u64::from_be_bytes(ext);
        } else if box_size == 0 {
            box_size = file_size - pos;
        }
        if &box_type == b"moov" {
            let moov_end = pos + box_size;
            let mut mpos = pos + 8;
            while mpos < moov_end {
                f.seek(SeekFrom::Start(mpos)).ok()?;
                let mut mhdr = [0u8; 8];
                f.read_exact(&mut mhdr).ok()?;
                let msz = u32::from_be_bytes([mhdr[0], mhdr[1], mhdr[2], mhdr[3]]) as u64;
                if &mhdr[4..8] == b"mvhd" {
                    let mut vf = [0u8; 4];
                    f.read_exact(&mut vf).ok()?;
                    let ver = vf[0];
                    if ver == 0 {
                        let mut skip = [0u8; 8];
                        f.read_exact(&mut skip).ok()?;
                        let mut b4 = [0u8; 4];
                        f.read_exact(&mut b4).ok()?;
                        let timescale = u32::from_be_bytes(b4) as f64;
                        f.read_exact(&mut b4).ok()?;
                        let duration = u32::from_be_bytes(b4) as f64;
                        if timescale > 0.0 {
                            return Some(duration / timescale);
                        }
                    }
                }
                if msz < 8 { break; }
                mpos += msz;
            }
            return None;
        }
        if box_size < 8 { break; }
        pos += box_size;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn enumerate_event_dirs_returns_subfolders_newest_first() {
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join("2025-02-22_17-58-00")).unwrap();
        fs::create_dir(dir.path().join("2025-02-23_09-12-00")).unwrap();
        fs::write(dir.path().join("README.txt"), b"").unwrap();

        let dirs = enumerate_event_dirs(dir.path());
        assert_eq!(dirs, vec!["2025-02-23_09-12-00", "2025-02-22_17-58-00"]);
    }

    #[test]
    fn lists_recent_clips_from_dated_subdirs() {
        let root = TempDir::new().unwrap();
        let day = root.path().join("RecentClips").join("2025-02-22");
        fs::create_dir_all(&day).unwrap();
        fs::write(day.join("2025-02-22_17-58-00-front.mp4"), b"").unwrap();
        fs::write(day.join("2025-02-22_17-58-00-back.mp4"), b"").unwrap();

        let value = list_clips_in(root.path(), "RecentClips", 20, None, None, false);
        assert_eq!(value[0]["name"].as_str().unwrap(), "RecentClips");
        assert!(!value[0]["hasMore"].as_bool().unwrap());

        let clips = value[0]["clips"].as_array().unwrap();
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0]["date"].as_str().unwrap(), "2025-02-22");
        assert_eq!(
            clips[0]["path"].as_str().unwrap(),
            "/TeslaCam/RecentClips/2025-02-22",
        );
        let files: Vec<&str> = clips[0]["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(
            files,
            vec![
                "2025-02-22_17-58-00-back.mp4",
                "2025-02-22_17-58-00-front.mp4",
            ],
        );
        assert!(clips[0].get("event").is_none());
    }

    #[test]
    fn lists_event_clips_with_event_json() {
        let root = TempDir::new().unwrap();
        let event = root.path().join("SentryClips").join("2025-02-22_17-58-00");
        fs::create_dir_all(&event).unwrap();
        fs::write(event.join("2025-02-22_17-58-00-front.mp4"), b"").unwrap();
        fs::write(
            event.join("event.json"),
            r#"{"city":"San Francisco, CA","street":"123 Main St","reason":"sentry_aware_object_detection"}"#,
        )
        .unwrap();
        // Tesla often writes an empty street; older events have none.
        for (date, json) in [
            ("2025-02-21_09-00-00", r#"{"city":"Edmonton","street":"","reason":"trick_or_treat"}"#),
            ("2025-02-20_09-00-00", r#"{"city":"Edmonton","reason":"user_interaction_honk"}"#),
        ] {
            let older = root.path().join("SentryClips").join(date);
            fs::create_dir_all(&older).unwrap();
            fs::write(older.join(format!("{date}-front.mp4")), b"").unwrap();
            fs::write(older.join("event.json"), json).unwrap();
        }

        let value = list_clips_in(root.path(), "SentryClips", 20, None, None, false);
        let clips = value[0]["clips"].as_array().unwrap();
        assert_eq!(clips.len(), 3);
        assert_eq!(clips[0]["event"]["street"].as_str().unwrap(), "123 Main St");
        assert_eq!(clips[1]["event"]["street"].as_str().unwrap(), "");
        assert!(clips[2]["event"].get("street").is_none());
        assert_eq!(clips[0]["date"].as_str().unwrap(), "2025-02-22_17-58-00");
        assert_eq!(
            clips[0]["path"].as_str().unwrap(),
            "/TeslaCam/SentryClips/2025-02-22_17-58-00",
        );
        assert_eq!(clips[0]["event"]["city"].as_str().unwrap(), "San Francisco, CA");
        assert_eq!(
            clips[0]["event"]["reason"].as_str().unwrap(),
            "sentry_aware_object_detection",
        );
    }

    #[test]
    fn list_clips_respects_limit_and_before() {
        let root = TempDir::new().unwrap();
        let saved = root.path().join("SavedClips");
        for name in &[
            "2025-02-20_10-00-00",
            "2025-02-21_10-00-00",
            "2025-02-22_10-00-00",
        ] {
            let d = saved.join(name);
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join(format!("{}-front.mp4", name)), b"").unwrap();
        }

        let value = list_clips_in(root.path(), "SavedClips", 2, None, None, false);
        assert!(value[0]["hasMore"].as_bool().unwrap());
        let clips = value[0]["clips"].as_array().unwrap();
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0]["date"].as_str().unwrap(), "2025-02-22_10-00-00");
        assert_eq!(clips[1]["date"].as_str().unwrap(), "2025-02-21_10-00-00");

        let value = list_clips_in(root.path(), "SavedClips", 20, Some("2025-02-22_10-00-00"), None, false);
        assert!(!value[0]["hasMore"].as_bool().unwrap());
        let clips = value[0]["clips"].as_array().unwrap();
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0]["date"].as_str().unwrap(), "2025-02-21_10-00-00");
        assert_eq!(clips[1]["date"].as_str().unwrap(), "2025-02-20_10-00-00");
    }

    #[test]
    fn list_clips_empty_for_missing_category_dir() {
        let root = TempDir::new().unwrap();
        let value = list_clips_in(root.path(), "SavedClips", 20, None, None, false);
        assert_eq!(value[0]["name"].as_str().unwrap(), "SavedClips");
        assert_eq!(value[0]["clips"].as_array().unwrap().len(), 0);
        assert!(!value[0]["hasMore"].as_bool().unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn list_clips_follows_symlinked_dirs() {
        let root = TempDir::new().unwrap();
        let saved = root.path().join("SavedClips");
        fs::create_dir_all(&saved).unwrap();

        let real = root.path().join("snapshot").join("2025-02-22_17-58-00");
        fs::create_dir_all(&real).unwrap();
        fs::write(real.join("2025-02-22_17-58-00-front.mp4"), b"").unwrap();

        std::os::unix::fs::symlink(&real, saved.join("2025-02-22_17-58-00")).unwrap();

        let value = list_clips_in(root.path(), "SavedClips", 20, None, None, false);
        let clips = value[0]["clips"].as_array().unwrap();
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0]["date"].as_str().unwrap(), "2025-02-22_17-58-00");
        let files: Vec<&str> = clips[0]["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(files, vec!["2025-02-22_17-58-00-front.mp4"]);
    }

    #[test]
    fn recent_summary_omits_file_names_and_a_day_request_returns_them() {
        let root = TempDir::new().unwrap();
        let recent = root.path().join("RecentClips").join("2026-12-16");
        fs::create_dir_all(&recent).unwrap();
        for name in [
            "2026-12-16_14-30-00-front.mp4",
            "2026-12-16_14-30-00-back.mp4",
            "2026-12-16_14-30-00-left_repeater.mp4",
            "2026-12-16_14-31-00-front.mp4",
        ] {
            fs::write(recent.join(name), b"").unwrap();
        }
        let sentry = root.path().join("SentryClips").join("2026-12-16_14-40-00");
        fs::create_dir_all(&sentry).unwrap();

        let summary = list_clips_in(root.path(), "RecentClips", 20, None, None, true);
        let row = &summary[0]["clips"][0];
        assert_eq!(row["minutes"], 2);
        assert_eq!(row["sentry"], 1);
        assert_eq!(row["saved"], 0);
        assert!(row["files"].as_array().unwrap().is_empty());

        let day = list_clips_in(root.path(), "RecentClips", 20, None, Some("2026-12-16"), false);
        assert_eq!(day[0]["clips"][0]["files"].as_array().unwrap().len(), 4);
        assert!(safe_clip_dir("2026-12-16"));
        assert!(!safe_clip_dir("../etc"));
        assert!(!safe_clip_dir("a/b"));
    }
}

#[cfg(test)]
mod sample_time_tests {
    use super::sample_time;
    use sentryusb_drives::extract::SeiScan;

    fn scan(frame_indexes: Vec<u32>, frame_count: u32) -> SeiScan {
        let mut scan = SeiScan { frame_indexes, frame_count, ..SeiScan::default() };
        scan.arrays.0 = vec![[37.5, -122.25]; scan.frame_indexes.len()];
        scan
    }

    #[test]
    fn without_sample_tables_samples_sit_at_their_frames() {
        // 60 s clip, 1800 frames; SEI only on the first 600 (driving), the
        // rest parked. The last driving sample is at 20 s, not at 60 s.
        let scan = scan((0..600).collect(), 1800);
        assert_eq!(sample_time(&scan, None, 0, 60.0), 0.0);
        assert!((sample_time(&scan, None, 599, 60.0) - 599.0 / 30.0).abs() < 1e-9);
    }

    #[test]
    fn a_parked_minute_is_one_whose_odometer_does_not_move() {
        let samples = vec![(100, 10.0), (130, 10.0), (200, 10.0), (230, 10.4)];
        assert_eq!(super::minute_parked("2026-01-01_00-00-00", &samples), None);
        let start = super::stamp_local_unix("2026-01-01_00-01-40").unwrap();
        let still = vec![(start + 5, 4.0), (start + 40, 4.0)];
        let moved = vec![(start + 5, 4.0), (start + 40, 4.2)];
        assert_eq!(super::minute_parked("2026-01-01_00-01-40", &still), Some(true));
        assert_eq!(super::minute_parked("2026-01-01_00-01-40", &moved), Some(false));
    }

    #[test]
    fn a_trip_matches_the_drive_it_overlaps_most() {
        let drives = vec![
            serde_json::json!({"id": "2026-12-19_20-52-22", "start": "2026-12-19_20-52-22", "end": "2026-12-19_21-05-00"}),
            serde_json::json!({"id": "2026-12-19_19-49-55", "start": "2026-12-19_19-49-55", "end": "2026-12-19_20-20-00"}),
        ];
        let found = super::best_overlap(&drives, "2026-12-19T20:06:00", "2026-12-19T20:18:00").unwrap();
        assert_eq!(found["id"], "2026-12-19_19-49-55");
        assert!(super::best_overlap(&drives, "2026-12-19T16:35:00", "2026-12-19T16:50:00").is_none());
    }

    #[test]
    fn without_frames_it_spreads_as_before() {
        let scan = scan(Vec::new(), 0);
        let mut spread = scan;
        spread.arrays.0 = vec![[37.5, -122.25]; 3];
        assert_eq!(sample_time(&spread, None, 2, 60.0), 60.0);
        assert_eq!(sample_time(&spread, None, 1, 0.0), 0.0);
    }
}
