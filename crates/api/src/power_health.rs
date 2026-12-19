//! GET /api/system/power-health — Pi power, USB link, and shutdown signals
//! the existing status routes do not spell out.
//!
//! The Health page also reads /api/status, /api/drives/status, and
//! /api/storage/health. This route adds the signals behind the two failures
//! that motivated it: a USB hub pulling the 5V rail down (undervoltage and
//! gadget drops) and a bad cable training the SSD at USB 2 (480 Mbps).

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::Json;
use axum::http::StatusCode;
use serde_json::{Value, json};

const THROTTLE_HISTORY: &str = "/mutable/sentryusb-throttle-history.json";
const SHUTDOWN_LOG: &str = "/mutable/shutdown-trace.log";
const WATCHDOG_LOG: &str = "/mutable/usb-watchdog.log";
const WATCHDOG_HISTORY: &str = "/mutable/usb-watchdog.history";

pub async fn power_health() -> (StatusCode, Json<Value>) {
    let body = match tokio::task::spawn_blocking(collect).await {
        Ok(body) => body,
        Err(e) => json!({"ok": false, "error": format!("power health task failed: {e}")}),
    };
    (StatusCode::OK, Json(body))
}

fn collect() -> Value {
    let throttled_text = command_out("vcgencmd", &["get_throttled"]);
    let throttled = throttled_text.as_deref().map(throttled_report);
    let history = record_throttle_history(Path::new(THROTTLE_HISTORY), throttled.as_ref(), unix_now());
    let fsck = root_fsck_advice();
    let ext5v = command_out("vcgencmd", &["pmic_read_adc", "EXT5V_V"])
        .as_deref()
        .and_then(parse_adc_volts);
    let usb_max = command_out("vcgencmd", &["get_config", "usb_max_current_enable"])
        .as_deref()
        .and_then(parse_config_int);
    json!({
        "ok": true,
        "throttled": throttled,
        "throttle_history": history,
        "undervoltage_repeat": undervoltage_repeat(&history, unix_now()),
        "root_fsck": fsck,
        "ext5v_v": ext5v,
        "undervoltage_alarm": undervoltage_alarm(),
        "usb_max_current_enable": usb_max,
        "ssd": usb_storage_links(),
        "shutdown": shutdown_report(&read_text(SHUTDOWN_LOG)),
        "watchdog": watchdog_report(),
        "stalls": gadget_stalls(),
        "udc": udc_report(),
    })
}

fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct ThrottleEvent {
    ts: i64,
    raw: String,
    under_now: bool,
    under_past: bool,
}

fn noteworthy(report: &Value) -> bool {
    report["under_voltage_now"].as_bool() == Some(true)
        || report["under_voltage_occurred"].as_bool() == Some(true)
        || report["throttled_now"].as_bool() == Some(true)
        || report["throttled_occurred"].as_bool() == Some(true)
}

/// Keep a short history across boots. The same flag is not written again
/// within an hour.
pub(crate) fn record_throttle_history(path: &Path, report: Option<&Value>, now: i64) -> Vec<ThrottleEvent> {
    let mut events: Vec<ThrottleEvent> = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    if let Some(report) = report.filter(|report| noteworthy(report)) {
        let raw = report["raw"].as_str().unwrap_or("").to_string();
        let recent = events.last().is_some_and(|event| event.raw == raw && now.saturating_sub(event.ts) < 3600);
        if !recent {
            events.push(ThrottleEvent {
                ts: now,
                raw,
                under_now: report["under_voltage_now"].as_bool() == Some(true),
                under_past: report["under_voltage_occurred"].as_bool() == Some(true),
            });
        }
    }
    if events.len() > 40 {
        events.drain(0..events.len() - 40);
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(bytes) = serde_json::to_vec(&events) {
        let _ = std::fs::write(path, bytes);
    }
    events
}

pub(crate) fn undervoltage_repeat(events: &[ThrottleEvent], now: i64) -> bool {
    events.iter().filter(|event| (event.under_now || event.under_past) && now.saturating_sub(event.ts) <= 7 * 24 * 3600).count() >= 2
}

pub(crate) fn parse_tune2fs(text: &str) -> (Option<i64>, Option<i64>) {
    let mut count = None;
    let mut max = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else { continue };
        let value = value.trim();
        if key.trim() == "Mount count" {
            count = value.parse().ok();
        } else if key.trim() == "Maximum mount count" {
            max = value.parse().ok();
        }
    }
    (count, max)
}

pub(crate) fn fsck_recommended(count: Option<i64>, max: Option<i64>) -> bool {
    match (count, max) {
        (Some(count), Some(max)) if max > 0 => count >= max,
        _ => false,
    }
}

fn root_fsck_advice() -> Value {
    let source = command_out("findmnt", &["-n", "-o", "SOURCE", "/"]);
    let details = source.as_deref().and_then(|dev| command_out("tune2fs", &["-l", dev.trim()]));
    let (count, max) = details.as_deref().map(parse_tune2fs).unwrap_or((None, None));
    json!({
        "device": source.as_deref().map(str::trim),
        "mount_count": count,
        "max_mount_count": max,
        "recommended": fsck_recommended(count, max),
        "scheduled": Path::new("/forcefsck").is_file(),
    })
}

/// Schedule a root check on the next boot. Does not run fsck now and does
/// not touch footage images.
pub async fn schedule_fsck(Json(body): Json<Value>) -> (StatusCode, Json<Value>) {
    if body.get("confirm").and_then(|v| v.as_bool()) != Some(true) {
        return (StatusCode::BAD_REQUEST, Json(json!({"ok": false, "error": "Confirm the check first."})));
    }
    if crate::drives_handler::is_archiving() {
        return (StatusCode::CONFLICT, Json(json!({"ok": false, "error": "Wait until archiving has finished."})));
    }
    let shift = std::fs::read_to_string("/mutable/sentryusb-ble-gate.txt").unwrap_or_default();
    let moving = shift.lines().any(|line| {
        let value = line.strip_prefix("shift_state=").unwrap_or("").trim();
        matches!(value, "Drive" | "Reverse" | "Neutral" | "D" | "R" | "N")
    });
    if moving {
        return (StatusCode::CONFLICT, Json(json!({"ok": false, "error": "The car needs to be parked."})));
    }
    if let Err(e) = std::fs::write("/forcefsck", b"") {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"ok": false, "error": format!("Couldn't schedule the check: {e}")})));
    }
    (StatusCode::OK, Json(json!({"ok": true, "scheduled": true})))
}

fn command_out(bin: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(bin).args(args).output().ok()?;
    if !out.status.success() && out.stdout.is_empty() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// `vcgencmd get_throttled` → `throttled=0x50000`.
pub(crate) fn throttled_report(text: &str) -> Value {
    let raw = text.trim().trim_start_matches("throttled=").trim();
    let bits = u64::from_str_radix(raw.trim_start_matches("0x"), 16).unwrap_or(0);
    let bit = |n: u32| bits & (1 << n) != 0;
    json!({
        "raw": raw,
        "under_voltage_now": bit(0),
        "freq_capped_now": bit(1),
        "throttled_now": bit(2),
        "soft_temp_now": bit(3),
        "under_voltage_occurred": bit(16),
        "freq_capped_occurred": bit(17),
        "throttled_occurred": bit(18),
        "soft_temp_occurred": bit(19),
    })
}

/// `EXT5V_V volt(24)=4.9500V`
pub(crate) fn parse_adc_volts(text: &str) -> Option<f64> {
    let v = text.rsplit('=').next()?.trim().trim_end_matches('V').trim();
    let n: f64 = v.parse().ok()?;
    n.is_finite().then_some((n * 1000.0).round() / 1000.0)
}

fn parse_config_int(text: &str) -> Option<i64> {
    text.split('=').next_back()?.trim().parse().ok()
}

fn undervoltage_alarm() -> Option<bool> {
    let root = Path::new("/sys/class/hwmon");
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let name = std::fs::read_to_string(entry.path().join("name")).unwrap_or_default();
        if name.trim() != "rpi_volt" {
            continue;
        }
        let alarm = std::fs::read_to_string(entry.path().join("in0_lcrit_alarm")).ok()?;
        return Some(alarm.trim() != "0");
    }
    None
}

fn usb_storage_links() -> Vec<Value> {
    storage_links(Path::new("/sys/bus/usb/devices"), Path::new("/sys/block"))
}

fn is_storage_driver(name: &str) -> bool {
    name == "usb-storage" || name == "uas"
}

/// USB mass-storage devices, including UAS. A missing `speed` file does not
/// hide a drive. If the USB bus listing is empty, block devices are walked
/// up to the USB parent (some bridges only expose the driver there).
fn storage_links(usb_devices: &Path, block: &Path) -> Vec<Value> {
    let mut out = usb_bus_storage(usb_devices);
    if out.is_empty() {
        out = block_usb_storage(block);
    }
    out.sort_by(|a, b| a["speed_mbps"].as_u64().cmp(&b["speed_mbps"].as_u64()));
    out
}

fn usb_bus_storage(usb_devices: &Path) -> Vec<Value> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(usb_devices) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let vendor = read_text_path(&path.join("idVendor"));
        let product = read_text_path(&path.join("idProduct"));
        let (Some(vendor), Some(product)) = (vendor, product) else {
            continue;
        };
        let driver = interface_driver(&path);
        if !driver.as_deref().is_some_and(is_storage_driver) {
            continue;
        }
        out.push(link_json(&path, &vendor, &product, driver));
    }
    out
}

fn link_json(dev: &Path, vendor: &str, product: &str, driver: Option<String>) -> Value {
    let speed = read_text_path(&dev.join("speed")).and_then(|s| s.parse::<u32>().ok());
    json!({
        "vendor": vendor,
        "product": product,
        "speed_mbps": speed,
        "driver": driver,
        "usb2": speed.is_some_and(|speed| speed > 0 && speed <= 480),
    })
}

/// `/sys/block/sdX/device` points into a SCSI host under a USB interface.
/// Walk parents until `idVendor` appears.
fn block_usb_storage(block: &Path) -> Vec<Value> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(block) else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("sd") {
            continue;
        }
        let device = entry.path().join("device");
        let mut cursor = std::fs::canonicalize(&device).unwrap_or(device);
        for _ in 0..12 {
            let driver = interface_driver(&cursor).or_else(|| driver_name(&cursor.join("driver")));
            if driver.as_deref().is_some_and(is_storage_driver) {
                if let (Some(vendor), Some(product)) = (
                    read_text_path(&cursor.join("idVendor")),
                    read_text_path(&cursor.join("idProduct")),
                ) {
                    out.push(link_json(&cursor, &vendor, &product, driver));
                    break;
                }
            }
            let Some(parent) = cursor.parent() else { break };
            if parent == cursor {
                break;
            }
            cursor = parent.to_path_buf();
        }
    }
    out
}

fn interface_driver(dev: &Path) -> Option<String> {
    if let Some(name) = driver_name(&dev.join("driver")) {
        return Some(name);
    }
    let entries = std::fs::read_dir(dev).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.contains(':') {
            if let Some(driver) = driver_name(&entry.path().join("driver")) {
                return Some(driver);
            }
        }
    }
    None
}

fn driver_name(link: &Path) -> Option<String> {
    std::fs::read_link(link)
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
}

/// Record which part of SentryUSB asked for a reboot, before `reboot` runs.
/// The next boot's shutdown trace prints it. The text is a short label, not a path or a secret.
/// The line is synced: the install path reboots as soon as this returns.
pub fn record_reboot_request(initiator: &str) {
    sentryusb_shell::record_power_request("reboot", initiator);
}

pub(crate) fn shutdown_report(log: &str) -> Value {
    let line = log.lines().rev().find(|l| l.contains("previous shutdown:"));
    let summary = line.unwrap_or("").trim();
    if summary.is_empty() {
        return json!({"known": false, "clean": null, "summary": "No shutdown trace yet"});
    }
    let clean = summary.contains("reached late-stage marker");
    let unclean = summary.contains("NO late-stage marker");
    json!({
        "known": true,
        "clean": if clean { Some(true) } else if unclean { Some(false) } else { None },
        "summary": summary,
    })
}

fn watchdog_report() -> Value {
    let tail = tail_lines(&read_text(WATCHDOG_LOG), 12);
    let now = now_secs();
    let reconnects = read_text(WATCHDOG_HISTORY)
        .lines()
        .filter_map(|l| l.trim().parse::<i64>().ok())
        .filter(|ts| now - ts < 86_400 && now >= *ts)
        .count();
    json!({
        "log_tail": tail,
        "reconnects_24h": reconnects,
    })
}

fn gadget_stalls() -> Vec<Value> {
    let mut found: Vec<(i64, Value)> = Vec::new();
    let Ok(entries) = std::fs::read_dir("/mutable") else {
        return Vec::new();
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("gadget_stall_") || !name.ends_with(".log") {
            continue;
        }
        let meta = entry.metadata().ok();
        let age = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map(|d| now_secs().saturating_sub(d.as_secs() as i64));
        let bytes = meta.map(|m| m.len()).unwrap_or(0);
        found.push((
            age.unwrap_or(i64::MAX),
            json!({
                "name": name,
                "age_s": age,
                "bytes": bytes,
            }),
        ));
    }
    found.sort_by_key(|row| row.0);
    found.into_iter().take(8).map(|row| row.1).collect()
}

fn udc_report() -> Value {
    let mut state = None;
    let mut speed = None;
    if let Ok(entries) = std::fs::read_dir("/sys/class/udc") {
        for entry in entries.flatten() {
            state = read_text_path(&entry.path().join("state")).or(state);
            speed = read_text_path(&entry.path().join("current_speed")).or(speed);
            break;
        }
    }
    let bound = read_text_path(Path::new("/sys/kernel/config/usb_gadget/sentryusb/UDC"))
        .is_some_and(|s| !s.is_empty());
    json!({"state": state, "speed": speed, "bound": bound})
}

fn read_text(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn read_text_path(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn tail_lines(text: &str, n: usize) -> Vec<String> {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let start = lines.len().saturating_sub(n);
    lines[start..].iter().map(|l| (*l).to_string()).collect()
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throttled_bits_distinguish_now_from_history() {
        let now = throttled_report("throttled=0x1");
        assert!(now["under_voltage_now"].as_bool().unwrap());
        assert!(!now["under_voltage_occurred"].as_bool().unwrap());
        let past = throttled_report("throttled=0x50000");
        assert!(!past["under_voltage_now"].as_bool().unwrap());
        assert!(past["under_voltage_occurred"].as_bool().unwrap());
        assert!(past["throttled_occurred"].as_bool().unwrap());
        let clear = throttled_report("throttled=0x0");
        assert!(!clear["throttled_now"].as_bool().unwrap());
        assert!(!clear["under_voltage_occurred"].as_bool().unwrap());
    }

    #[test]
    fn ext5v_parses_the_pmic_line() {
        assert_eq!(parse_adc_volts("EXT5V_V volt(24)=4.9500V"), Some(4.95));
        assert_eq!(parse_adc_volts("nope"), None);
    }

    #[test]
    fn shutdown_marker_is_clean_and_a_missing_marker_is_not() {
        let clean = shutdown_report(
            "boot\nprevious shutdown: reached late-stage marker: 2026-12-17T17:11:00-05:00\n",
        );
        assert_eq!(clean["clean"], true);
        let cut = shutdown_report(
            "previous shutdown: NO late-stage marker (power loss, or stall/hard cut before /mutable unmount)\n",
        );
        assert_eq!(cut["clean"], false);
        assert_eq!(shutdown_report("")["known"], false);
    }

    #[test]
    fn uas_storage_is_listed_without_a_speed_file_and_from_a_block_device() {
        let root = std::env::temp_dir().join(format!(
            "sentryusb-usb-links-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let usb = root.join("usb");
        let iface = usb.join("2-1").join("2-1:1.0");
        let driver = root.join("drivers").join("uas");
        std::fs::create_dir_all(&iface).unwrap();
        std::fs::create_dir_all(&driver).unwrap();
        std::fs::write(usb.join("2-1").join("idVendor"), "152d\n").unwrap();
        std::fs::write(usb.join("2-1").join("idProduct"), "0580\n").unwrap();
        std::os::unix::fs::symlink(&driver, iface.join("driver")).unwrap();

        let listed = storage_links(&usb, &root.join("missing-block"));
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0]["driver"], "uas");
        assert_eq!(listed[0]["usb2"], false);
        assert!(listed[0]["speed_mbps"].is_null());

        let scsi = usb.join("2-1").join("2-1:1.0").join("host0");
        std::fs::create_dir_all(&scsi).unwrap();
        let block = root.join("block");
        std::fs::create_dir_all(block.join("sda")).unwrap();
        std::os::unix::fs::symlink(&scsi, block.join("sda").join("device")).unwrap();
        let from_block = storage_links(&root.join("missing-usb"), &block);
        assert_eq!(from_block.len(), 1);
        assert_eq!(from_block[0]["vendor"], "152d");
        assert_eq!(from_block[0]["product"], "0580");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn undervoltage_history_survives_and_a_repeat_is_called_out() {
        let dir = std::env::temp_dir().join(format!("throttle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.json");
        let report = throttled_report("throttled=0x50000");
        let first = record_throttle_history(&path, Some(&report), 1_000);
        assert_eq!(first.len(), 1);
        let again = record_throttle_history(&path, Some(&report), 1_100);
        assert_eq!(again.len(), 1);
        let later = record_throttle_history(&path, Some(&report), 1_000 + 5_000);
        assert_eq!(later.len(), 2);
        assert!(undervoltage_repeat(&later, 1_000 + 5_000));
        let text = "Mount count:              40\nMaximum mount count:      39\n";
        assert_eq!(parse_tune2fs(text), (Some(40), Some(39)));
        assert!(fsck_recommended(Some(40), Some(39)));
        assert!(!fsck_recommended(Some(2), Some(-1)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
