//! Optional Bluetooth automations. Every switch defaults off, and a missing
//! key changes nothing. Lock and unlock are never sent.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use tracing::{info, warn};

use crate::sample::ClosuresResult;

const CONTEXT_PATH: &str = "/mutable/sentryusb-sentry-context.jsonl";
const LAST_COMMAND: &str = "/mutable/sentryusb-last-command.txt";
const MANUAL_HOLD_SECS: i64 = 30 * 60;

fn flag_on(key: &str) -> bool {
    let path = sentryusb_config::find_config_path();
    let Ok((active, commented)) = sentryusb_config::parse_file(path) else { return false };
    sentryusb_config::get_config_value(&active, &commented, key)
        .is_some_and(|value| matches!(value.trim(), "yes" | "true" | "1"))
}

fn config_value(key: &str) -> Option<String> {
    let path = sentryusb_config::find_config_path();
    let Ok((active, commented)) = sentryusb_config::parse_file(path) else { return None };
    sentryusb_config::get_config_value(&active, &commented, key)
}

pub fn geofence_enabled() -> bool {
    flag_on("AUTO_SENTRY_GEOFENCE")
}

pub fn smart_keep_awake() -> bool {
    flag_on("BLE_KEEP_AWAKE_SMART")
}

pub fn trip_gap_fill() -> bool {
    flag_on("BLE_TRIP_LOG_GAP_FILL")
}

const WARM_STATE: &str = "/mutable/sentryusb-cabin-warm.txt";

fn warm_minutes() -> i64 {
    config_value("CABIN_WARM_MINUTES")
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(20)
        .clamp(5, 45)
}

/// Climate on at the scheduled time while parked at home, then climate off.
/// Never remote start, lock, or unlock.
pub async fn apply_cabin_warm(
    session: &sentryusb_tesla_ble::manager::PersistentSession,
    parked: bool,
    lat: Option<f64>,
    lon: Option<f64>,
) {
    let now = unix_now();
    if let Ok(text) = fs::read_to_string(WARM_STATE) {
        if let Ok(started) = text.trim().parse::<i64>() {
            if now < started + warm_minutes() * 60 {
                return;
            }
            let action = sentryusb_tesla_ble::actions::set_climate(false);
            match session.send_action(action).await {
                Ok(_) => info!("scheduled cabin warm turned climate off"),
                Err(error) => warn!("scheduled cabin warm could not turn climate off: {error:#}"),
            }
            let _ = fs::remove_file(WARM_STATE);
            return;
        }
    }
    if !flag_on("SCHEDULED_CABIN_WARM") || !parked {
        return;
    }
    if at_home(lat, lon) != Some(true) {
        return;
    }
    let Some(start_at) = config_value("CABIN_WARM_AT").as_deref().and_then(parse_hhmm) else { return };
    let Some(now_min) = minutes_now() else { return };
    let end_at = start_at + warm_minutes() as u32;
    let in_window = if end_at <= 24 * 60 {
        now_min >= start_at && now_min < end_at
    } else {
        now_min >= start_at || now_min < end_at - 24 * 60
    };
    if !in_window {
        return;
    }
    let action = sentryusb_tesla_ble::actions::set_climate(true);
    match session.send_action(action).await {
        Ok(_) => {
            let _ = fs::write(WARM_STATE, now.to_string());
            info!("scheduled cabin warm turned climate on");
        }
        Err(error) => warn!("scheduled cabin warm could not turn climate on: {error:#}"),
    }
}

/// Record lock and door state beside later Sentry clips. No coordinates.
pub fn note_event_context(read: &ClosuresResult) {
    if !flag_on("SENTRY_EVENT_CONTEXT") {
        return;
    }
    let now = unix_now();
    let locked = read.detail.locked;
    let door = crate::vehicle_body::any_open(&[
        read.detail.door_driver_front_open,
        read.detail.door_driver_rear_open,
        read.detail.door_passenger_front_open,
        read.detail.door_passenger_rear_open,
    ]);
    let line = format!(
        "{{\"ts\":{now},\"locked\":{},\"door_open\":{}}}\n",
        json_flag(locked),
        json_flag(door),
    );
    let _ = fs::OpenOptions::new().create(true).append(true).open(CONTEXT_PATH).and_then(|mut file| {
        use std::io::Write;
        file.write_all(line.as_bytes())
    });
}

fn json_flag(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "true",
        Some(false) => "false",
        None => "null",
    }
}

fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn manual_sentry_recent(now: i64) -> bool {
    let Ok(text) = fs::read_to_string(LAST_COMMAND) else { return false };
    let mut ts = None;
    let mut command = None;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("ts=") { ts = value.trim().parse::<i64>().ok(); }
        if let Some(value) = line.strip_prefix("command=") { command = Some(value.trim().to_string()); }
    }
    matches!(command.as_deref(), Some("sentry_on" | "sentry_off"))
        && ts.is_some_and(|at| now.saturating_sub(at) < MANUAL_HOLD_SECS)
}

fn minutes_now() -> Option<u32> {
    let text = std::process::Command::new("date").arg("+%H:%M").output().ok()?;
    parse_hhmm(std::str::from_utf8(&text.stdout).ok()?.trim())
}

fn parse_hhmm(text: &str) -> Option<u32> {
    let (hour, minute) = text.split_once(':')?;
    let hour: u32 = hour.parse().ok()?;
    let minute: u32 = minute.parse().ok()?;
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

/// True when the local clock is inside the overnight window that starts at
/// `off_at` and ends at `on_at`. Outside that window the schedule wants Sentry on.
pub fn schedule_wants_on(now_min: u32, on_at: u32, off_at: u32) -> bool {
    if on_at == off_at { return true }
    if off_at < on_at {
        !(now_min >= off_at && now_min < on_at)
    } else {
        now_min >= on_at && now_min < off_at
    }
}

fn travel_mode() -> bool {
    flag_on("TRAVEL_MODE_ENABLED")
}

fn at_home(lat: Option<f64>, lon: Option<f64>) -> Option<bool> {
    let home_lat = config_value("KEEP_ACCESSORY_HOME_LAT")?.parse::<f64>().ok()?;
    let home_lon = config_value("KEEP_ACCESSORY_HOME_LON")?.parse::<f64>().ok()?;
    let radius = config_value("KEEP_ACCESSORY_HOME_RADIUS_M").and_then(|v| v.parse::<f64>().ok()).unwrap_or(120.0);
    let (lat, lon) = (lat?, lon?);
    let dlat = (lat - home_lat).to_radians();
    let dlon = (lon - home_lon).to_radians();
    let a = (dlat / 2.0).sin().powi(2) + lat.to_radians().cos() * home_lat.to_radians().cos() * (dlon / 2.0).sin().powi(2);
    let meters = 2.0 * 6_371_000.0 * a.sqrt().asin();
    Some(meters <= radius)
}

/// Decide the Sentry change, if any. None means leave the car alone.
pub fn desired_sentry(parked: bool, sentry_on: Option<bool>, lat: Option<f64>, lon: Option<f64>) -> Option<bool> {
    if !parked { return None }
    if manual_sentry_recent(unix_now()) { return None }
    let mut want = None;
    if flag_on("AUTO_SENTRY_SCHEDULE") {
        let on_at = config_value("AUTO_SENTRY_ON_AT").as_deref().and_then(parse_hhmm);
        let off_at = config_value("AUTO_SENTRY_OFF_AT").as_deref().and_then(parse_hhmm);
        if let (Some(on_at), Some(off_at), Some(now)) = (on_at, off_at, minutes_now()) {
            want = Some(schedule_wants_on(now, on_at, off_at));
        }
    }
    if geofence_enabled() {
        if let Some(home) = at_home(lat, lon) {
            let away = !home;
            want = Some(want.unwrap_or(false) || away);
            if home && !travel_mode() && want == Some(true) && !flag_on("AUTO_SENTRY_SCHEDULE") {
                want = Some(false);
            }
            if home && travel_mode() {
                want = Some(true);
            }
        }
    }
    let want = want?;
    if sentry_on == Some(want) { None } else { Some(want) }
}

pub async fn apply_sentry(
    session: &sentryusb_tesla_ble::manager::PersistentSession,
    parked: bool,
    sentry_on: Option<bool>,
    lat: Option<f64>,
    lon: Option<f64>,
) {
    let Some(want) = desired_sentry(parked, sentry_on, lat, lon) else { return };
    let action = sentryusb_tesla_ble::actions::set_sentry_mode(want);
    match session.send_action(action).await {
        Ok(_) => info!("auto sentry set to {}", if want { "on" } else { "off" }),
        Err(error) => warn!("auto sentry did not change: {error:#}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_overnight_window_turns_sentry_off_at_home_hours() {
        assert!(schedule_wants_on(12 * 60, 7 * 60, 22 * 60));
        assert!(!schedule_wants_on(23 * 60, 7 * 60, 22 * 60));
        assert!(!schedule_wants_on(6 * 60, 7 * 60, 22 * 60));
        assert_eq!(parse_hhmm("07:30"), Some(7 * 60 + 30));
        assert_eq!(parse_hhmm("25:00"), None);
    }
}
