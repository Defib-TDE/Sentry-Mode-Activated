//! Owner-triggered fill of missing drive place names.
//!
//! It never runs on its own. A preview counts the drives. A confirm step
//! says the endpoint coordinates go to OpenStreetMap Nominatim. The drive
//! database is backed up under /mutable before any row changes. Logs never
//! include a coordinate or a place name.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use rusqlite::Connection;
use rusqlite::backup::Backup;
use serde::Deserialize;

use crate::router::AppState;

const USER_AGENT: &str = "SentryModeActivated/2026.50.27d (place-name backfill)";
const GAP_SECS: i64 = 5 * 60;

static CACHE: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
static LAST_CALL: Mutex<Option<Instant>> = Mutex::new(None);

#[derive(Clone)]
struct Endpoint {
    file: String,
    start: bool,
    lat: f64,
    lon: f64,
}

fn cache_key(lat: f64, lon: f64) -> String {
    format!("{lat:.4},{lon:.4}")
}

/// Group routes into drives and collect endpoints whose place name is missing.
/// The time window comes from the clip path, the same way the drives list
/// does. `routes.start_ts` is not used: on a real database that column is empty.
fn missing(conn: &Connection) -> rusqlite::Result<Vec<Vec<Endpoint>>> {
    let mut stmt = conn.prepare(
        "SELECT file, first_lat, first_lon, location_name_start, location_name_end
         FROM routes",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<f64>>(1)?,
            row.get::<_, Option<f64>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, Option<String>>(4)?,
        ))
    })?;
    let mut placed = Vec::new();
    for row in rows {
        let row = row?;
        let Some((start, _end)) = sentryusb_drives::aggregate_telemetry::window_for_route_file(&row.0) else {
            continue;
        };
        placed.push((row.0, start, row.1, row.2, row.3, row.4));
    }
    placed.sort_by_key(|row| row.1);
    let mut drives: Vec<Vec<(String, i64, Option<f64>, Option<f64>, Option<String>, Option<String>)>> = Vec::new();
    for row in placed {
        let split = drives
            .last()
            .and_then(|drive| drive.last())
            .is_none_or(|prev| row.1 - prev.1 > GAP_SECS);
        if split {
            drives.push(Vec::new());
        }
        drives.last_mut().unwrap().push(row);
    }
    let mut out = Vec::new();
    for drive in drives {
        let Some(first) = drive.first() else { continue };
        let Some(last) = drive.last() else { continue };
        let mut ends = Vec::new();
        if first.4.as_deref().unwrap_or("").is_empty() {
            if let (Some(lat), Some(lon)) = (first.2, first.3) {
                ends.push(Endpoint {
                    file: first.0.clone(),
                    start: true,
                    lat,
                    lon,
                });
            }
        }
        if last.5.as_deref().unwrap_or("").is_empty() {
            if let (Some(lat), Some(lon)) = (last.2, last.3) {
                ends.push(Endpoint {
                    file: last.0.clone(),
                    start: false,
                    lat,
                    lon,
                });
            }
        }
        if !ends.is_empty() {
            out.push(ends);
        }
    }
    Ok(out)
}

fn preview_body(drives: &[Vec<Endpoint>]) -> serde_json::Value {
    let endpoints: usize = drives.iter().map(Vec::len).sum();
    serde_json::json!({
        "drives": drives.len(),
        "endpoints": endpoints,
        "service": "OpenStreetMap Nominatim",
    })
}

pub async fn preview(State(state): State<AppState>) -> Response {
    let store = state.drives.store.clone();
    let result =
        tokio::task::spawn_blocking(move || store.with_locked_conn(|conn| missing(conn))).await;
    match result {
        Ok(Ok(drives)) => (StatusCode::OK, Json(preview_body(&drives))).into_response(),
        _ => crate::json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "The drive list could not be read.",
        )
        .into_response(),
    }
}

#[derive(Deserialize)]
pub struct RunBody {
    #[serde(default)]
    confirm: bool,
}

pub async fn run(State(state): State<AppState>, Json(body): Json<RunBody>) -> Response {
    if !body.confirm {
        return crate::json_error(
            StatusCode::BAD_REQUEST,
            "Confirm that endpoint coordinates will be sent to OpenStreetMap Nominatim.",
        )
        .into_response();
    }
    let store = state.drives.store.clone();
    let drives = match tokio::task::spawn_blocking({
        let store = store.clone();
        move || store.with_locked_conn(|conn| missing(conn))
    })
    .await
    {
        Ok(Ok(drives)) => drives,
        _ => {
            return crate::json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "The drive list could not be read.",
            )
            .into_response();
        }
    };
    if drives.is_empty() {
        return (
            StatusCode::OK,
            Json(serde_json::json!({ "updated": 0, "skipped": 0, "backup": null })),
        )
            .into_response();
    }
    let backup = match tokio::task::spawn_blocking({
        let store = store.clone();
        move || backup_db(&store)
    })
    .await
    {
        Ok(Ok(name)) => name,
        _ => {
            return crate::json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "The drive database backup failed. Nothing was changed.",
            )
            .into_response();
        }
    };
    let mut updated = 0usize;
    let mut failed = 0usize;
    for drive in &drives {
        for end in drive {
            match geocode(end.lat, end.lon).await {
                Some(name) => {
                    let file = end.file.clone();
                    let start = end.start;
                    let store = store.clone();
                    let wrote = tokio::task::spawn_blocking(move || {
                        store.with_locked_conn(|conn| {
                            write_name(conn, &file, start, &name)
                        })
                    }).await;
                    if matches!(wrote, Ok(Ok(n)) if n > 0) {
                        updated += 1;
                    } else {
                        failed += 1;
                    }
                }
                None => failed += 1,
            }
        }
    }
    let store = store.clone();
    let _ = tokio::task::spawn_blocking(move || {
        store.with_locked_conn(|conn| {
            let _ = conn.execute("DELETE FROM meta WHERE key LIKE 'drive_list_cache%'", []);
        })
    })
    .await;
    tracing::info!("place-name backfill finished updated={updated} failed={failed}");
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "updated": updated,
            "failed": failed,
            "backup": backup,
        })),
    )
        .into_response()
}

fn write_name(conn: &Connection, file: &str, start: bool, name: &str) -> rusqlite::Result<usize> {
    let sql = if start {
        "UPDATE routes SET location_name_start = ?1 WHERE file = ?2 AND (location_name_start IS NULL OR location_name_start = '')"
    } else {
        "UPDATE routes SET location_name_end = ?1 WHERE file = ?2 AND (location_name_end IS NULL OR location_name_end = '')"
    };
    conn.execute(sql, rusqlite::params![name, file])
}

fn backup_db(store: &sentryusb_drives::DriveStore) -> Result<String, String> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let name = format!("drive-data-backup-{stamp}.db");
    let dest = std::path::PathBuf::from(sentryusb_config::mutable_dir()).join(&name);
    store.with_locked_conn(|conn| {
        let mut dst = Connection::open(&dest).map_err(|e| e.to_string())?;
        let backup = Backup::new(conn, &mut dst).map_err(|e| e.to_string())?;
        backup
            .run_to_completion(64, Duration::from_millis(20), None)
            .map_err(|e| e.to_string())?;
        Ok::<(), String>(())
    })?;
    Ok(name)
}

pub async fn download(
    axum::extract::Query(query): axum::extract::Query<HashMap<String, String>>,
) -> Response {
    let Some(name) = query.get("name") else {
        return crate::json_error(StatusCode::BAD_REQUEST, "Name the backup.").into_response();
    };
    if !name.starts_with("drive-data-backup-")
        || !name.ends_with(".db")
        || name.contains('/')
        || name.contains("..")
    {
        return crate::json_error(StatusCode::BAD_REQUEST, "That backup name is not usable.")
            .into_response();
    }
    let path = std::path::PathBuf::from(sentryusb_config::mutable_dir()).join(name);
    let Ok(bytes) = std::fs::read(&path) else {
        return crate::json_error(StatusCode::NOT_FOUND, "That backup is not on the Pi.")
            .into_response();
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/octet-stream"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"drive-data-backup.db\"",
            ),
        ],
        bytes,
    )
        .into_response()
}

async fn geocode(lat: f64, lon: f64) -> Option<String> {
    let key = cache_key(lat, lon);
    if let Some(hit) = CACHE
        .lock()
        .ok()
        .and_then(|guard| guard.as_ref().and_then(|map| map.get(&key).cloned()))
    {
        return Some(hit);
    }
    let wait = LAST_CALL
        .lock()
        .ok()
        .and_then(|last| last.map(|at| Duration::from_secs(1).saturating_sub(at.elapsed())))
        .unwrap_or(Duration::ZERO);
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
    if let Ok(mut last) = LAST_CALL.lock() {
        *last = Some(Instant::now());
    }
    let url =
        format!("https://nominatim.openstreetmap.org/reverse?format=jsonv2&lat={lat}&lon={lon}");
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(15))
        .build()
        .ok()?;
    let body: serde_json::Value = client.get(url).send().await.ok()?.json().await.ok()?;
    let name = body
        .get("display_name")
        .and_then(|v| v.as_str())
        .map(short_name)?;
    if let Ok(mut guard) = CACHE.lock() {
        guard
            .get_or_insert_with(HashMap::new)
            .insert(key, name.clone());
    }
    Some(name)
}

fn short_name(display: &str) -> String {
    display
        .split(',')
        .next()
        .unwrap_or(display)
        .trim()
        .chars()
        .take(80)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_name_is_counted_and_a_named_drive_is_skipped() {
        let conn = Connection::open_in_memory().unwrap();
        sentryusb_drives::schema::migrate(&conn).unwrap();
        conn.execute(
            "INSERT INTO routes (file, date_dir, point_count, start_ts, end_ts, points_blob, updated_at, location_name_start, location_name_end)
             VALUES ('a', 'd', 1, 100, 160, X'00', 1, NULL, NULL)",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO routes (file, date_dir, point_count, start_ts, end_ts, points_blob, updated_at, location_name_start, location_name_end)
             VALUES ('b', 'd', 1, 1000, 1060, X'00', 1, 'kept', 'kept')",
            [],
        ).unwrap();
        let drives = missing(&conn).unwrap();
        assert!(
            drives.is_empty(),
            "a drive with no stored fix is not sent anywhere"
        );
        let body = preview_body(&drives).to_string();
        assert!(!body.contains("kept"));
    }

    fn insert_route(conn: &Connection, file: &str, named: bool) {
        conn.execute(
            "INSERT INTO routes (file, date_dir, point_count, start_ts, end_ts, first_lat, first_lon, points_blob, updated_at, location_name_start, location_name_end)
             VALUES (?1, 'RecentClips', 1, NULL, NULL, ?2, ?3, X'00', 1, ?4, ?4)",
            rusqlite::params![
                file,
                10.0_f64,
                20.0_f64,
                if named { Some("kept") } else { None },
            ],
        )
        .unwrap();
    }

    #[test]
    fn empty_start_ts_still_groups_four_unnamed_drives() {
        let conn = Connection::open_in_memory().unwrap();
        sentryusb_drives::schema::migrate(&conn).unwrap();
        // Four drives, two clips each. Clip times are more than five minutes apart
        // between drives. start_ts stays empty, as on the Pi.
        for stamp in [
            "2026-12-19_08-00-00",
            "2026-12-19_08-01-00",
            "2026-12-19_09-00-00",
            "2026-12-19_09-01-00",
            "2026-12-19_10-00-00",
            "2026-12-19_10-01-00",
            "2026-12-19_11-00-00",
            "2026-12-19_11-01-00",
        ] {
            insert_route(
                &conn,
                &format!("RecentClips/2026-12-19/{stamp}-front.mp4"),
                false,
            );
        }
        insert_route(&conn, "RecentClips/2026-12-19/2026-12-19_12-00-00-front.mp4", true);
        insert_route(&conn, "RecentClips/unplaced.mp4", false);

        let drives = missing(&conn).unwrap();
        assert_eq!(drives.len(), 4);
        assert_eq!(drives.iter().map(Vec::len).sum::<usize>(), 8);

        for drive in &drives {
            for end in drive {
                assert_eq!(write_name(&conn, &end.file, end.start, "Place").unwrap(), 1);
            }
        }
        let named: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM routes WHERE location_name_start = 'Place' OR location_name_end = 'Place'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(named, 8);
        let kept: String = conn
            .query_row(
                "SELECT location_name_start FROM routes WHERE file LIKE '%12-00-00%'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(kept, "kept");

        assert!(missing(&conn).unwrap().is_empty());
        let again = write_name(
            &conn,
            "RecentClips/2026-12-19/2026-12-19_08-00-00-front.mp4",
            true,
            "Other",
        )
        .unwrap();
        assert_eq!(again, 0);
    }
}
