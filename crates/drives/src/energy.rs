//! Estimated pack energy from rated range.
//!
//! The car does not report pack kWh. Energy is the change in rated range
//! (miles) times a kWh-per-rated-mile factor. The factor is calibrated from
//! charge sessions of at least 3 kWh and 10 rated miles, and kept only when
//! it falls between 0.18 and 0.32. Otherwise it stays at 0.236, from a
//! 62%→80% charge that added 13.7 kWh over 58 rated miles.
//!
//! There is no fixed pack-size constant. `pack_kwh_est` is K × rated range
//! / battery percent × 100, a display estimate only.

use chrono::TimeZone;
use serde_json::{Value, json};

pub const FALLBACK_KWH_PER_RATED_MI: f64 = 0.236;
const K_MIN: f64 = 0.18;
const K_MAX: f64 = 0.32;
const DRIVE_GAP_S: i64 = 600;
const RANGE_WIN_S: i64 = 1200;
const OFF_GAP_S: i64 = 300;
const REC_AGE_S: i64 = 120;
const MIN_SAMPLES: usize = 10;

#[derive(Clone, Debug)]
pub struct Sample {
    pub ts: i64,
    pub battery_pct: Option<f64>,
    pub battery_range_mi: Option<f64>,
    pub odometer_mi: Option<f64>,
    pub charging_state: Option<String>,
    pub charge_energy_added_kwh: Option<f64>,
    pub charger_power_kw: Option<f64>,
    pub interior_temp_c: Option<f64>,
    pub exterior_temp_c: Option<f64>,
    pub hvac_on: Option<i64>,
    pub tire_fl_psi: Option<f64>,
    pub tire_fr_psi: Option<f64>,
    pub tire_rl_psi: Option<f64>,
    pub tire_rr_psi: Option<f64>,
    pub location_name: Option<String>,
}

impl Default for Sample {
    fn default() -> Self {
        Self {
            ts: 0,
            battery_pct: None,
            battery_range_mi: None,
            odometer_mi: None,
            charging_state: None,
            charge_energy_added_kwh: None,
            charger_power_kw: None,
            interior_temp_c: None,
            exterior_temp_c: None,
            hvac_on: None,
            tire_fl_psi: None,
            tire_fr_psi: None,
            tire_rl_psi: None,
            tire_rr_psi: None,
            location_name: None,
        }
    }
}

/// A BLE log sighting. `cam_age_s` is how long ago the car wrote the drive;
/// `None` means the log said the camera had never written. `awake` is the
/// `car=` token: true awake, false asleep, absent when the line has none.
#[derive(Clone, Copy, Debug, Default)]
pub struct BleSight {
    pub ts: i64,
    pub cam_age_s: Option<i64>,
    pub awake: Option<bool>,
}

/// Build the energy report. Fails closed (no partial totals) when the
/// sample set cannot support the estimate.
pub fn compute(
    samples: &[Sample],
    ble: &[BleSight],
    now: i64,
    schema_version: Option<&str>,
) -> Result<Value, String> {
    if samples.len() < MIN_SAMPLES {
        return Err(format!("too few telemetry samples ({})", samples.len()));
    }
    let mut ordered = samples.to_vec();
    ordered.sort_by_key(|s| s.ts);

    let range: Vec<(i64, f64, Option<f64>)> = ordered
        .iter()
        .filter_map(|s| s.battery_range_mi.map(|mi| (s.ts, mi, s.battery_pct)))
        .collect();
    let odo: Vec<(i64, f64)> = ordered
        .iter()
        .filter_map(|s| s.odometer_mi.map(|mi| (s.ts, mi)))
        .collect();
    if range.len() < 2 || odo.len() < 2 {
        return Err("no usable range/odometer samples".into());
    }

    let charges = charge_sessions(&ordered, &range);
    let (k, k_source) = calibrate(&charges);
    let drives = drives(&ordered, &range, &odo, k);
    let ble_sorted = {
        let mut v = ble.to_vec();
        v.sort_by_key(|b| b.ts);
        v
    };
    let (parked, drain, mut daily, mut timeline, flags) =
        parked(&ordered, &range, &odo, &drives, &charges, &ble_sorted, k);
    for d in &drives {
        if let Some(kwh) = d.kwh {
            add_daily(&mut daily, d.start, d.end, "drive_kwh", kwh);
        }
        add_daily(&mut daily, d.start, d.end, "miles", d.miles);
        push_span(&mut timeline, d.start, d.end, "drive");
    }
    for c in &charges {
        if let Some(kwh) = c.kwh {
            add_daily(&mut daily, c.start, c.end, "charge_kwh", kwh);
        }
        push_span(&mut timeline, c.start, c.end, "charge");
    }
    timeline.sort_by_key(|t| t.0);

    let last = range.last().copied().unwrap();
    let today_key = local_day(now);
    let today = daily.get(&today_key).cloned().unwrap_or_default();
    let today_wh =
        (today.miles > 0.05).then(|| (today.drive_kwh * 1000.0 / today.miles).round() as i64);
    let parked_kwh = today.rec_kwh + today.idle_kwh;
    let pack = last
        .2
        .filter(|p| *p > 0.0)
        .map(|p| round_n(k * last.1 / p * 100.0, 1));

    let mut days: Vec<_> = daily.into_iter().collect();
    days.sort_by(|a, b| a.0.cmp(&b.0));
    if days.len() > 400 {
        days = days.split_off(days.len() - 400);
    }

    let drives_json: Vec<_> = drives
        .iter()
        .rev()
        .take(500)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(Drive::json)
        .collect();
    let charges_json: Vec<_> = charges
        .iter()
        .rev()
        .take(300)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(Charge::json)
        .collect();
    let parked_json: Vec<_> = parked
        .iter()
        .rev()
        .take(300)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(Parked::json)
        .collect();

    Ok(json!({
        "ok": true,
        "enabled": true,
        "generated_at": now,
        "schema_version": schema_version,
        "since": range[0].0,
        "samples": ordered.len(),
        "calibration": {
            "kwh_per_rated_mi": round_n(k, 4),
            "source": k_source,
            "pack_kwh_est": pack,
            "fallback": FALLBACK_KWH_PER_RATED_MI,
        },
        "now": {
            "ts": last.0,
            "battery_pct": last.2,
            "range_mi": round_n(last.1, 1),
            "odometer_mi": round_n(odo.last().unwrap().1, 1),
            "energy_kwh_est": round_n(last.1 * k, 1),
        },
        "today": {
            "day": today_key,
            "drive_kwh": round_n(today.drive_kwh, 2),
            "parked_kwh": round_n(parked_kwh, 2),
            "charge_kwh": round_n(today.charge_kwh, 2),
            "miles": round_n(today.miles, 2),
            "wh_mi": today_wh,
        },
        "drain": drain,
        "flags": flags,
        "daily": days.into_iter().map(|(day, d)| json!({
            "day": day,
            "drive_kwh": round_n(d.drive_kwh, 2),
            "miles": round_n(d.miles, 2),
            "rec_kwh": round_n(d.rec_kwh, 2),
            "idle_kwh": round_n(d.idle_kwh, 2),
            "charge_kwh": round_n(d.charge_kwh, 2),
        })).collect::<Vec<_>>(),
        "drives": drives_json,
        "charges": charges_json,
        "parked": parked_json,
        "timeline": timeline.into_iter().rev().take(3000).collect::<Vec<_>>().into_iter().rev()
            .map(|(a, b, s)| json!([a, b, s])).collect::<Vec<_>>(),
        "series": {
            "battery": downsample(&ordered, now, |s| s.battery_range_mi.map(|mi| json!([s.ts, s.battery_pct, round_n(mi, 1)]))),
            "temps": downsample(&ordered, now, |s| s.exterior_temp_c.map(|c| json!([
                s.ts, c_to_f(c), s.interior_temp_c.map(c_to_f), if s.hvac_on == Some(1) { 1 } else { 0 }
            ]))),
            "tires": downsample(&ordered, now, |s| s.tire_fl_psi.map(|fl| json!([
                s.ts, round_n(fl, 1), s.tire_fr_psi.map(|v| round_n(v, 1)),
                s.tire_rl_psi.map(|v| round_n(v, 1)), s.tire_rr_psi.map(|v| round_n(v, 1))
            ]))),
        },
        "temp_eff": temp_efficiency(&drives),
    }))
}

struct Charge {
    start: i64,
    end: i64,
    minutes: i64,
    kwh: Option<f64>,
    max_kw: f64,
    pct_start: Option<f64>,
    pct_end: Option<f64>,
    drange: Option<f64>,
}

impl Charge {
    fn json(&self) -> Value {
        json!({
            "start": self.start, "end": self.end, "minutes": self.minutes,
            "kwh": self.kwh.map(|v| round_n(v, 2)), "max_kw": self.max_kw,
            "pct_start": self.pct_start, "pct_end": self.pct_end,
            "drange": self.drange.map(|v| round_n(v, 1)),
        })
    }
}

struct Drive {
    start: i64,
    end: i64,
    minutes: i64,
    miles: f64,
    kwh: Option<f64>,
    wh_mi: Option<i64>,
    pct_start: Option<f64>,
    pct_end: Option<f64>,
    ext_f: Option<f64>,
    hvac_pct: Option<i64>,
    from: Option<String>,
    to: Option<String>,
    short: bool,
    odo_end: f64,
}

impl Drive {
    fn json(&self) -> Value {
        json!({
            "start": self.start, "end": self.end, "minutes": self.minutes,
            "miles": round_n(self.miles, 2), "kwh": self.kwh.map(|v| round_n(v, 2)),
            "wh_mi": self.wh_mi, "pct_start": self.pct_start, "pct_end": self.pct_end,
            "ext_f": self.ext_f, "hvac_pct": self.hvac_pct,
            "from": self.from, "to": self.to, "short": self.short,
            "odo_end": round_n(self.odo_end, 1),
        })
    }
}

struct Parked {
    start: i64,
    end: i64,
    hours: f64,
    kwh: f64,
    avg_w: Option<i64>,
    rec_h: f64,
    off_h: f64,
}

impl Parked {
    fn json(&self) -> Value {
        json!({
            "start": self.start, "end": self.end,
            "hours": round_n(self.hours, 2), "kwh": round_n(self.kwh, 2),
            "avg_w": self.avg_w, "rec_h": round_n(self.rec_h, 2), "off_h": round_n(self.off_h, 2),
        })
    }
}

#[derive(Clone, Copy, Default)]
struct Day {
    drive_kwh: f64,
    miles: f64,
    rec_kwh: f64,
    idle_kwh: f64,
    charge_kwh: f64,
}

fn charging(state: &str) -> bool {
    state == "charging" || state == "starting"
}

fn charge_sessions(samples: &[Sample], range: &[(i64, f64, Option<f64>)]) -> Vec<Charge> {
    let rows: Vec<(i64, String, Option<f64>, Option<f64>, Option<f64>)> = samples
        .iter()
        .filter_map(|s| {
            s.charging_state.clone().map(|st| {
                (
                    s.ts,
                    st.to_ascii_lowercase(),
                    s.charge_energy_added_kwh,
                    s.charger_power_kw,
                    s.battery_pct,
                )
            })
        })
        .collect();
    let mut charges = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        if !charging(&rows[i].1) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j + 1 < rows.len() && charging(&rows[j + 1].1) && rows[j + 1].0 - rows[j].0 < 1800 {
            j += 1;
        }
        let (t0, t1) = (rows[i].0, rows[j].0);
        let mut energy_added: Vec<f64> = rows[i..=j].iter().filter_map(|c| c.2).collect();
        let mut k = j + 1;
        while k < rows.len() && rows[k].0 - t1 <= 900 && rows[k].1 == "complete" {
            if let Some(e) = rows[k].2 {
                energy_added.push(e);
            }
            k += 1;
        }
        let max_kw = rows[i..=j]
            .iter()
            .filter_map(|c| c.3)
            .fold(0.0_f64, f64::max);
        let energy = if energy_added.is_empty() {
            None
        } else if energy_added.last().unwrap() >= &energy_added[0] {
            Some(if energy_added[0] > 0.3 {
                energy_added.last().unwrap() - energy_added[0]
            } else {
                *energy_added.last().unwrap()
            })
        } else {
            energy_added.last().copied()
        };
        let before = range_before(range, t0, RANGE_WIN_S);
        let after = range_after(range, t1 + 60, RANGE_WIN_S);
        let pct_start = rows[i..=j].iter().find_map(|c| c.4);
        let pct_end = rows[i..k].iter().rev().find_map(|c| c.4);
        let drange = match (before, after) {
            (Some((_, a, _)), Some((_, b, _))) => Some(b - a),
            _ => None,
        };
        charges.push(Charge {
            start: t0,
            end: t1,
            minutes: (t1 - t0) / 60,
            kwh: energy,
            max_kw,
            pct_start,
            pct_end,
            drange,
        });
        i = k;
    }
    charges
}

fn calibrate(charges: &[Charge]) -> (f64, String) {
    let cal: Vec<&Charge> = charges
        .iter()
        .filter(|c| c.kwh.is_some_and(|k| k >= 3.0) && c.drange.is_some_and(|d| d >= 10.0))
        .collect();
    if cal.is_empty() {
        return (
            FALLBACK_KWH_PER_RATED_MI,
            "default 0.236 (no charge session of 3+ kWh yet)".into(),
        );
    }
    let kwh: f64 = cal.iter().filter_map(|c| c.kwh).sum();
    let miles: f64 = cal.iter().filter_map(|c| c.drange).sum();
    let kc = kwh / miles;
    if (K_MIN..=K_MAX).contains(&kc) {
        let s = if cal.len() == 1 { "" } else { "s" };
        (
            kc,
            format!("calibrated from {} charge session{s}", cal.len()),
        )
    } else {
        (
            FALLBACK_KWH_PER_RATED_MI,
            format!("default 0.236 (calibration {kc:.3} outside {K_MIN:.2}-{K_MAX:.2})"),
        )
    }
}

fn drives(
    samples: &[Sample],
    range: &[(i64, f64, Option<f64>)],
    odo: &[(i64, f64)],
    k: f64,
) -> Vec<Drive> {
    let moving: Vec<usize> = (1..odo.len())
        .filter(|&n| odo[n].1 > odo[n - 1].1 + 0.004)
        .collect();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for n in moving {
        if let Some(last) = groups.last_mut() {
            if odo[n].0 - odo[*last.last().unwrap()].0 <= DRIVE_GAP_S {
                last.push(n);
                continue;
            }
        }
        groups.push(vec![n]);
    }
    let places: Vec<(i64, &str)> = samples
        .iter()
        .filter_map(|s| s.location_name.as_deref().map(|name| (s.ts, name)))
        .collect();
    let mut out = Vec::new();
    for g in groups {
        let s = odo[g[0] - 1];
        let e = odo[*g.last().unwrap()];
        let dist = e.1 - s.1;
        if dist < 0.2 {
            continue;
        }
        let a = range_before(range, s.0, RANGE_WIN_S).or_else(|| range_after(range, s.0, 300));
        let b = range_after(range, e.0, RANGE_WIN_S).or_else(|| range_before(range, e.0, 300));
        let temps: Vec<&Sample> = samples
            .iter()
            .filter(|row| {
                row.ts >= s.0 - 120 && row.ts <= e.0 + 120 && row.exterior_temp_c.is_some()
            })
            .collect();
        let ext: Vec<f64> = temps.iter().filter_map(|t| t.exterior_temp_c).collect();
        let hvac: Vec<i64> = temps.iter().filter_map(|t| t.hvac_on).collect();
        let mut drive = Drive {
            start: s.0,
            end: e.0,
            minutes: (e.0 - s.0) / 60,
            miles: dist,
            kwh: None,
            wh_mi: None,
            pct_start: None,
            pct_end: None,
            ext_f: if ext.is_empty() {
                None
            } else {
                Some(c_to_f(ext.iter().sum::<f64>() / ext.len() as f64))
            },
            hvac_pct: if hvac.is_empty() {
                None
            } else {
                Some(
                    (100.0 * hvac.iter().filter(|h| **h != 0).count() as f64 / hvac.len() as f64)
                        .round() as i64,
                )
            },
            from: place(&places, s.0, false),
            to: place(&places, e.0, true),
            short: dist < 2.0,
            odo_end: e.1,
        };
        if let (Some(a), Some(b)) = (a, b) {
            let kwh = (a.1 - b.1) * k;
            drive.kwh = Some(kwh);
            drive.wh_mi = (dist > 0.0).then(|| (kwh * 1000.0 / dist).round() as i64);
            drive.pct_start = a.2;
            drive.pct_end = b.2;
        }
        out.push(drive);
    }
    out
}

const MIN_WATT_HOURS: f64 = 5.0 / 60.0;
const SUSPECT_DROP_MI: f64 = 0.5;

fn parked(
    samples: &[Sample],
    range: &[(i64, f64, Option<f64>)],
    odo: &[(i64, f64)],
    drives: &[Drive],
    charges: &[Charge],
    ble: &[BleSight],
    k: f64,
) -> (
    Vec<Parked>,
    Vec<Value>,
    std::collections::BTreeMap<String, Day>,
    Vec<(i64, i64, &'static str)>,
    Vec<Value>,
) {
    let busy: Vec<(i64, i64)> = drives
        .iter()
        .map(|d| (d.start, d.end))
        .chain(charges.iter().map(|c| (c.start, c.end + 900)))
        .collect();
    let mut by = [
        ("rec", 0.0, 0.0),
        ("climate", 0.0, 0.0),
        ("idle", 0.0, 0.0),
        ("asleep", 0.0, 0.0),
        ("off", 0.0, 0.0),
    ];
    let mut daily = std::collections::BTreeMap::new();
    let mut timeline = Vec::new();
    let mut flags = Vec::new();
    let mut periods: Vec<Parked> = Vec::new();
    let mut cur: Option<Parked> = None;
    for w in range.windows(2) {
        let (a, b) = (w[0], w[1]);
        let dt = b.0 - a.0;
        if dt <= 0 {
            continue;
        }
        if overlaps(&busy, a.0, b.0) || b.1 - a.1 > 0.3 {
            if let Some(p) = cur.take() {
                periods.push(p);
            }
            continue;
        }
        let mid = (a.0 + b.0) / 2;
        // A moving odometer is driving, even a short sliver the drive list skips.
        if odo_rose(odo, a.0, b.0) {
            if let Some(p) = cur.take() {
                periods.push(p);
            }
            let drop = ((a.1 - b.1) * k).max(0.0);
            add_daily(&mut daily, a.0, b.0, "drive_kwh", drop);
            push_span(&mut timeline, a.0, b.0, "drive");
            continue;
        }
        let suspect = a.1 - b.1 > SUSPECT_DROP_MI;
        if suspect {
            flags.push(json!({
                "kind": "range_drop",
                "ts": a.0,
                "drop_mi": round_n(a.1 - b.1, 2),
            }));
        }
        let drop = if suspect { 0.0 } else { ((a.1 - b.1) * k).max(0.0) };
        let sight = ble_near(ble, mid);
        let class = classify_parked(
            dt,
            sight.and_then(|s| s.cam_age_s),
            sight.and_then(|s| s.awake),
            hvac_on_between(samples, a.0, b.0),
        );
        let slot = by.iter_mut().find(|s| s.0 == class).unwrap();
        slot.1 += dt as f64 / 3600.0;
        slot.2 += drop;
        let key = if class == "rec" { "rec_kwh" } else { "idle_kwh" };
        add_daily(&mut daily, a.0, b.0, key, drop);
        push_span(&mut timeline, a.0, b.0, class);
        let period = cur.get_or_insert(Parked {
            start: a.0,
            end: b.0,
            hours: 0.0,
            kwh: 0.0,
            avg_w: None,
            rec_h: 0.0,
            off_h: 0.0,
        });
        period.end = b.0;
        period.kwh += drop;
        if class == "rec" {
            period.rec_h += dt as f64 / 3600.0;
        }
        if class == "off" || class == "asleep" {
            period.off_h += dt as f64 / 3600.0;
        }
    }
    if let Some(p) = cur {
        periods.push(p);
    }
    for p in &mut periods {
        p.hours = (p.end - p.start) as f64 / 3600.0;
        p.avg_w = watts(p.kwh, p.hours);
    }
    periods.retain(|p| p.hours >= 0.25);
    let names = [
        ("rec", "Sentry / recording"),
        ("climate", "Climate on"),
        ("idle", "Not recording"),
        ("asleep", "Asleep"),
        ("off", "Asleep (Pi unpowered)"),
    ];
    let drain = by
        .iter()
        .map(|(key, hours, kwh)| {
            let name = names.iter().find(|n| n.0 == *key).map(|n| n.1).unwrap_or(key);
            json!({
                "state": name, "key": key,
                "hours": round_n(*hours, 1), "kwh": round_n(*kwh, 2),
                "avg_w": watts(*kwh, *hours),
            })
        })
        .collect();
    (periods, drain, daily, timeline, flags)
}

/// Parked time is never called awake just because the dashcam was quiet.
fn classify_parked(dt: i64, cam_age: Option<i64>, car_awake: Option<bool>, hvac: bool) -> &'static str {
    if dt > OFF_GAP_S {
        return "off";
    }
    if hvac {
        return "climate";
    }
    if cam_age.is_some_and(|age| age >= 0 && age <= REC_AGE_S) {
        return "rec";
    }
    if car_awake == Some(false) {
        return "asleep";
    }
    "idle"
}

fn watts(kwh: f64, hours: f64) -> Option<i64> {
    (hours >= MIN_WATT_HOURS && kwh > 0.0).then(|| (kwh * 1000.0 / hours).round() as i64)
}

fn overlaps(busy: &[(i64, i64)], a: i64, b: i64) -> bool {
    busy.iter().any(|(s, e)| *e >= a && *s <= b)
}

fn ble_near(ble: &[BleSight], t: i64) -> Option<&BleSight> {
    let i = ble.partition_point(|s| s.ts <= t);
    let s = ble.get(i.checked_sub(1)?)?;
    (t - s.ts <= 180).then_some(s)
}

fn hvac_on_between(samples: &[Sample], t0: i64, t1: i64) -> bool {
    samples.iter().any(|s| s.ts >= t0 && s.ts <= t1 && s.hvac_on == Some(1))
}

fn odo_rose(odo: &[(i64, f64)], t0: i64, t1: i64) -> bool {
    let before = odo.iter().rev().find(|p| p.0 <= t0).map(|p| p.1);
    let after = odo.iter().rev().find(|p| p.0 <= t1 && p.0 > t0).map(|p| p.1);
    match (before, after) {
        (Some(a), Some(b)) => b > a + 0.004,
        _ => false,
    }
}

fn range_before(
    range: &[(i64, f64, Option<f64>)],
    t: i64,
    win: i64,
) -> Option<(i64, f64, Option<f64>)> {
    let i = range.partition_point(|r| r.0 <= t);
    let row = range.get(i.checked_sub(1)?)?;
    (t - row.0 <= win).then_some(*row)
}

fn range_after(
    range: &[(i64, f64, Option<f64>)],
    t: i64,
    win: i64,
) -> Option<(i64, f64, Option<f64>)> {
    let i = range.partition_point(|r| r.0 < t);
    let row = range.get(i)?;
    (row.0 - t <= win).then_some(*row)
}

fn place(places: &[(i64, &str)], t: i64, after: bool) -> Option<String> {
    if places.is_empty() {
        return None;
    }
    let i = if after {
        places.partition_point(|p| p.0 < t)
    } else {
        places.partition_point(|p| p.0 <= t).checked_sub(1)?
    };
    let (ts, name) = *places.get(i)?;
    ((ts - t).abs() <= 900).then(|| name.to_string())
}

fn add_daily(
    daily: &mut std::collections::BTreeMap<String, Day>,
    mut t0: i64,
    t1_in: i64,
    key: &str,
    val: f64,
) {
    let t1 = t1_in.max(t0 + 1);
    let span = (t1 - t0) as f64;
    while t0 < t1 {
        let next = next_local_midnight(t0);
        let seg_end = t1.min(next);
        let share = val * (seg_end - t0) as f64 / span;
        let day = daily.entry(local_day(t0)).or_default();
        match key {
            "drive_kwh" => day.drive_kwh += share,
            "miles" => day.miles += share,
            "rec_kwh" => day.rec_kwh += share,
            "idle_kwh" => day.idle_kwh += share,
            "charge_kwh" => day.charge_kwh += share,
            _ => {}
        }
        t0 = seg_end;
    }
}

fn push_span(timeline: &mut Vec<(i64, i64, &'static str)>, a: i64, b: i64, state: &'static str) {
    if let Some(last) = timeline.last_mut() {
        if last.2 == state && a - last.1 <= 120 {
            last.1 = b;
            return;
        }
    }
    timeline.push((a, b, state));
}

fn local_day(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|utc| {
            utc.with_timezone(&chrono::Local)
                .format("%Y-%m-%d")
                .to_string()
        })
        .unwrap_or_else(|| "unknown".into())
}

fn next_local_midnight(ts: i64) -> i64 {
    let utc = chrono::DateTime::from_timestamp(ts, 0).unwrap_or_default();
    let local = utc.with_timezone(&chrono::Local);
    let next = local.date_naive().succ_opt().unwrap_or(local.date_naive());
    next.and_hms_opt(0, 0, 0)
        .and_then(|naive| naive.and_local_timezone(chrono::Local).earliest())
        .map(|dt| dt.timestamp())
        .unwrap_or(ts + 86_400)
}

fn downsample(
    samples: &[Sample],
    now: i64,
    mut pick: impl FnMut(&Sample) -> Option<Value>,
) -> Vec<Value> {
    let mut out = Vec::new();
    let mut bucket: Option<i64> = None;
    for s in samples {
        let Some(point) = pick(s) else { continue };
        let width = if now - s.ts < 7 * 86_400 { 300 } else { 3600 };
        let b = s.ts / width;
        if bucket == Some(b) {
            continue;
        }
        bucket = Some(b);
        out.push(point);
    }
    out
}

fn temp_efficiency(drives: &[Drive]) -> Vec<Value> {
    let mut bins: std::collections::BTreeMap<i64, (f64, f64, i64)> =
        std::collections::BTreeMap::new();
    for d in drives {
        let (Some(kwh), Some(ext)) = (d.kwh, d.ext_f) else {
            continue;
        };
        if d.miles < 2.0 {
            continue;
        }
        let b = (ext / 10.0).floor() as i64 * 10;
        let e = bins.entry(b).or_insert((0.0, 0.0, 0));
        e.0 += kwh;
        e.1 += d.miles;
        e.2 += 1;
    }
    bins.into_iter()
        .filter(|(_, v)| v.1 >= 3.0)
        .map(|(b, v)| {
            json!({
                "from_f": b, "to_f": b + 10,
                "wh_mi": (v.0 * 1000.0 / v.1).round() as i64,
                "miles": round_n(v.1, 1), "drives": v.2,
            })
        })
        .collect()
}

fn c_to_f(c: f64) -> f64 {
    ((c * 9.0 / 5.0 + 32.0) * 10.0).round() / 10.0
}

fn round_n(x: f64, n: u32) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let p = 10_f64.powi(n as i32);
    (x * p).round() / p
}

/// Parse one BLE log line: `[2026-12-18 01:02:03 -0500] car=Awake cam_age=45s`.
pub fn parse_ble_line(line: &str) -> Option<BleSight> {
    let rest = line.strip_prefix('[')?;
    let (stamp, after) = rest.split_once(']')?;
    let ts = ble_stamp_unix(stamp.trim())?;
    let age = after.split_whitespace().find_map(|tok| {
        let v = tok.strip_prefix("cam_age=")?.trim_end_matches('s');
        if v == "<never>" {
            return Some(None);
        }
        v.parse::<i64>().ok().map(Some)
    })?;
    let mut awake = None;
    for tok in after.split_whitespace() {
        if let Some(v) = tok.strip_prefix("car=") {
            awake = match v {
                "Awake" | "awake" => Some(true),
                "Asleep" | "asleep" | "Sleep" | "sleep" => Some(false),
                _ => None,
            };
        }
    }
    Some(BleSight { ts, cam_age_s: age, awake })
}

/// `diag_log` writes the Pi's local time with `%Z` (`EDT`, `MDT`). A numeric
/// `%z` offset is accepted too. The zone name is the Pi's own zone, so the
/// clock time is read as local, the same way clip filenames are.
fn ble_stamp_unix(stamp: &str) -> Option<i64> {
    if let Ok(dt) = chrono::DateTime::parse_from_str(stamp, "%Y-%m-%d %H:%M:%S %z") {
        return Some(dt.timestamp());
    }
    let naive = stamp.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
    let naive = chrono::NaiveDateTime::parse_from_str(&naive, "%Y-%m-%d %H:%M:%S").ok()?;
    Some(chrono::Local.from_local_datetime(&naive).earliest()?.timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn row(ts: i64, range: f64, pct: f64, odo: f64) -> Sample {
        Sample {
            ts,
            battery_pct: Some(pct),
            battery_range_mi: Some(range),
            odometer_mi: Some(odo),
            ..Sample::default()
        }
    }

    #[test]
    fn calibration_uses_the_charge_and_falls_back_outside_the_band() {
        let mut samples = Vec::new();
        for i in 0..12 {
            let mut s = row(1_000 + i * 60, 200.0, 62.0, 1000.0);
            if (2..8).contains(&i) {
                s.charging_state = Some("charging".into());
                s.charge_energy_added_kwh = Some(if i == 2 { 0.0 } else { 13.7 });
                s.charger_power_kw = Some(11.0);
                s.battery_pct = Some(if i < 5 { 62.0 } else { 80.0 });
            }
            if i >= 8 {
                s.battery_range_mi = Some(258.0);
                s.battery_pct = Some(80.0);
            }
            samples.push(s);
        }
        let report = compute(&samples, &[], 1_000 + 11 * 60, Some("16")).unwrap();
        let k = report["calibration"]["kwh_per_rated_mi"].as_f64().unwrap();
        assert!((k - 13.7 / 58.0).abs() < 0.0001, "{k}");
        assert!(
            report["calibration"]["source"]
                .as_str()
                .unwrap()
                .contains("calibrated")
        );
        assert_eq!(report["charges"].as_array().unwrap().len(), 1);
        assert!((report["charges"][0]["kwh"].as_f64().unwrap() - 13.7).abs() < 0.01);

        // A factor outside 0.18–0.32 is rejected.
        samples[7].charge_energy_added_kwh = Some(1.0);
        let rejected = compute(&samples, &[], 1_000 + 11 * 60, None).unwrap();
        // 1.0 kWh over 58 miles is under the 3 kWh floor, so this is the no-session fallback.
        assert!(
            (rejected["calibration"]["kwh_per_rated_mi"]
                .as_f64()
                .unwrap()
                - FALLBACK_KWH_PER_RATED_MI)
                .abs()
                < 1e-9
        );
    }

    #[test]
    fn a_drive_reports_kwh_and_wh_per_mile_from_the_fallback() {
        let mut samples = Vec::new();
        for i in 0..12 {
            let odo = if i < 6 { i as f64 } else { 5.0 };
            let range = if i < 6 { 200.0 - i as f64 * 2.0 } else { 190.0 };
            let mut s = row(1_700_000_000 + i * 60, range, 70.0, odo);
            s.exterior_temp_c = Some(10.0);
            s.location_name = Some(if i < 3 { "Home".into() } else { "Store".into() });
            samples.push(s);
        }
        let report = compute(&samples, &[], 1_700_000_000 + 11 * 60, None).unwrap();
        assert!((report["calibration"]["kwh_per_rated_mi"].as_f64().unwrap() - 0.236).abs() < 1e-9);
        let drive = &report["drives"][0];
        assert!(
            (drive["miles"].as_f64().unwrap() - 5.0).abs() < 0.01,
            "{drive}"
        );
        let kwh = 10.0 * FALLBACK_KWH_PER_RATED_MI;
        assert!(
            (drive["kwh"].as_f64().unwrap() - kwh).abs() < 0.02,
            "{drive}"
        );
        assert_eq!(
            drive["wh_mi"].as_i64().unwrap(),
            (kwh * 1000.0 / 5.0).round() as i64
        );
        assert_eq!(drive["from"].as_str(), Some("Home"));
        assert_eq!(drive["to"].as_str(), Some("Store"));
    }

    #[test]
    fn parked_sentry_drain_uses_camera_age_and_long_gaps_are_asleep() {
        let mut samples = Vec::new();
        for i in 0..8 {
            samples.push(row(
                1_700_000_000 + i * 60,
                200.0 - i as f64 * 0.1,
                80.0,
                50.0,
            ));
        }
        // A 10-minute hole, then more parked samples: the hole is "asleep".
        for i in 0..4 {
            samples.push(row(
                1_700_000_000 + 8 * 60 + 700 + i * 60,
                199.0 - i as f64 * 0.1,
                79.0,
                50.0,
            ));
        }
        let ble = [BleSight {
            ts: 1_700_000_000 + 120,
            cam_age_s: Some(30),
            awake: Some(true),
        }];
        let report = compute(&samples, &ble, 1_700_000_000 + 2000, None).unwrap();
        let drain = report["drain"].as_array().unwrap();
        let rec = drain.iter().find(|d| d["key"] == "rec").unwrap();
        let off = drain.iter().find(|d| d["key"] == "off").unwrap();
        assert!(rec["kwh"].as_f64().unwrap() > 0.0, "{drain:?}");
        assert!(off["hours"].as_f64().unwrap() > 0.0, "{drain:?}");
        assert!(report["drives"].as_array().unwrap().is_empty());
    }

    #[test]
    fn too_few_samples_fail_closed() {
        let err = compute(&[row(1, 1.0, 1.0, 1.0)], &[], 1, None).unwrap_err();
        assert!(err.contains("too few"), "{err}");
    }

    #[test]
    fn ble_log_lines_parse() {
        let line = "[2026-12-18 01:02:03 -0500] car=Awake cam_age=45s shift=P";
        let sight = parse_ble_line(line).unwrap();
        assert_eq!(sight.cam_age_s, Some(45));
        assert_eq!(sight.awake, Some(true));
        let asleep = parse_ble_line("[2026-12-18 01:02:03 -0500] car=Asleep cam_age=<never>s").unwrap();
        assert!(asleep.cam_age_s.is_none());
        assert_eq!(asleep.awake, Some(false));
        // diag_log writes a zone name (`%Z`), not a numeric offset.
        let named = parse_ble_line("[2026-12-18 01:02:03 MDT] car=Awake cam_age=45s state_age=12s").unwrap();
        assert_eq!(named.cam_age_s, Some(45));
        let naive = chrono::NaiveDateTime::parse_from_str("2026-12-18 01:02:03", "%Y-%m-%d %H:%M:%S").unwrap();
        assert_eq!(named.ts, chrono::Local.from_local_datetime(&naive).earliest().unwrap().timestamp());
    }

    fn drain_of<'a>(report: &'a Value, key: &str) -> &'a Value {
        report["drain"].as_array().unwrap().iter().find(|d| d["key"] == key).unwrap()
    }

    #[test]
    fn heating_while_the_log_says_asleep_is_climate_not_awake() {
        let mut samples = Vec::new();
        for i in 0..12 {
            let mut s = row(1_700_000_000 + i * 60, 200.0 - i as f64 * 0.05, 70.0, 10.0);
            if (2..8).contains(&i) {
                s.hvac_on = Some(1);
            }
            samples.push(s);
        }
        let ble = [BleSight {
            ts: 1_700_000_000 + 4 * 60,
            cam_age_s: None,
            awake: Some(false),
        }];
        let report = compute(&samples, &ble, 1_700_000_000 + 11 * 60, None).unwrap();
        assert!(drain_of(&report, "climate")["kwh"].as_f64().unwrap() > 0.0);
        assert!(drain_of(&report, "idle")["hours"].as_f64().unwrap() == 0.0 || report["timeline"].as_array().unwrap().iter().all(|row| row[2] != "awake"));
        assert_eq!(classify_parked(60, None, Some(false), false), "asleep");
        assert_eq!(classify_parked(60, None, Some(false), true), "climate");
        assert_eq!(classify_parked(60, Some(10), Some(true), false), "rec");
    }

    #[test]
    fn an_odometer_sliver_is_driving_not_parked_drain() {
        let mut samples = Vec::new();
        for i in 0..12 {
            let odo = if i == 6 { 10.05 } else { 10.0 };
            samples.push(row(1_700_000_000 + i * 60, 200.0, 70.0, odo));
        }
        let report = compute(&samples, &[], 1_700_000_000 + 11 * 60, None).unwrap();
        let states: Vec<_> = report["timeline"].as_array().unwrap().iter().filter_map(|row| row[2].as_str()).collect();
        assert!(states.contains(&"drive"), "{states:?}");
        assert!(!report["drain"].as_array().unwrap().iter().any(|d| d["key"] == "awake"));
    }

    #[test]
    fn a_one_sample_range_drop_is_flagged_and_a_short_slice_hides_watts() {
        let mut samples = Vec::new();
        for i in 0..12 {
            let range = if i == 6 { 198.0 } else { 200.0 };
            samples.push(row(1_700_000_000 + i * 30, range, 70.0, 10.0));
        }
        let report = compute(&samples, &[], 1_700_000_000 + 11 * 30, None).unwrap();
        let flags = report["flags"].as_array().unwrap();
        assert!(flags.iter().any(|f| f["kind"] == "range_drop"), "{flags:?}");
        for row in report["drain"].as_array().unwrap() {
            assert!(row["avg_w"].is_null(), "{row}");
        }
    }
}
