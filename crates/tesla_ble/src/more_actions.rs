//! Driver-key commands beyond climate power and the charge port.
//!
//! Lock, unlock, and remote start are not built here. The add-key request
//! still cannot carry a name; that stays a car-screen rename.

use anyhow::{Result, bail};
use prost::Message;

use crate::actions::ActionPayload;
use crate::proto::car_server::{
    Action, AutoSeatClimateAction, HvacClimateKeeperAction, HvacSeatCoolerActions,
    HvacSeatHeaterActions, HvacSetPreconditioningMaxAction, HvacSteeringWheelHeaterAction,
    MediaNextTrack, MediaPlayAction, MediaPreviousTrack, MediaUpdateVolume, PreconditioningTimes,
    ScheduledChargingAction, ScheduledDepartureAction, SetCabinOverheatProtectionAction,
    VehicleAction, VehicleControlFlashLightsAction, VehicleControlHonkHornAction,
    VehicleControlWindowAction, Void, action, auto_seat_climate_action,
    hvac_climate_keeper_action, hvac_seat_cooler_actions, hvac_seat_heater_actions, vehicle_action,
    vehicle_control_window_action,
};
use crate::proto::universal_message::Domain;
use crate::proto::vcsec::{ClosureMoveRequest, UnsignedMessage, unsigned_message};

fn infotainment(msg: vehicle_action::VehicleActionMsg) -> ActionPayload {
    let action = Action {
        action_msg: Some(action::ActionMsg::VehicleAction(VehicleAction {
            vehicle_action_msg: Some(msg),
        })),
    };
    ActionPayload { domain: Domain::Infotainment, inner: action.encode_to_vec() }
}

fn void() -> Void {
    Void {}
}

pub fn seat_heat(position: &str, level: u8) -> Result<ActionPayload> {
    use hvac_seat_heater_actions::hvac_seat_heater_action::{SeatHeaterLevel, SeatPosition};
    let seat_heater_level = Some(match level {
        0 => SeatHeaterLevel::SeatHeaterOff(void()),
        1 => SeatHeaterLevel::SeatHeaterLow(void()),
        2 => SeatHeaterLevel::SeatHeaterMed(void()),
        3 => SeatHeaterLevel::SeatHeaterHigh(void()),
        _ => bail!("seat heat is 0, 1, 2, or 3"),
    });
    let seat_position = Some(match position {
        "fl" => SeatPosition::CarSeatFrontLeft(void()),
        "fr" => SeatPosition::CarSeatFrontRight(void()),
        "rl" => SeatPosition::CarSeatRearLeft(void()),
        "rc" => SeatPosition::CarSeatRearCenter(void()),
        "rr" => SeatPosition::CarSeatRearRight(void()),
        _ => bail!("unknown seat"),
    });
    Ok(infotainment(vehicle_action::VehicleActionMsg::HvacSeatHeaterActions(
        HvacSeatHeaterActions {
            hvac_seat_heater_action: vec![hvac_seat_heater_actions::HvacSeatHeaterAction {
                seat_heater_level,
                seat_position,
            }],
        },
    )))
}

pub fn seat_cool(position: &str, level: u8) -> Result<ActionPayload> {
    use hvac_seat_cooler_actions::{HvacSeatCoolerLevelE, HvacSeatCoolerPositionE};
    let seat_position = match position {
        "fl" => HvacSeatCoolerPositionE::HvacSeatCoolerPositionFrontLeft,
        "fr" => HvacSeatCoolerPositionE::HvacSeatCoolerPositionFrontRight,
        _ => bail!("seat cooling is only for the front seats"),
    } as i32;
    let seat_cooler_level = match level {
        0 => HvacSeatCoolerLevelE::HvacSeatCoolerLevelOff,
        1 => HvacSeatCoolerLevelE::HvacSeatCoolerLevelLow,
        2 => HvacSeatCoolerLevelE::HvacSeatCoolerLevelMed,
        3 => HvacSeatCoolerLevelE::HvacSeatCoolerLevelHigh,
        _ => bail!("seat cooling is 0, 1, 2, or 3"),
    } as i32;
    Ok(infotainment(vehicle_action::VehicleActionMsg::HvacSeatCoolerActions(
        HvacSeatCoolerActions {
            hvac_seat_cooler_action: vec![hvac_seat_cooler_actions::HvacSeatCoolerAction {
                seat_cooler_level,
                seat_position,
            }],
        },
    )))
}

pub fn wheel_heat(on: bool) -> ActionPayload {
    infotainment(vehicle_action::VehicleActionMsg::HvacSteeringWheelHeaterAction(
        HvacSteeringWheelHeaterAction { power_on: on },
    ))
}

pub fn max_defrost(on: bool) -> ActionPayload {
    infotainment(vehicle_action::VehicleActionMsg::HvacSetPreconditioningMaxAction(
        HvacSetPreconditioningMaxAction { on, manual_override: false, manual_override_mode: vec![] },
    ))
}

pub fn climate_keeper(mode: &str) -> Result<ActionPayload> {
    use hvac_climate_keeper_action::ClimateKeeperActionE;
    let action = match mode {
        "off" => ClimateKeeperActionE::ClimateKeeperActionOff,
        "on" => ClimateKeeperActionE::ClimateKeeperActionOn,
        "dog" => ClimateKeeperActionE::ClimateKeeperActionDog,
        "camp" => ClimateKeeperActionE::ClimateKeeperActionCamp,
        _ => bail!("climate keeper is off, on, dog, or camp"),
    } as i32;
    Ok(infotainment(vehicle_action::VehicleActionMsg::HvacClimateKeeperAction(
        HvacClimateKeeperAction { climate_keeper_action: action, manual_override: true },
    )))
}

pub fn cabin_overheat(mode: &str) -> Result<ActionPayload> {
    let (on, fan_only) = match mode {
        "off" => (false, false),
        "on" => (true, false),
        "fan" => (true, true),
        _ => bail!("cabin overheat is off, on, or fan"),
    };
    Ok(infotainment(vehicle_action::VehicleActionMsg::SetCabinOverheatProtectionAction(
        SetCabinOverheatProtectionAction { on, fan_only },
    )))
}

pub fn auto_seat(position: &str, on: bool) -> Result<ActionPayload> {
    use auto_seat_climate_action::AutoSeatPositionE;
    let seat_position = match position {
        "fl" => AutoSeatPositionE::AutoSeatPositionFrontLeft,
        "fr" => AutoSeatPositionE::AutoSeatPositionFrontRight,
        _ => bail!("auto seat climate is only for the front seats"),
    } as i32;
    Ok(infotainment(vehicle_action::VehicleActionMsg::AutoSeatClimateAction(
        AutoSeatClimateAction {
            carseat: vec![auto_seat_climate_action::CarSeat { on, seat_position }],
        },
    )))
}

pub fn windows(vent: bool) -> ActionPayload {
    use vehicle_control_window_action::Action as Window;
    infotainment(vehicle_action::VehicleActionMsg::VehicleControlWindowAction(
        VehicleControlWindowAction {
            action: Some(if vent { Window::Vent(void()) } else { Window::Close(void()) }),
        },
    ))
}

pub fn flash_lights() -> ActionPayload {
    infotainment(vehicle_action::VehicleActionMsg::VehicleControlFlashLightsAction(
        VehicleControlFlashLightsAction {},
    ))
}

pub fn honk() -> ActionPayload {
    infotainment(vehicle_action::VehicleActionMsg::VehicleControlHonkHornAction(
        VehicleControlHonkHornAction {},
    ))
}

pub fn media_play() -> ActionPayload {
    infotainment(vehicle_action::VehicleActionMsg::MediaPlayAction(MediaPlayAction {}))
}

pub fn media_next() -> ActionPayload {
    infotainment(vehicle_action::VehicleActionMsg::MediaNextTrack(MediaNextTrack {}))
}

pub fn media_prev() -> ActionPayload {
    infotainment(vehicle_action::VehicleActionMsg::MediaPreviousTrack(MediaPreviousTrack {}))
}

pub fn media_volume(delta: i32) -> ActionPayload {
    infotainment(vehicle_action::VehicleActionMsg::MediaUpdateVolume(MediaUpdateVolume {
        media_volume: Some(crate::proto::car_server::media_update_volume::MediaVolume::VolumeDelta(delta)),
    }))
}

fn closure(front: bool) -> ActionPayload {
    use crate::proto::vcsec::ClosureMoveTypeE;
    let open = ClosureMoveTypeE::ClosureMoveTypeOpen as i32;
    let request = if front {
        ClosureMoveRequest { front_trunk: open, ..Default::default() }
    } else {
        ClosureMoveRequest { rear_trunk: open, ..Default::default() }
    };
    let inner = UnsignedMessage {
        sub_message: Some(unsigned_message::SubMessage::ClosureMoveRequest(request)),
    }
    .encode_to_vec();
    ActionPayload { domain: Domain::VehicleSecurity, inner }
}

pub fn frunk_open() -> ActionPayload {
    closure(true)
}

pub fn trunk_open() -> ActionPayload {
    closure(false)
}

fn schedule_minutes(raw: &str) -> Result<i32> {
    let minutes: i32 = raw.parse().map_err(|_| anyhow::anyhow!("schedule time must be minutes past midnight"))?;
    if !(0..24 * 60).contains(&minutes) {
        bail!("schedule time must be between 00:00 and 23:59");
    }
    Ok(minutes)
}

pub fn scheduled_charge(on: bool, minutes: i32) -> ActionPayload {
    infotainment(vehicle_action::VehicleActionMsg::ScheduledChargingAction(ScheduledChargingAction {
        enabled: on,
        charging_time: minutes,
    }))
}

pub fn scheduled_departure(on: bool, minutes: i32) -> ActionPayload {
    infotainment(vehicle_action::VehicleActionMsg::ScheduledDepartureAction(ScheduledDepartureAction {
        enabled: on,
        departure_time: minutes,
        preconditioning_times: on.then_some(PreconditioningTimes {
            times: Some(crate::proto::car_server::preconditioning_times::Times::AllWeek(Void {})),
        }),
        ..Default::default()
    }))
}

/// Wire verbs. `remote-start` and lock are refused by the caller before this.
pub fn parse_more(verb: &str) -> Result<Option<ActionPayload>> {
    if let Some(rest) = verb.strip_prefix("seat-heat:") {
        let (seat, level) = split_level(rest)?;
        return Ok(Some(seat_heat(seat, level)?));
    }
    if let Some(rest) = verb.strip_prefix("seat-cool:") {
        let (seat, level) = split_level(rest)?;
        return Ok(Some(seat_cool(seat, level)?));
    }
    if let Some(mode) = verb.strip_prefix("climate-keeper:") {
        return Ok(Some(climate_keeper(mode)?));
    }
    if let Some(mode) = verb.strip_prefix("cabin-overheat:") {
        return Ok(Some(cabin_overheat(mode)?));
    }
    if let Some(rest) = verb.strip_prefix("scheduled-charge:") {
        let (mode, minutes) = rest.split_once(':').unwrap_or((rest, "0"));
        let on = match mode {
            "on" => true,
            "off" => false,
            _ => bail!("scheduled charge is on or off"),
        };
        return Ok(Some(scheduled_charge(on, if on { schedule_minutes(minutes)? } else { 0 })));
    }
    if let Some(rest) = verb.strip_prefix("scheduled-departure:") {
        let (mode, minutes) = rest.split_once(':').unwrap_or((rest, "0"));
        let on = match mode {
            "on" => true,
            "off" => false,
            _ => bail!("scheduled departure is on or off"),
        };
        return Ok(Some(scheduled_departure(on, if on { schedule_minutes(minutes)? } else { 0 })));
    }
    if let Some(rest) = verb.strip_prefix("auto-seat:") {
        let (seat, on) = rest.split_once(':').ok_or_else(|| anyhow::anyhow!("auto seat needs a seat and on or off"))?;
        let on = match on {
            "on" => true,
            "off" => false,
            _ => bail!("auto seat is on or off"),
        };
        return Ok(Some(auto_seat(seat, on)?));
    }
    Ok(match verb {
        "wheel-heat-on" => Some(wheel_heat(true)),
        "wheel-heat-off" => Some(wheel_heat(false)),
        "defrost-max-on" => Some(max_defrost(true)),
        "defrost-max-off" => Some(max_defrost(false)),
        "windows-vent" => Some(windows(true)),
        "windows-close" => Some(windows(false)),
        "frunk-open" => Some(frunk_open()),
        "trunk-open" => Some(trunk_open()),
        "flash-lights" => Some(flash_lights()),
        "honk" => Some(honk()),
        "media-play" => Some(media_play()),
        "media-next" => Some(media_next()),
        "media-prev" => Some(media_prev()),
        "media-volume-up" => Some(media_volume(1)),
        "media-volume-down" => Some(media_volume(-1)),
        _ => None,
    })
}

fn split_level(rest: &str) -> Result<(&str, u8)> {
    let (seat, level) = rest.split_once(':').ok_or_else(|| anyhow::anyhow!("seat command needs a seat and a level"))?;
    let level: u8 = level.parse().map_err(|_| anyhow::anyhow!("seat level must be 0 to 3"))?;
    Ok((seat, level))
}
