//! GET /api/energy — estimated driving, charging, and parked energy.
//!
//! Computed in-process from drive-data.db. A short cache keeps the UI's
//! 60-second refresh off the telemetry table. The page is off until
//! ENERGY_PAGE_ENABLED is true, so a Pi that never opens it does not
//! scan the database.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::Query;
use axum::http::StatusCode;
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};

use sentryusb_drives::energy::{self, BleSight, Sample};

const CACHE_SECS: u64 = 60;
const BLE_LOG: &str = "/mutable/sentryusb-ble.log";
const BLE_TAIL_BYTES: u64 = 8 * 1024 * 1024;

struct Cache {
    at: Instant,
    body: Value,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
static REFRESHING: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CacheHit {
    Fresh,
    Stale,
    Miss,
}

fn cache_hit(age: Option<Duration>) -> CacheHit {
    match age {
        Some(age) if age < Duration::from_secs(CACHE_SECS) => CacheHit::Fresh,
        Some(_) => CacheHit::Stale,
        None => CacheHit::Miss,
    }
}

pub async fn get_energy(
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    let enabled = energy_enabled();
    if q.contains_key("meta") || !enabled {
        return (
            StatusCode::OK,
            Json(json!({"ok": true, "enabled": enabled})),
        );
    }
    let cached = CACHE.lock().ok().and_then(|guard| {
        guard.as_ref().map(|hit| (cache_hit(Some(hit.at.elapsed())), hit.body.clone()))
    });
    match cached {
        Some((CacheHit::Fresh, body)) => return (StatusCode::OK, Json(body)),
        Some((CacheHit::Stale, mut body)) => {
            refresh_in_background();
            if let Some(obj) = body.as_object_mut() {
                obj.insert("refreshing".into(), json!(true));
            }
            return (StatusCode::OK, Json(body));
        }
        _ => {}
    }
    if let Some(saved) = load_report(&report_path()) {
        if cache_hit(Some(report_age(&saved))) == CacheHit::Fresh {
            store_cache(&saved);
            return (StatusCode::OK, Json(saved));
        }
        refresh_in_background();
        return (StatusCode::OK, Json(with_refreshing(saved)));
    }
    // One cold build. A second request that arrives while it runs waits on
    // the same flag and then reads whatever the first build stored.
    if REFRESHING.swap(true, Ordering::AcqRel) {
        for _ in 0..40 {
            tokio::time::sleep(Duration::from_millis(250)).await;
            if let Some((CacheHit::Fresh, body)) = CACHE.lock().ok().and_then(|guard| {
                guard.as_ref().map(|hit| (cache_hit(Some(hit.at.elapsed())), hit.body.clone()))
            }) {
                return (StatusCode::OK, Json(body));
            }
            if !REFRESHING.load(Ordering::Acquire) {
                break;
            }
        }
    }
    let body = match tokio::task::spawn_blocking(build).await {
        Ok(body) => body,
        Err(e) => json!({"ok": false, "enabled": true, "error": format!("energy task failed: {e}")}),
    };
    store_cache(&body);
    REFRESHING.store(false, Ordering::Release);
    (StatusCode::OK, Json(body))
}

fn store_cache(body: &Value) {
    if body.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return;
    }
    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some(Cache { at: Instant::now(), body: body.clone() });
    }
    let _ = save_report(&report_path(), body);
}

fn report_path() -> std::path::PathBuf {
    std::path::Path::new(sentryusb_config::mutable_dir()).join("sentryusb-energy-report.json")
}

/// The saved report lives on the data partition. Footage images are refused.
pub(crate) fn report_path_allowed(path: &std::path::Path) -> bool {
    let text = path.to_string_lossy();
    !text.contains("/backingfiles/") && !text.ends_with(".bin")
}

fn save_report(path: &std::path::Path, body: &Value) -> bool {
    if !report_path_allowed(path) {
        return false;
    }
    let Ok(bytes) = serde_json::to_vec(body) else {
        return false;
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("json.new");
    std::fs::write(&tmp, &bytes).and_then(|()| std::fs::rename(&tmp, path)).is_ok()
}

fn load_report(path: &std::path::Path) -> Option<Value> {
    if !report_path_allowed(path) {
        return None;
    }
    let body: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    (body.get("ok").and_then(|v| v.as_bool()) == Some(true)).then_some(body)
}

fn report_age(body: &Value) -> Duration {
    let Some(ts) = body.get("generated_at").and_then(|v| v.as_i64()) else {
        return Duration::from_secs(CACHE_SECS);
    };
    let now = chrono::Utc::now().timestamp();
    Duration::from_secs(now.saturating_sub(ts) as u64)
}

fn with_refreshing(mut body: Value) -> Value {
    if let Some(obj) = body.as_object_mut() {
        obj.insert("refreshing".into(), json!(true));
    }
    body
}

fn refresh_in_background() {
    if REFRESHING.swap(true, Ordering::AcqRel) {
        return;
    }
    tokio::spawn(async move {
        if let Ok(body) = tokio::task::spawn_blocking(build).await {
            store_cache(&body);
        }
        REFRESHING.store(false, Ordering::Release);
    });
}

pub(crate) fn energy_enabled() -> bool {
    let path = sentryusb_config::find_config_path();
    let (active, _) = sentryusb_config::parse_file(path).unwrap_or_default();
    flag_on(active.get("ENERGY_PAGE_ENABLED").map(String::as_str))
}

fn flag_on(value: Option<&str>) -> bool {
    matches!(
        value
            .map(str::trim)
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("true" | "yes" | "1" | "on")
    )
}

fn build() -> Value {
    let path = std::path::Path::new(sentryusb_drives::db::DEFAULT_DATA_PATH);
    if !path.is_file() {
        return json!({"ok": false, "enabled": true, "error": "drive-data.db is not available yet"});
    }
    let conn = match Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) {
        Ok(conn) => conn,
        Err(e) => {
            return json!({"ok": false, "enabled": true, "error": format!("could not read drive-data.db read-only: {e}")});
        }
    };
    let _ = conn.busy_timeout(Duration::from_secs(8));
    let _ = conn.pragma_update(None, "query_only", true);
    let columns = match table_columns(&conn, "telemetry_samples") {
        Ok(c) if !c.is_empty() => c,
        Ok(_) => {
            return json!({"ok": false, "enabled": true, "error": "table telemetry_samples not found (schema changed)"});
        }
        Err(e) => {
            return json!({"ok": false, "enabled": true, "error": format!("could not read telemetry schema: {e}")});
        }
    };
    const REQUIRED: &[&str] = &[
        "ts",
        "battery_pct",
        "battery_range_mi",
        "odometer_mi",
        "charging_state",
        "charge_energy_added_kwh",
        "charger_power_kw",
        "interior_temp_c",
        "exterior_temp_c",
        "hvac_on",
    ];
    let missing: Vec<_> = REQUIRED
        .iter()
        .filter(|c| !columns.iter().any(|have| have == *c))
        .copied()
        .collect();
    if !missing.is_empty() {
        return json!({"ok": false, "enabled": true, "error": format!("telemetry_samples is missing columns {missing:?} (schema changed)")});
    }
    let schema_version = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get::<_, String>(0),
        )
        .ok();
    let samples = match load_samples(&conn, &columns) {
        Ok(s) => s,
        Err(e) => {
            return json!({"ok": false, "enabled": true, "error": format!("could not read telemetry: {e}")});
        }
    };
    let ble = read_ble_tail();
    let now = chrono::Utc::now().timestamp();
    match energy::compute(&samples, &ble, now, schema_version.as_deref()) {
        Ok(mut v) => {
            fill_route_names(&conn, &mut v);
            v
        }
        Err(e) => json!({"ok": false, "enabled": true, "error": e, "generated_at": now}),
    }
}

/// When telemetry has no place name, use the trip's stored start and end names.
fn fill_route_names(conn: &Connection, body: &mut Value) {
    let Some(drives) = body.get_mut("drives").and_then(|v| v.as_array_mut()) else { return };
    let Ok(mut stmt) = conn.prepare("SELECT file, start_ts, location_name_start, location_name_end FROM routes WHERE location_name_start IS NOT NULL OR location_name_end IS NOT NULL") else { return };
    let Ok(rows) = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<i64>>(1)?, row.get::<_, Option<String>>(2)?, row.get::<_, Option<String>>(3)?))) else { return };
    let named: Vec<(i64, Option<String>, Option<String>)> = rows.flatten().filter_map(|(file, ts, start, end)| {
        let when = ts.or_else(|| sentryusb_drives::aggregate_telemetry::window_for_route_file(&file).map(|window| window.0))?;
        Some((when, start, end))
    }).collect();
    if named.is_empty() { return; }
    for drive in drives {
        let Some(start) = drive.get("start").and_then(|v| v.as_i64()) else { continue };
        let Some((_, from, to)) = named.iter().min_by_key(|(ts, _, _)| (ts - start).abs()) else { continue };
        if drive.get("from").and_then(|v| v.as_str()).unwrap_or("").is_empty() {
            if let Some(name) = from { drive["from"] = Value::String(name.clone()); }
        }
        if drive.get("to").and_then(|v| v.as_str()).unwrap_or("").is_empty() {
            if let Some(name) = to { drive["to"] = Value::String(name.clone()); }
        }
    }
}

fn table_columns(conn: &Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
    rows.collect()
}

fn load_samples(conn: &Connection, columns: &[String]) -> rusqlite::Result<Vec<Sample>> {
    let col = |name: &str| -> String {
        if columns.iter().any(|c| c == name) {
            name.to_string()
        } else {
            "NULL".to_string()
        }
    };
    let sql = format!(
        "SELECT ts, battery_pct, battery_range_mi, odometer_mi, charging_state, \
         charge_energy_added_kwh, charger_power_kw, interior_temp_c, exterior_temp_c, hvac_on, \
         {fl}, {fr}, {rl}, {rr}, {loc} \
         FROM telemetry_samples ORDER BY ts",
        fl = col("tire_fl_psi"),
        fr = col("tire_fr_psi"),
        rl = col("tire_rl_psi"),
        rr = col("tire_rr_psi"),
        loc = col("location_name"),
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |row| {
        Ok(Sample {
            ts: row.get(0)?,
            battery_pct: flex_f64(row, 1)?,
            battery_range_mi: flex_f64(row, 2)?,
            odometer_mi: flex_f64(row, 3)?,
            charging_state: row.get(4)?,
            charge_energy_added_kwh: flex_f64(row, 5)?,
            charger_power_kw: flex_f64(row, 6)?,
            interior_temp_c: flex_f64(row, 7)?,
            exterior_temp_c: flex_f64(row, 8)?,
            hvac_on: flex_i64(row, 9)?,
            tire_fl_psi: flex_f64(row, 10)?,
            tire_fr_psi: flex_f64(row, 11)?,
            tire_rl_psi: flex_f64(row, 12)?,
            tire_rr_psi: flex_f64(row, 13)?,
            location_name: row.get(14)?,
        })
    })?;
    rows.collect()
}

fn flex_f64(row: &rusqlite::Row<'_>, idx: usize) -> rusqlite::Result<Option<f64>> {
    let value: Option<rusqlite::types::Value> = row.get(idx)?;
    Ok(match value {
        Some(rusqlite::types::Value::Real(n)) if n.is_finite() => Some(n),
        Some(rusqlite::types::Value::Integer(n)) => Some(n as f64),
        _ => None,
    })
}

fn flex_i64(row: &rusqlite::Row<'_>, idx: usize) -> rusqlite::Result<Option<i64>> {
    let value: Option<rusqlite::types::Value> = row.get(idx)?;
    Ok(match value {
        Some(rusqlite::types::Value::Integer(n)) => Some(n),
        Some(rusqlite::types::Value::Real(n)) if n.is_finite() => Some(n as i64),
        _ => None,
    })
}

fn read_ble_tail() -> Vec<BleSight> {
    let file = match std::fs::File::open(BLE_LOG) {
        Ok(f) => f,
        Err(_) => return Vec::new(),
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut reader = std::io::BufReader::new(file);
    if len > BLE_TAIL_BYTES {
        let _ = std::io::Seek::seek(&mut reader, std::io::SeekFrom::Start(len - BLE_TAIL_BYTES));
    }
    let mut text = String::new();
    let _ = std::io::Read::read_to_string(&mut reader, &mut text);
    text.lines().filter_map(energy::parse_ble_line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_is_off_unless_the_setting_is_on() {
        assert!(!flag_on(None));
        assert!(!flag_on(Some("false")));
        assert!(!flag_on(Some("")));
        assert!(flag_on(Some("true")));
        assert!(flag_on(Some("YES")));
    }

    #[test]
    fn a_fresh_report_is_reused_and_an_old_one_is_stale() {
        assert_eq!(cache_hit(None), CacheHit::Miss);
        assert_eq!(cache_hit(Some(Duration::from_secs(10))), CacheHit::Fresh);
        assert_eq!(cache_hit(Some(Duration::from_secs(CACHE_SECS))), CacheHit::Stale);
    }

    #[test]
    fn a_saved_report_round_trips_and_is_not_written_onto_footage() {
        let dir = std::env::temp_dir().join(format!("sentryusb-energy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sentryusb-energy-report.json");
        let body = json!({"ok": true, "generated_at": 1_700_000_000, "driving": []});
        assert!(save_report(&path, &body));
        let loaded = load_report(&path).unwrap();
        assert_eq!(loaded.get("generated_at").and_then(|v| v.as_i64()), Some(1_700_000_000));
        assert!(report_path_allowed(&path));
        assert!(!report_path_allowed(std::path::Path::new("/backingfiles/cam_disk.bin")));
        assert!(!save_report(std::path::Path::new("/backingfiles/snap.bin"), &body));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
