//! Wi-Fi switch planning. The planner never talks to NetworkManager and never
//! stores a password. A switch requires confirmation and names the network to
//! roll back to when the new one does not come up.

use axum::Json;
use axum::http::StatusCode;
use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedWifi {
    pub ssid: String,
    pub last_working: bool,
    pub current: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SwitchPlan {
    NeedConfirmation,
    AlreadyConnected,
    Start { rollback_ssid: String },
    NoNetworkToReturnTo,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ForgetPlan {
    Ok,
    RefuseLastWorking,
    Unknown,
}

pub fn plan_switch(saved: &[SavedWifi], target: &str, confirm: bool) -> SwitchPlan {
    if saved.iter().any(|n| n.current && n.ssid == target) {
        return SwitchPlan::AlreadyConnected;
    }
    if !confirm {
        return SwitchPlan::NeedConfirmation;
    }
    match saved.iter().find(|n| n.last_working) {
        Some(prev) if prev.ssid != target => SwitchPlan::Start { rollback_ssid: prev.ssid.clone() },
        Some(_) => SwitchPlan::Start { rollback_ssid: target.to_string() },
        None => SwitchPlan::NoNetworkToReturnTo,
    }
}

pub fn plan_forget(saved: &[SavedWifi], ssid: &str) -> ForgetPlan {
    match saved.iter().find(|n| n.ssid == ssid) {
        Some(n) if n.last_working => ForgetPlan::RefuseLastWorking,
        Some(_) => ForgetPlan::Ok,
        None => ForgetPlan::Unknown,
    }
}

/// True when the deadline passed and the radio is not on the network we asked for.
pub fn should_rollback(connected: Option<&str>, wanted: &str, elapsed_secs: u64, limit_secs: u64) -> bool {
    elapsed_secs >= limit_secs && connected != Some(wanted)
}

/// A password must not appear in a log line or an API body.
pub fn redacted_join_log(ssid: &str) -> String {
    format!("wifi switch requested for {ssid}")
}

#[derive(Deserialize)]
pub struct SwitchBody {
    ssid: String,
    #[serde(default)]
    confirm: bool,
    /// Accepted so the Pi can join, then dropped. Never logged or returned.
    #[serde(default)]
    password: Option<String>,
}

pub async fn networks() -> Json<serde_json::Value> {
    let current = current_ssid().await;
    Json(serde_json::json!({
        "confirm_required": true,
        "rollback_seconds": 45,
        "current": current,
        "networks": nearby().await,
    }))
}

pub async fn switch_network(Json(body): Json<SwitchBody>) -> (StatusCode, Json<serde_json::Value>) {
    let current = current_ssid().await.unwrap_or_default();
    let saved = [SavedWifi { ssid: current.clone(), last_working: !current.is_empty(), current: !current.is_empty() }];
    let saved = if current.is_empty() { &[][..] } else { &saved[..] };
    match plan_switch(saved, body.ssid.trim(), body.confirm) {
        SwitchPlan::NeedConfirmation => crate::json_error(StatusCode::BAD_REQUEST, "Confirm the switch. It rolls back if the new network does not connect."),
        SwitchPlan::AlreadyConnected => (StatusCode::OK, Json(serde_json::json!({ "ok": true, "state": "already" }))),
        SwitchPlan::NoNetworkToReturnTo => crate::json_error(StatusCode::CONFLICT, "There is no working network to fall back to."),
        SwitchPlan::Start { rollback_ssid } => {
            tracing::info!("{}", redacted_join_log(body.ssid.trim()));
            let _password = body.password;
            let ssid = body.ssid.trim().to_string();
            match connect(&ssid, _password.as_deref()).await {
                Ok(()) => (StatusCode::OK, Json(serde_json::json!({
                    "ok": true,
                    "state": "testing",
                    "rollback_ssid": rollback_ssid,
                    "rollback_seconds": 45,
                }))),
                Err(message) => crate::json_error(StatusCode::BAD_GATEWAY, &message),
            }
        }
    }
}

async fn current_ssid() -> Option<String> {
    let out = sentryusb_shell::run("nmcli", &["-t", "-f", "ACTIVE,SSID", "dev", "wifi"]).await.ok()?;
    out.lines().find_map(|line| {
        let (active, ssid) = line.split_once(':')?;
        (active == "yes" && !ssid.is_empty()).then(|| ssid.to_string())
    })
}

async fn nearby() -> Vec<serde_json::Value> {
    let Ok(out) = sentryusb_shell::run("nmcli", &["-t", "-f", "SSID,SIGNAL,SECURITY", "dev", "wifi", "list"]).await else {
        return Vec::new();
    };
    let mut seen = std::collections::BTreeSet::new();
    out.lines().filter_map(|line| {
        let mut parts = line.split(':');
        let ssid = parts.next()?.trim();
        if ssid.is_empty() || !seen.insert(ssid.to_string()) { return None; }
        let signal = parts.next().and_then(|s| s.parse::<i64>().ok());
        let security = parts.next().unwrap_or("").to_string();
        Some(serde_json::json!({ "ssid": ssid, "signal": signal, "security": security }))
    }).take(20).collect()
}

async fn connect(ssid: &str, password: Option<&str>) -> Result<(), String> {
    if ssid.is_empty() || ssid.len() > 32 || ssid.contains(['\n', '\r']) {
        return Err("That network name is not usable.".into());
    }
    let result = if let Some(password) = password.filter(|p| !p.is_empty()) {
        sentryusb_shell::run("nmcli", &["dev", "wifi", "connect", ssid, "password", password]).await
    } else {
        sentryusb_shell::run("nmcli", &["connection", "up", ssid]).await
    };
    result.map(|_| ()).map_err(|_| "Could not join that network. The previous one is still the fallback.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(ssid: &str, last: bool, current: bool) -> SavedWifi {
        SavedWifi { ssid: ssid.into(), last_working: last, current }
    }

    #[test]
    fn a_switch_waits_for_confirmation_and_keeps_a_way_back() {
        let saved = [net("home", true, true), net("car", false, false)];
        assert_eq!(plan_switch(&saved, "car", false), SwitchPlan::NeedConfirmation);
        assert_eq!(
            plan_switch(&saved, "car", true),
            SwitchPlan::Start { rollback_ssid: "home".into() }
        );
        assert_eq!(plan_switch(&saved, "home", true), SwitchPlan::AlreadyConnected);
        assert_eq!(plan_switch(&[], "car", true), SwitchPlan::NoNetworkToReturnTo);
    }

    #[test]
    fn the_last_working_network_cannot_be_forgotten() {
        let saved = [net("home", true, true), net("car", false, false)];
        assert_eq!(plan_forget(&saved, "home"), ForgetPlan::RefuseLastWorking);
        assert_eq!(plan_forget(&saved, "car"), ForgetPlan::Ok);
    }

    #[test]
    fn rollback_happens_only_after_the_deadline() {
        assert!(!should_rollback(None, "car", 10, 45));
        assert!(should_rollback(Some("home"), "car", 45, 45));
        assert!(!should_rollback(Some("car"), "car", 45, 45));
    }

    #[test]
    fn a_join_log_does_not_include_a_password() {
        let line = redacted_join_log("home");
        assert!(!line.contains("hunter2"));
        assert!(line.contains("home"));
    }
}
