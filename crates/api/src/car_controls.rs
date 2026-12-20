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
    pub target: Option<String>,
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
    /// A signed BLE verb, already checked. `park` means the car must be in Park.
    Wire { verb: String, park: bool },
}

fn wire(verb: String, park: bool) -> Verb {
    Verb::Wire { verb, park }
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
        "remote_start" | "remote_drive" => return Err("Remote start is not available.".into()),
        "wheel_heat" => wire(if cmd.value.unwrap_or(0.0) > 0.0 { "wheel-heat-on" } else { "wheel-heat-off" }.into(), false),
        "defrost_max" => wire(if cmd.value.unwrap_or(0.0) > 0.0 { "defrost-max-on" } else { "defrost-max-off" }.into(), false),
        "windows_vent" => wire("windows-vent".into(), true),
        "windows_close" => wire("windows-close".into(), true),
        "frunk_open" => wire("frunk-open".into(), true),
        "trunk_open" => wire("trunk-open".into(), true),
        "flash_lights" => wire("flash-lights".into(), false),
        "honk" => wire("honk".into(), false),
        "wake" => wire("wake".into(), false),
        "media_play" => wire("media-play".into(), false),
        "media_next" => wire("media-next".into(), false),
        "media_prev" => wire("media-prev".into(), false),
        "media_volume_up" => wire("media-volume-up".into(), false),
        "media_volume_down" => wire("media-volume-down".into(), false),
        "charge_start" => wire("charge-start".into(), false),
        "charge_stop" => wire("charge-stop".into(), false),
        "scheduled_charge" | "scheduled_departure" => {
            if !cmd.confirm {
                return Err("Confirm this command before it is sent.".into());
            }
            let on = cmd.value.unwrap_or(0.0) > 0.0;
            let minutes = cmd.target.as_deref().unwrap_or("0");
            if on && (minutes.is_empty() || !minutes.chars().all(|c| c.is_ascii_digit())) {
                return Err("Schedule time must be minutes past midnight.".into());
            }
            let prefix = if cmd.command == "scheduled_charge" { "scheduled-charge" } else { "scheduled-departure" };
            return Ok(wire(format!("{prefix}:{}:{}", if on { "on" } else { "off" }, if on { minutes } else { "0" }), false));
        }
        "seat_heat" | "seat_cool" | "climate_keeper" | "cabin_overheat" | "auto_seat" | "set_charge_limit" | "set_charging_amps" => {
            return seat_or_mode(cmd);
        }
        _ => return Err("Unknown car command.".into()),
    };
    if !cmd.confirm {
        return Err("Confirm this command before it is sent.".into());
    }
    Ok(verb)
}

fn seat_or_mode(cmd: &CarCommand) -> Result<Verb, String> {
    if !cmd.confirm {
        return Err("Confirm this command before it is sent.".into());
    }
    let target = cmd.target.as_deref().unwrap_or("");
    let level = cmd.value.unwrap_or(0.0).round() as i32;
    let verb = match cmd.command.as_str() {
        "seat_heat" => format!("seat-heat:{target}:{level}"),
        "seat_cool" => format!("seat-cool:{target}:{level}"),
        "auto_seat" => format!("auto-seat:{target}:{}", if level > 0 { "on" } else { "off" }),
        "climate_keeper" => format!("climate-keeper:{target}"),
        "cabin_overheat" => format!("cabin-overheat:{target}"),
        "set_charge_limit" => format!("set-charge-limit:{level}"),
        "set_charging_amps" => format!("set-charging-amps:{level}"),
        _ => return Err("Unknown car command.".into()),
    };
    if verb.contains("..") || verb.contains('/') || target.chars().any(|c| !c.is_ascii_alphanumeric()) {
        return Err("Unknown car command.".into());
    }
    Ok(wire(verb, false))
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
        Verb::SentryOn => ble(state, "sentry-on", "sentry_on").await,
        Verb::SentryOff => ble(state, "sentry-off", "sentry_off").await,
        Verb::ChargePortOpen => ble(state, "charge-port-open", "charge_port_open").await,
        Verb::ChargePortClose => ble(state, "charge-port-close", "charge_port_close").await,
        Verb::Wire { verb, park } => {
            if park {
                if let Err(message) = crate::ble::require_parked() {
                    return crate::json_error(StatusCode::CONFLICT, message);
                }
            }
            let record = cmd.command.clone();
            ble_owned(state, verb, record, cmd.value, cmd.target.clone()).await
        }
    }
}

async fn ble(state: AppState, verb: &'static str, record: &'static str) -> (StatusCode, Json<serde_json::Value>) {
    ble_owned(state, verb.to_string(), record.to_string(), None, None).await
}

async fn ble_owned(state: AppState, verb: String, record: String, value: Option<f64>, target: Option<String>) -> (StatusCode, Json<serde_json::Value>) {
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
    match sentryusb_shell::run_with_timeout(std::time::Duration::from_secs(30), "/root/bin/sentryusb-ble-action", &[&verb]).await {
        Ok(_) => {
            crate::ble::invalidate_latest_sample();
            crate::ble::note_command_ok(&record);
            crate::ble::arm_confirmation_detail(&record, None, value, target.as_deref()).await;
            (StatusCode::OK, Json(serde_json::json!({ "ok": true, "state": "sent" })))
        }
        Err(e) => crate::json_error(StatusCode::BAD_GATEWAY, &format!("The car did not accept the command: {e:#}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(command: &str, confirm: bool) -> CarCommand {
        CarCommand { command: command.into(), value: None, target: None, confirm }
    }

    #[test]
    fn waking_commands_need_confirmation_and_lock_and_remote_start_are_refused() {
        assert!(parse_command(&cmd("sentry_off", false)).is_err());
        assert_eq!(parse_command(&cmd("sentry_off", true)).unwrap(), Verb::SentryOff);
        assert_eq!(parse_command(&cmd("charge_port_open", true)).unwrap(), Verb::ChargePortOpen);
        assert!(parse_command(&cmd("unlock", true)).unwrap_err().contains("not available"));
        assert!(parse_command(&cmd("lock", true)).is_err());
        assert!(parse_command(&cmd("remote_start", true)).unwrap_err().contains("not available"));
        assert!(matches!(parse_command(&cmd("honk", true)).unwrap(), Verb::Wire { park: false, .. }));
        assert!(matches!(parse_command(&cmd("frunk_open", true)).unwrap(), Verb::Wire { park: true, .. }));
        assert!(parse_command(&cmd("frunk_open", false)).is_err());
    }
}
