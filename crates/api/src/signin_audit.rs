//! Sign-in audit log. Passwords, hashes, and full session tokens are never stored.

use std::fs;
use std::io::Write;
use std::path::PathBuf;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};

use crate::router::AppState;

const CAP: usize = 500;
const MAX_AGE_SECS: i64 = 90 * 24 * 3600;

#[derive(Clone, Serialize, Deserialize)]
pub struct Event {
    pub ts: i64,
    pub kind: String,
    pub ip: String,
    pub device: String,
    pub agent: String,
    pub session: String,
    pub remembered: bool,
    pub new_device: bool,
}

fn path() -> PathBuf {
    PathBuf::from(sentryusb_config::mutable_dir()).join("sentryusb-signin-audit.jsonl")
}

pub fn device_label(agent: &str) -> String {
    let agent_l = agent.to_ascii_lowercase();
    let device = if agent_l.contains("iphone") {
        "iPhone"
    } else if agent_l.contains("ipad") {
        "iPad"
    } else if agent_l.contains("android") {
        "Android"
    } else if agent_l.contains("windows") {
        "Windows"
    } else if agent_l.contains("mac os") || agent_l.contains("macintosh") {
        "Mac"
    } else if agent_l.contains("linux") {
        "Linux"
    } else {
        "Unknown device"
    };
    let browser = if agent_l.contains("edg/") {
        "Edge"
    } else if agent_l.contains("chrome/") && !agent_l.contains("edg/") {
        "Chrome"
    } else if agent_l.contains("firefox/") {
        "Firefox"
    } else if agent_l.contains("safari/") && !agent_l.contains("chrome/") {
        "Safari"
    } else {
        "browser"
    };
    format!("{device} {browser}")
}

/// Fill a session's device and times from the sign-in log when the session
/// file was saved before those fields existed.
pub fn session_details(prefix: &str, device: &str, created: i64, last_seen: i64) -> (String, i64, i64) {
    let events = load();
    let hit = events.iter().rev().find(|event| event.session == prefix && event.kind == "login_ok");
    let device = if device.is_empty() || device == "Unknown device" {
        hit.map(|event| event.device.clone()).filter(|label| !label.is_empty()).unwrap_or_else(|| "Unknown device".into())
    } else {
        device.to_string()
    };
    let created = if created > 0 { created } else { hit.map(|event| event.ts).unwrap_or(0) };
    let last_seen = if last_seen > 0 { last_seen } else { created };
    (device, created, last_seen)
}

pub fn prefix(token: &str) -> String {
    token.chars().take(8).collect()
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn record(kind: &str, ip: &str, agent: &str, session: &str, remembered: bool) {
    let device = device_label(agent);
    let mut events = load();
    let new_device = kind == "login_ok"
        && !events
            .iter()
            .any(|event| event.kind == "login_ok" && event.device == device);
    let event = Event {
        ts: now(),
        kind: kind.to_string(),
        ip: ip.to_string(),
        device: device.clone(),
        agent: agent.chars().take(180).collect(),
        session: prefix(session),
        remembered,
        new_device,
    };
    tracing::info!("sign-in {kind} device={device} session={}", event.session);
    events.push(event);
    let cutoff = now() - MAX_AGE_SECS;
    events.retain(|event| event.ts >= cutoff);
    if events.len() > CAP {
        events.drain(0..events.len() - CAP);
    }
    save(&events);
    if new_device && alert_enabled() {
        tracing::info!("sign-in alert: a new device signed in");
    }
}

fn alert_enabled() -> bool {
    let path = sentryusb_config::find_config_path();
    let Ok((active, commented)) = sentryusb_config::parse_file(path) else {
        return false;
    };
    sentryusb_config::get_config_value(&active, &commented, "SIGNIN_ALERTS")
        .is_some_and(|value| matches!(value.trim(), "true" | "yes" | "1"))
}

fn load() -> Vec<Event> {
    let Ok(text) = fs::read_to_string(path()) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

fn save(events: &[Event]) {
    let path = path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let mut body = String::new();
    for event in events {
        if let Ok(line) = serde_json::to_string(event) {
            body.push_str(&line);
            body.push('\n');
        }
    }
    let _ = fs::File::create(&path).and_then(|mut file| file.write_all(body.as_bytes()));
}

pub async fn list() -> Json<serde_json::Value> {
    let events = load();
    let alert = events
        .iter()
        .rev()
        .find(|event| event.new_device && alert_enabled())
        .map(|event| event.device.clone());
    Json(serde_json::json!({ "events": events, "alert": alert, "alerts_enabled": alert_enabled() }))
}

pub async fn sessions(
    State(state): State<AppState>,
    req: axum::extract::Request,
) -> Json<serde_json::Value> {
    let cookie = req
        .headers()
        .get("cookie")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let current = cookie
        .split(';')
        .find_map(|part| part.trim().strip_prefix("sentryusb_session="))
        .unwrap_or("");
    Json(state.auth.session_list(current))
}

#[derive(Deserialize)]
pub struct RevokeBody {
    session: String,
}

pub async fn revoke(
    State(state): State<AppState>,
    Json(body): Json<RevokeBody>,
) -> (StatusCode, Json<serde_json::Value>) {
    if body.session.len() < 8 || body.session.len() > 16 {
        return crate::json_error(
            StatusCode::BAD_REQUEST,
            "That session cannot be signed out.",
        );
    }
    if state.auth.revoke_prefix(&body.session) {
        record("session_revoked", "", "", &body.session, false);
        (StatusCode::OK, Json(serde_json::json!({ "ok": true })))
    } else {
        crate::json_error(StatusCode::NOT_FOUND, "That session is already signed out.")
    }
}

pub async fn revoke_others(
    State(state): State<AppState>,
    req: axum::extract::Request,
) -> Json<serde_json::Value> {
    let cookie = req
        .headers()
        .get("cookie")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let current = cookie
        .split(';')
        .find_map(|part| part.trim().strip_prefix("sentryusb_session="))
        .unwrap_or("");
    let count = state.auth.revoke_others(current);
    record("session_revoked", "", "", current, false);
    Json(serde_json::json!({ "ok": true, "signed_out": count }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_user_agent_becomes_a_short_device_label() {
        assert_eq!(
            device_label(
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1"
            ),
            "iPhone Safari"
        );
        assert_eq!(
            device_label(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36 Edg/120.0.0.0"
            ),
            "Windows Edge"
        );
        assert_eq!(prefix("abcdefghijklmnop"), "abcdefgh");
    }
}
