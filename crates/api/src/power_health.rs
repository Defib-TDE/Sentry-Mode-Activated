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
    let ext5v = command_out("vcgencmd", &["pmic_read_adc", "EXT5V_V"])
        .as_deref()
        .and_then(parse_adc_volts);
    let usb_max = command_out("vcgencmd", &["get_config", "usb_max_current_enable"])
        .as_deref()
        .and_then(parse_config_int);
    json!({
        "ok": true,
        "throttled": throttled_text.as_deref().map(throttled_report),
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
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir("/sys/bus/usb/devices") else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let vendor = read_text_path(&path.join("idVendor"));
        let product = read_text_path(&path.join("idProduct"));
        let speed = read_text_path(&path.join("speed")).and_then(|s| s.parse::<u32>().ok());
        let (Some(vendor), Some(product), Some(speed)) = (vendor, product, speed) else {
            continue;
        };
        let driver = interface_driver(&path);
        let storage = driver
            .as_deref()
            .is_some_and(|d| d == "usb-storage" || d == "uas");
        if !storage && speed < 480 {
            continue;
        }
        if !storage {
            continue;
        }
        out.push(json!({
            "vendor": vendor,
            "product": product,
            "speed_mbps": speed,
            "driver": driver,
            "usb2": speed > 0 && speed <= 480,
        }));
    }
    out.sort_by(|a, b| a["speed_mbps"].as_u64().cmp(&b["speed_mbps"].as_u64()));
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
}
