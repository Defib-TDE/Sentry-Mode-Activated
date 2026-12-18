//! Optional hookup to a bridge the owner runs themselves.
//!
//! This module does not speak to Tesla and does not store a Tesla token.
//! The owner turns it on in Settings. Until then [`prepare_call`] is `None`
//! and nothing in this process opens a connection to the bridge.

use std::collections::HashMap;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::router::AppState;

const ENABLED_KEY: &str = "FLEET_BRIDGE_ENABLED";
const URL_KEY: &str = "FLEET_BRIDGE_URL";
const SECRET_KEY: &str = "FLEET_BRIDGE_SECRET";

/// What Settings shows. The shared secret is never included.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicSettings {
    pub enabled: bool,
    pub url: String,
    pub secret_set: bool,
}

/// A call some later caller could make. Constructing it does not use the network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedCall {
    pub url: String,
}

pub fn public_settings(active: &HashMap<String, String>) -> PublicSettings {
    let url = active.get(URL_KEY).map(|s| s.trim().to_string()).unwrap_or_default();
    // A saved address does not turn the hookup on. Only the explicit flag does.
    let enabled = flag_on(active.get(ENABLED_KEY).map(String::as_str)) && !url.is_empty();
    PublicSettings {
        enabled,
        url,
        secret_set: active.get(SECRET_KEY).is_some_and(|s| !s.trim().is_empty()),
    }
}

/// `None` unless the owner turned the hookup on and saved an address.
/// A disabled hookup, including one that already has an address, prepares nothing.
pub fn prepare_call(active: &HashMap<String, String>) -> Option<PreparedCall> {
    let settings = public_settings(active);
    if !settings.enabled {
        return None;
    }
    Some(PreparedCall { url: settings.url })
}

fn flag_on(value: Option<&str>) -> bool {
    matches!(value.map(str::trim), Some("true" | "yes" | "1"))
}

fn view_json(active: &HashMap<String, String>) -> Value {
    let settings = public_settings(active);
    json!({
        "enabled": settings.enabled,
        "url": settings.url,
        "secret_set": settings.secret_set,
        "state": if settings.enabled { "on" } else { "off" },
    })
}

/// GET /api/system/fleet-bridge. The secret is not in the body.
pub async fn get_settings(State(_s): State<AppState>) -> (StatusCode, Json<Value>) {
    let active = read_active();
    (StatusCode::OK, Json(view_json(&active)))
}

#[derive(Deserialize)]
pub struct SaveBody {
    enabled: bool,
    url: Option<String>,
    /// Empty or omitted leaves the saved secret as it is.
    secret: Option<String>,
}

/// PUT /api/system/fleet-bridge. Reads the whole config and writes it back
/// with these keys changed, so other settings stay.
pub async fn save_settings(
    State(_s): State<AppState>,
    Json(body): Json<SaveBody>,
) -> (StatusCode, Json<Value>) {
    let url = body.url.unwrap_or_default().trim().to_string();
    if body.enabled {
        if let Err(message) = validate_url(&url) {
            return crate::json_error(StatusCode::BAD_REQUEST, message);
        }
    } else if !url.is_empty() {
        if let Err(message) = validate_url(&url) {
            return crate::json_error(StatusCode::BAD_REQUEST, message);
        }
    }
    if let Some(secret) = body.secret.as_deref() {
        if secret.contains(['\n', '\r']) || secret.len() > 200 {
            return crate::json_error(StatusCode::BAD_REQUEST, "That shared secret cannot be saved.");
        }
    }

    let path = sentryusb_config::find_config_path();
    let Ok((mut active, _)) = sentryusb_config::parse_file(path) else {
        return crate::json_error(StatusCode::INTERNAL_SERVER_ERROR, "Couldn't read the current settings.");
    };
    if body.enabled {
        active.insert(ENABLED_KEY.to_string(), "true".into());
    } else {
        active.insert(ENABLED_KEY.to_string(), "false".into());
    }
    if url.is_empty() {
        active.remove(URL_KEY);
    } else {
        active.insert(URL_KEY.to_string(), url);
    }
    if let Some(secret) = body.secret.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        active.insert(SECRET_KEY.to_string(), secret.to_string());
    }
    let _rw = sentryusb_config::rootfs::WritableRoot::acquire();
    if let Err(e) = sentryusb_config::write_file(path, &active) {
        tracing::warn!("fleet bridge settings were not saved ({e})");
        return crate::json_error(StatusCode::INTERNAL_SERVER_ERROR, "Couldn't save that.");
    }
    let saved = public_settings(&active);
    tracing::info!(enabled = saved.enabled, "fleet bridge settings saved");
    (StatusCode::OK, Json(view_json(&active)))
}

fn read_active() -> HashMap<String, String> {
    sentryusb_config::parse_file(sentryusb_config::find_config_path())
        .map(|(active, _)| active)
        .unwrap_or_default()
}

fn validate_url(url: &str) -> Result<(), &'static str> {
    if url.is_empty() {
        return Err("Enter the bridge address before turning this on.");
    }
    if url.len() > 200 || url.chars().any(|c| c.is_whitespace()) {
        return Err("That bridge address cannot be saved.");
    }
    let Some(rest) = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")) else {
        return Err("The bridge address has to start with https:// or http://.");
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err("That bridge address cannot be saved.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect()
    }

    #[test]
    fn disabled_prepares_no_call_even_when_an_address_is_saved() {
        let active = map(&[
            (ENABLED_KEY, "false"),
            (URL_KEY, "https://bridge.example"),
            (SECRET_KEY, "not-a-real-secret"),
        ]);
        assert!(prepare_call(&active).is_none());
        let shown = public_settings(&active);
        assert!(!shown.enabled);
        assert_eq!(shown.url, "https://bridge.example");
        assert!(shown.secret_set);
        let body = view_json(&active).to_string();
        assert!(!body.contains("not-a-real-secret"));
        assert!(body.contains("\"state\":\"off\""));
    }

    #[test]
    fn an_address_alone_does_not_turn_the_hookup_on() {
        let active = map(&[(URL_KEY, "https://bridge.example"), (SECRET_KEY, "not-a-real-secret")]);
        assert!(prepare_call(&active).is_none());
        assert_eq!(public_settings(&active).enabled, false);
    }

    #[test]
    fn an_explicit_on_with_an_address_prepares_one_call_and_hides_the_secret() {
        let active = map(&[
            (ENABLED_KEY, "true"),
            (URL_KEY, "https://bridge.example"),
            (SECRET_KEY, "not-a-real-secret"),
        ]);
        assert_eq!(prepare_call(&active), Some(PreparedCall { url: "https://bridge.example".into() }));
        assert!(!view_json(&active).to_string().contains("not-a-real-secret"));
    }

    #[test]
    fn on_without_an_address_still_prepares_nothing() {
        let active = map(&[(ENABLED_KEY, "true")]);
        assert!(prepare_call(&active).is_none());
        assert_eq!(view_json(&active)["state"], "off");
    }
}
