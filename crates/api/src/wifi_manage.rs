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
    let link = current_link().await;
    Json(serde_json::json!({
        "confirm_required": true,
        "rollback_seconds": 45,
        "current": link.ssid,
        "signal": link.signal,
        "band": link.band,
        "state": link.state,
        "networks": [],
        "scan": "pending",
        "saved": saved_networks().await,
    }))
}

#[derive(Deserialize)]
pub struct ForgetBody {
    ssid: String,
    #[serde(default)]
    confirm: bool,
    /// Required when the network is the one in use. A plain confirm is not enough.
    #[serde(default)]
    confirm_current: bool,
}

#[derive(Deserialize)]
pub struct EditBody {
    ssid: String,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    priority: Option<i32>,
    #[serde(default)]
    confirm: bool,
}

pub async fn forget(Json(body): Json<ForgetBody>) -> (StatusCode, Json<serde_json::Value>) {
    if !body.confirm {
        return crate::json_error(StatusCode::BAD_REQUEST, "Confirm before forgetting a saved network.");
    }
    let saved = saved_wifi().await;
    let ssid = body.ssid.trim();
    match plan_forget(&saved, ssid) {
        ForgetPlan::Unknown => crate::json_error(StatusCode::NOT_FOUND, "That network is not saved."),
        ForgetPlan::RefuseLastWorking => crate::json_error(StatusCode::CONFLICT, "The last working network cannot be forgotten."),
        ForgetPlan::Ok => {
            let current = saved.iter().any(|n| n.ssid == ssid && n.current);
            if current && !body.confirm_current {
                return crate::json_error(StatusCode::CONFLICT, "This is the network in use. Confirm again that you want to forget it.");
            }
            match delete_saved(ssid).await {
                Ok(()) => (StatusCode::OK, Json(serde_json::json!({ "ok": true }))),
                Err(message) => crate::json_error(StatusCode::BAD_GATEWAY, &message),
            }
        }
    }
}

pub async fn edit(Json(body): Json<EditBody>) -> (StatusCode, Json<serde_json::Value>) {
    if !body.confirm {
        return crate::json_error(StatusCode::BAD_REQUEST, "Confirm the change. The active network is not switched.");
    }
    let ssid = body.ssid.trim();
    if ssid.is_empty() {
        return crate::json_error(StatusCode::BAD_REQUEST, "That network name is not usable.");
    }
    let _password = body.password;
    match modify_saved(ssid, _password.as_deref(), body.priority).await {
        Ok(()) => (StatusCode::OK, Json(serde_json::json!({ "ok": true, "reconnected": false }))),
        Err(message) => crate::json_error(StatusCode::BAD_GATEWAY, &message),
    }
}

struct Link {
    ssid: Option<String>,
    signal: Option<i64>,
    band: Option<String>,
    state: &'static str,
}

async fn current_link() -> Link {
    let Ok(out) = sentryusb_shell::run("nmcli", &["-t", "-f", "ACTIVE,SSID,SIGNAL,FREQ", "dev", "wifi"]).await else {
        return Link { ssid: None, signal: None, band: None, state: "unknown" };
    };
    for line in out.lines() {
        let mut parts = line.split(':');
        let active = parts.next().unwrap_or("");
        let ssid = parts.next().unwrap_or("").trim();
        if active != "yes" || ssid.is_empty() { continue }
        let signal = parts.next().and_then(|s| s.parse::<i64>().ok());
        let freq = parts.next().and_then(|s| s.trim_end_matches(" MHz").parse::<i64>().ok());
        return Link {
            ssid: Some(ssid.to_string()),
            signal,
            band: freq.map(band_of),
            state: "connected",
        };
    }
    Link { ssid: None, signal: None, band: None, state: "disconnected" }
}

fn band_of(mhz: i64) -> String {
    if mhz >= 5925 { "6 GHz".into() }
    else if mhz >= 4900 { "5 GHz".into() }
    else { "2.4 GHz".into() }
}

async fn saved_wifi() -> Vec<SavedWifi> {
    let current = current_ssid().await;
    let rows = saved_rows().await;
    let last = rows.iter().find(|row| Some(&row.ssid) == current.as_ref()).map(|row| row.ssid.clone())
        .or_else(|| rows.first().map(|row| row.ssid.clone()));
    rows.into_iter().map(|row| SavedWifi {
        current: current.as_deref() == Some(row.ssid.as_str()),
        last_working: last.as_deref() == Some(row.ssid.as_str()),
        ssid: row.ssid,
    }).collect()
}

struct SavedRow {
    ssid: String,
    uuid: String,
    priority: i32,
}

async fn saved_rows() -> Vec<SavedRow> {
    let Ok(out) = sentryusb_shell::run("nmcli", &["-t", "-f", "UUID,TYPE,NAME", "connection", "show"]).await else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for line in out.lines() {
        let mut parts = line.split(':');
        let uuid = parts.next().unwrap_or("").to_string();
        let kind = parts.next().unwrap_or("");
        let name = parts.next().unwrap_or("").to_string();
        if kind != "802-11-wireless" || uuid.is_empty() { continue }
        let priority = connection_priority(&uuid).await.unwrap_or(0);
        let ssid = connection_ssid(&uuid).await.unwrap_or(name);
        rows.push(SavedRow { ssid, uuid, priority });
    }
    rows.sort_by(|a, b| b.priority.cmp(&a.priority).then(a.ssid.cmp(&b.ssid)));
    rows
}

async fn saved_networks() -> Vec<serde_json::Value> {
    let current = current_ssid().await;
    saved_rows().await.into_iter().map(|row| serde_json::json!({
        "ssid": row.ssid,
        "priority": row.priority,
        "current": current.as_deref() == Some(row.ssid.as_str()),
    })).collect()
}

async fn connection_priority(uuid: &str) -> Option<i32> {
    let out = sentryusb_shell::run("nmcli", &["-g", "connection.autoconnect-priority", "connection", "show", uuid]).await.ok()?;
    out.trim().parse().ok()
}

async fn connection_ssid(uuid: &str) -> Option<String> {
    let out = sentryusb_shell::run("nmcli", &["-g", "802-11-wireless.ssid", "connection", "show", uuid]).await.ok()?;
    let ssid = out.trim();
    (!ssid.is_empty()).then(|| ssid.to_string())
}

async fn uuid_for(ssid: &str) -> Option<String> {
    saved_rows().await.into_iter().find(|row| row.ssid == ssid).map(|row| row.uuid)
}

async fn delete_saved(ssid: &str) -> Result<(), String> {
    let uuid = uuid_for(ssid).await.ok_or_else(|| "That network is not saved.".to_string())?;
    sentryusb_shell::run("nmcli", &["connection", "delete", &uuid]).await
        .map(|_| ())
        .map_err(|_| "Could not forget that network.".into())
}

async fn modify_saved(ssid: &str, password: Option<&str>, priority: Option<i32>) -> Result<(), String> {
    let uuid = uuid_for(ssid).await.ok_or_else(|| "That network is not saved.".to_string())?;
    if let Some(priority) = priority {
        if !(-999..=999).contains(&priority) {
            return Err("Priority must be between -999 and 999.".into());
        }
        let value = priority.to_string();
        sentryusb_shell::run("nmcli", &["connection", "modify", &uuid, "connection.autoconnect-priority", &value]).await
            .map_err(|_| "Could not change the priority.".to_string())?;
    }
    if let Some(password) = password.filter(|p| !p.is_empty()) {
        sentryusb_shell::run("nmcli", &["connection", "modify", &uuid, "wifi-sec.psk", password]).await
            .map_err(|_| "Could not save the new password.".to_string())?;
    }
    Ok(())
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

pub async fn scan() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "networks": nearby().await, "scan": "done" }))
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
    fn the_band_comes_from_the_frequency() {
        assert_eq!(band_of(2412), "2.4 GHz");
        assert_eq!(band_of(5180), "5 GHz");
        assert_eq!(band_of(6135), "6 GHz");
    }

    #[test]
    fn a_join_log_does_not_include_a_password() {
        let line = redacted_join_log("home");
        assert!(!line.contains("hunter2"));
        assert!(line.contains("home"));
    }
}
