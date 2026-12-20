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

fn blank(name: &Option<String>) -> bool {
    name.as_deref().unwrap_or("").is_empty()
}

/// Endpoints the drives list would show as blank.
///
/// The list is built by the same drive index the drives API uses. A drive's
/// start name is the first included clip's `location_name_start`, and its end
/// name is the last included clip's `location_name_end`. Parked one-point
/// clips at the edge of a drive are left out of that index, so a name written
/// onto one of those clips never appears.
fn missing(store: &sentryusb_drives::DriveStore) -> Result<Vec<Vec<Endpoint>>, String> {
    let (_, index) = store.drive_index().map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for i in 0..index.len() {
        let Some(files) = index.files(i) else { continue };
        let Some(first) = files.first() else { continue };
        let Some(last) = files.last() else { continue };
        let ends = store.with_read_conn(|conn| {
            let mut ends = Vec::new();
            if let Some(end) = endpoint(conn, first, true)? {
                ends.push(end);
            }
            if let Some(end) = endpoint(conn, last, false)? {
                ends.push(end);
            }
            Ok::<_, rusqlite::Error>(ends)
        }).map_err(|e| e.to_string())?;
        // The drives list shows a name when any included clip has one.
        // Ask the same question before deciding this drive is blank.
        let shown = store.with_read_conn(|conn| shown_names(conn, &files)).map_err(|e| e.to_string())?;
        let mut needed = Vec::new();
        for end in ends {
            let blank_end = if end.start { blank(&shown.0) } else { blank(&shown.1) };
            if blank_end {
                needed.push(end);
            }
        }
        if !needed.is_empty() {
            out.push(needed);
        }
    }
    Ok(out)
}

fn shown_names(conn: &Connection, files: &[String]) -> rusqlite::Result<(Option<String>, Option<String>)> {
    let mut start = None;
    let mut end = None;
    for file in files {
        let row = conn.query_row(
            "SELECT location_name_start, location_name_end FROM routes WHERE file = ?1",
            [file],
            |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, Option<String>>(1)?)),
        )?;
        if start.is_none() && !blank(&row.0) {
            start = row.0;
        }
        if !blank(&row.1) {
            end = row.1;
        }
    }
    Ok((start, end))
}

fn endpoint(conn: &Connection, file: &str, start: bool) -> rusqlite::Result<Option<Endpoint>> {
    let row = conn.query_row(
        "SELECT location_name_start, location_name_end, start_lat, start_lon, end_lat, end_lon, first_lat, first_lon
         FROM routes WHERE file = ?1",
        [file],
        |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<f64>>(2)?,
                row.get::<_, Option<f64>>(3)?,
                row.get::<_, Option<f64>>(4)?,
                row.get::<_, Option<f64>>(5)?,
                row.get::<_, Option<f64>>(6)?,
                row.get::<_, Option<f64>>(7)?,
            ))
        },
    )?;
    let already = if start { &row.0 } else { &row.1 };
    if !blank(already) {
        return Ok(None);
    }
    let (lat, lon) = if start {
        (row.2.or(row.6), row.3.or(row.7))
    } else {
        (row.4.or(row.6), row.5.or(row.7))
    };
    Ok(match (lat, lon) {
        (Some(lat), Some(lon)) => Some(Endpoint { file: file.to_string(), start, lat, lon }),
        _ => None,
    })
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
        tokio::task::spawn_blocking(move || missing(&store)).await;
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
        move || missing(&store)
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
            match geocode(&store, end.lat, end.lon).await {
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
        "UPDATE routes SET location_name_start = ?1, updated_at = updated_at + 1 WHERE file = ?2 AND (location_name_start IS NULL OR location_name_start = '')"
    } else {
        "UPDATE routes SET location_name_end = ?1, updated_at = updated_at + 1 WHERE file = ?2 AND (location_name_end IS NULL OR location_name_end = '')"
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

async fn geocode(store: &sentryusb_drives::DriveStore, lat: f64, lon: f64) -> Option<String> {
    let key = cache_key(lat, lon);
    if let Some(hit) = CACHE
        .lock()
        .ok()
        .and_then(|guard| guard.as_ref().and_then(|map| map.get(&key).cloned()))
    {
        return Some(hit);
    }
    if let Some(hit) = store.with_read_conn(|conn| remembered_name(conn, lat, lon)) {
        if let Ok(mut guard) = CACHE.lock() {
            guard.get_or_insert_with(HashMap::new).insert(key.clone(), hit.clone());
        }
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

/// A name already stored for this same point, so the lookup is not repeated.
fn remembered_name(conn: &Connection, lat: f64, lon: f64) -> Option<String> {
    let key = cache_key(lat, lon);
    let mut stmt = conn
        .prepare(
            "SELECT location_name_start, location_name_end, start_lat, start_lon, end_lat, end_lon, first_lat, first_lon FROM routes",
        )
        .ok()?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<f64>>(2)?,
                row.get::<_, Option<f64>>(3)?,
                row.get::<_, Option<f64>>(4)?,
                row.get::<_, Option<f64>>(5)?,
                row.get::<_, Option<f64>>(6)?,
                row.get::<_, Option<f64>>(7)?,
            ))
        })
        .ok()?;
    for row in rows.flatten() {
        let start_key = match (row.2.or(row.6), row.3.or(row.7)) {
            (Some(a), Some(b)) => cache_key(a, b),
            _ => String::new(),
        };
        let end_key = match (row.4.or(row.6), row.5.or(row.7)) {
            (Some(a), Some(b)) => cache_key(a, b),
            _ => String::new(),
        };
        if start_key == key && !blank(&row.0) {
            return row.0;
        }
        if end_key == key && !blank(&row.1) {
            return row.1;
        }
    }
    None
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

    fn add_drive_clip(store: &sentryusb_drives::DriveStore, stamp: &str, parked: bool) {
        let file = format!("RecentClips/2026-12-19/{stamp}-front.mp4");
        let points = if parked {
            vec![[10.0, 20.0]]
        } else {
            vec![[10.0, 20.0], [10.01, 20.01]]
        };
        let gear = if parked { 0 } else { 4 };
        let gears = vec![gear; points.len()];
        let zeros = vec![0.0; points.len()];
        let ap = vec![0; points.len()];
        store
            .add_route(
                &file,
                "RecentClips/2026-12-19",
                &points,
                &gears,
                &ap,
                &zeros,
                &zeros,
                if parked { 1 } else { 0 },
                points.len() as u32,
                &[sentryusb_drives::GearRun { gear, frames: points.len() as u32 }],
                &[],
            )
            .unwrap();
        store.with_locked_conn(|conn| {
            conn.execute("UPDATE routes SET start_ts = NULL, end_ts = NULL WHERE file = ?1", [&file]).unwrap();
        });
    }

    fn shown(store: &sentryusb_drives::DriveStore) -> Vec<(Option<String>, Option<String>)> {
        let json = store.get_cached_drives_json().unwrap();
        let drives: Vec<sentryusb_drives::DriveSummary> = serde_json::from_str(&json).unwrap();
        drives.into_iter().map(|drive| (drive.start_location, drive.end_location)).collect()
    }

    #[test]
    fn edge_clips_do_not_hide_a_blank_drive_end() {
        let store = sentryusb_drives::DriveStore::open_memory().unwrap();
        // Four drives. Each has a parked one-point clip on an edge, which the
        // drives list leaves out. start_ts stays empty.
        let drives = [
            ("08-00-00", "08-01-00", "08-02-00", true, false),
            ("09-00-00", "09-01-00", "09-02-00", true, false),
            ("10-00-00", "10-01-00", "10-02-00", false, true),
            ("11-00-00", "11-01-00", "11-02-00", true, false),
        ];
        for (edge_or_start, mid, end, lead, trail) in drives {
            if lead {
                add_drive_clip(&store, &format!("2026-12-19_{edge_or_start}"), true);
                add_drive_clip(&store, &format!("2026-12-19_{mid}"), false);
                add_drive_clip(&store, &format!("2026-12-19_{end}"), false);
            } else {
                add_drive_clip(&store, &format!("2026-12-19_{edge_or_start}"), false);
                add_drive_clip(&store, &format!("2026-12-19_{mid}"), false);
                add_drive_clip(&store, &format!("2026-12-19_{end}"), trail);
            }
        }
        // Names left on the excluded edge clips must not count as done.
        store.with_locked_conn(|conn| {
            conn.execute(
                "UPDATE routes SET location_name_start = 'Edge' WHERE file LIKE '%08-00-00%' OR file LIKE '%09-00-00%' OR file LIKE '%11-00-00%'",
                [],
            ).unwrap();
            conn.execute(
                "UPDATE routes SET location_name_end = 'Edge' WHERE file LIKE '%10-02-00%'",
                [],
            ).unwrap();
        });

        let needed = missing(&store).unwrap();
        assert_eq!(needed.len(), 4);
        assert!(shown(&store).iter().any(|(start, end)| start.is_none() || end.is_none()));

        for drive in &needed {
            for end in drive {
                store.with_locked_conn(|conn| {
                    assert_eq!(write_name(conn, &end.file, end.start, "Place").unwrap(), 1);
                });
            }
        }
        store.with_locked_conn(|conn| {
            conn.execute("DELETE FROM meta WHERE key LIKE 'drive_list_cache%'", []).unwrap();
        });
        let after = shown(&store);
        assert_eq!(after.len(), 4);
        assert!(after.iter().all(|(start, end)| start.as_deref() == Some("Place") && end.as_deref() == Some("Place")));
        assert!(missing(&store).unwrap().is_empty());
        store.with_locked_conn(|conn| {
            let file = needed[0][0].file.clone();
            assert_eq!(write_name(conn, &file, needed[0][0].start, "Other").unwrap(), 0);
        });
    }
}
