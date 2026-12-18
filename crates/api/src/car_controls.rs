//! Dashboard car controls. The allow-list is climate, Sentry, and the charge
//! port. Lock and unlock are not commands. Anything that wakes the car or
//! turns Sentry off needs `confirm: true`.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;

use crate::router::AppState;

#[derive(Debug, Deserialize)]
pub struct CarCommand {
    pub command: String,
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verb {
    ClimateOn,
    ClimateOff,
    SetTemp,
    SentryOn,
    SentryOff,
    ChargePortOpen,
    ChargePortClose,
}

pub fn parse_command(cmd: &CarCommand) -> Result<Verb, String> {
    let verb = match cmd.command.as_str() {
        "climate_on" => Verb::ClimateOn,
        "climate_off" => Verb::ClimateOff,
        "set_temp" => Verb::SetTemp,
        "sentry_on" => Verb::SentryOn,
        "sentry_off" => Verb::SentryOff,
        "charge_port_open" => Verb::ChargePortOpen,
        "charge_port_close" => Verb::ChargePortClose,
        "lock" | "unlock" | "auto_lock" => return Err("Lock and unlock are not available.".into()),
        _ => return Err("Unknown car command.".into()),
    };
    if matches!(verb, Verb::ClimateOff | Verb::SentryOff | Verb::SentryOn | Verb::ClimateOn | Verb::ChargePortOpen | Verb::ChargePortClose | Verb::SetTemp) && !cmd.confirm {
        return Err("Confirm this command before it is sent.".into());
    }
    Ok(verb)
}

pub async fn car_command(
    State(state): State<AppState>,
    Json(cmd): Json<CarCommand>,
) -> (StatusCode, Json<serde_json::Value>) {
    let verb = match parse_command(&cmd) {
        Ok(verb) => verb,
        Err(message) => return crate::json_error(StatusCode::BAD_REQUEST, &message),
    };
    match verb {
        Verb::ClimateOn => crate::climate::climate_action(State(state), Json(crate::climate::ClimateActionRequest::new("on", None))).await,
        Verb::ClimateOff => crate::climate::climate_action(State(state), Json(crate::climate::ClimateActionRequest::new("off", None))).await,
        Verb::SetTemp => crate::climate::climate_action(State(state), Json(crate::climate::ClimateActionRequest::new("setTemp", cmd.value))).await,
        Verb::SentryOn => ble(state, "sentry-on").await,
        Verb::SentryOff => ble(state, "sentry-off").await,
        Verb::ChargePortOpen => ble(state, "charge-port-open").await,
        Verb::ChargePortClose => ble(state, "charge-port-close").await,
    }
}

async fn ble(state: AppState, verb: &'static str) -> (StatusCode, Json<serde_json::Value>) {
    let now = chrono::Utc::now().timestamp();
    let store = state.drives.store.clone();
    let healthy = tokio::task::spawn_blocking(move || {
        store.with_read_conn(|conn| -> rusqlite::Result<bool> {
            Ok(crate::ble::wake_controls_health_is_ok(conn, now))
        })
    })
    .await;
    match healthy {
        Ok(Ok(true)) => {}
        Ok(Ok(false)) => return crate::json_error(StatusCode::CONFLICT, "The car command needs a working Bluetooth connection."),
        _ => return crate::json_error(StatusCode::INTERNAL_SERVER_ERROR, "The Bluetooth connection could not be checked."),
    }
    tracing::info!("car command {verb}");
    match sentryusb_shell::run_with_timeout(std::time::Duration::from_secs(30), "/root/bin/sentryusb-ble-action", &[verb]).await {
        Ok(_) => {
            crate::ble::invalidate_latest_sample();
            let command = match verb {
                "sentry-on" => "sentry_on",
                "sentry-off" => "sentry_off",
                "charge-port-open" => "charge_port_open",
                "charge-port-close" => "charge_port_close",
                other => other,
            };
            crate::ble::arm_confirmation(command, None).await;
            (StatusCode::OK, Json(serde_json::json!({ "ok": true, "state": "sent" })))
        }
        Err(e) => crate::json_error(StatusCode::BAD_GATEWAY, &format!("The car did not accept the command: {e:#}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(command: &str, confirm: bool) -> CarCommand {
        CarCommand { command: command.into(), value: None, confirm }
    }

    #[test]
    fn waking_commands_need_confirmation_and_lock_is_refused() {
        assert!(parse_command(&cmd("sentry_off", false)).is_err());
        assert_eq!(parse_command(&cmd("sentry_off", true)).unwrap(), Verb::SentryOff);
        assert_eq!(parse_command(&cmd("charge_port_open", true)).unwrap(), Verb::ChargePortOpen);
        assert!(parse_command(&cmd("unlock", true)).unwrap_err().contains("not available"));
        assert!(parse_command(&cmd("lock", true)).is_err());
        assert!(parse_command(&cmd("honk", true)).is_err());
    }
}
