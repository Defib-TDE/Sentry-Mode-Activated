//! A short confirmation after a car command.
//!
//! Parked, climate and the charge port are read about every three minutes.
//! A command already woke the car. This file asks the sampler for that one
//! category immediately, then about 2s, 5s and 10s later, and then stops.
//! The steady poll is unchanged, and nothing here runs unless a command
//! was just accepted. Honk, flash, media and wake have no state to confirm,
//! so they plan nothing.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const PATH: &str = "/mutable/sentryusb-command-followup";
/// Drop a request the sampler never finished. The page gives up at the same time.
pub const EXPIRE_SECS: i64 = 30;
/// Immediate, then these delays from the command. Four reads, then the normal interval.
pub const BURST_OFFSETS_SECS: [i64; 4] = [0, 2, 5, 10];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Climate,
    Sentry,
    Port,
    Closures,
    Charge,
}

impl Category {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Climate => "climate",
            Self::Sentry => "sentry",
            Self::Port => "port",
            Self::Closures => "closures",
            Self::Charge => "charge",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expect {
    On,
    Off,
    /// Cabin setpoint in tenths of a degree Celsius, so 21.5 °C is 215.
    Temp(i32),
    /// Read the category through the burst. The page decides when it matches.
    Refresh,
    WindowsOpen,
    WindowsClosed,
    FrunkOpen,
    TrunkOpen,
    Charging,
    ChargeStopped,
    Limit(i32),
    Amps(i32),
    /// Seat id (`fl`, `fr`, `rl`, `rc`, `rr`) and the level the command set.
    SeatHeat { seat: String, level: i32 },
    SeatCool { seat: String, level: i32 },
    Wheel(bool),
    Defrost(bool),
    Keeper(String),
    Overheat(String),
    AutoSeat { seat: String, on: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FollowUp {
    pub category: Category,
    pub expect: Expect,
    pub started_unix: i64,
    pub reads_done: u32,
}

pub fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn level_of(value: Option<f64>) -> i32 {
    value.unwrap_or(0.0).round() as i32
}

fn seat_id(target: Option<&str>) -> Option<String> {
    let seat = target?.trim();
    matches!(seat, "fl" | "fr" | "rl" | "rc" | "rr").then(|| seat.to_string())
}

fn mode_token(target: Option<&str>) -> Option<String> {
    let mode = target?.trim();
    if mode.is_empty() || mode.len() > 16 || !mode.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(mode.to_string())
}

/// What a successful dashboard or Home Assistant command should confirm.
/// Lock, and the stateless commands, plan nothing, so they add no poll.
pub fn plan(command: &str, temp_c: Option<f64>, value: Option<f64>, target: Option<&str>, now: i64) -> Option<FollowUp> {
    let (category, expect) = match command {
        "climate_on" | "on" => (Category::Climate, Expect::On),
        "climate_off" | "off" => (Category::Climate, Expect::Off),
        "set_temp" | "setTemp" => {
            let temp = temp_c.or(value)?;
            if !temp.is_finite() { return None }
            (Category::Climate, Expect::Temp((temp * 10.0).round() as i32))
        }
        "sentry_on" => (Category::Sentry, Expect::On),
        "sentry_off" => (Category::Sentry, Expect::Off),
        "charge_port_open" => (Category::Port, Expect::On),
        "charge_port_close" => (Category::Port, Expect::Off),
        "windows_vent" => (Category::Closures, Expect::WindowsOpen),
        "windows_close" => (Category::Closures, Expect::WindowsClosed),
        "frunk_open" => (Category::Closures, Expect::FrunkOpen),
        "trunk_open" => (Category::Closures, Expect::TrunkOpen),
        "charge_start" => (Category::Charge, Expect::Charging),
        "charge_stop" => (Category::Charge, Expect::ChargeStopped),
        "set_charge_limit" | "setLimit" => {
            let limit = level_of(value.or(temp_c));
            if !(50..=100).contains(&limit) { return None }
            (Category::Charge, Expect::Limit(limit))
        }
        "set_charging_amps" | "setAmps" => {
            let amps = level_of(value.or(temp_c));
            if !(1..=80).contains(&amps) { return None }
            (Category::Charge, Expect::Amps(amps))
        }
        "seat_heat" => (Category::Climate, Expect::SeatHeat { seat: seat_id(target)?, level: level_of(value) }),
        "seat_cool" => (Category::Climate, Expect::SeatCool { seat: seat_id(target)?, level: level_of(value) }),
        "wheel_heat" => (Category::Climate, Expect::Wheel(level_of(value) > 0)),
        "defrost_max" => (Category::Climate, Expect::Defrost(level_of(value) > 0)),
        "climate_keeper" => (Category::Climate, Expect::Keeper(mode_token(target)?)),
        "cabin_overheat" => (Category::Climate, Expect::Overheat(mode_token(target)?)),
        "auto_seat" => (Category::Climate, Expect::AutoSeat { seat: seat_id(target)?, on: level_of(value) > 0 }),
        "media_volume_up" | "media_volume_down" | "scheduled_charge" | "scheduled_departure" => (Category::Charge, Expect::Refresh),
        _ => return None,
    };
    Some(FollowUp { category, expect, started_unix: now, reads_done: 0 })
}

impl FollowUp {
    pub fn expired(&self, now: i64) -> bool {
        now.saturating_sub(self.started_unix) > EXPIRE_SECS
    }

    fn offset(&self) -> Option<i64> {
        BURST_OFFSETS_SECS.get(self.reads_done as usize).copied()
    }

    pub fn due(&self, now: i64) -> bool {
        self.offset().is_some_and(|offset| now >= self.started_unix.saturating_add(offset))
    }

    /// Seconds until the next read. None means the burst is over.
    pub fn wait_secs(&self, now: i64) -> Option<i64> {
        let offset = self.offset()?;
        Some(self.started_unix.saturating_add(offset).saturating_sub(now))
    }

    /// A read happened. A match, or the last attempt, ends the burst.
    pub fn after_read(self, matched: bool) -> Option<Self> {
        if matched { return None }
        let next = Self { reads_done: self.reads_done.saturating_add(1), ..self };
        next.offset().map(|_| next)
    }

    pub fn matches_flag(&self, observed: Option<bool>) -> bool {
        match self.expect {
            Expect::On => observed == Some(true),
            Expect::Off => observed == Some(false),
            _ => false,
        }
    }

    pub fn matches_temp(&self, celsius: Option<f64>) -> bool {
        let Expect::Temp(tenths) = self.expect else { return false };
        let Some(celsius) = celsius else { return false };
        (celsius * 10.0 - f64::from(tenths)).abs() <= 1.5
    }

    pub fn matches_windows(&self, open: Option<bool>) -> bool {
        match self.expect {
            Expect::WindowsOpen => open == Some(true),
            Expect::WindowsClosed => open == Some(false),
            _ => false,
        }
    }

    pub fn matches_number(&self, observed: Option<i32>) -> bool {
        match self.expect {
            Expect::Limit(want) | Expect::Amps(want) => observed == Some(want),
            _ => false,
        }
    }
}

/// Keep the steady interval unless a confirmation read is sooner.
/// A read that is already due waits two seconds, so a busy radio does not spin.
pub fn sooner(normal: Duration, follow: Option<FollowUp>, now: i64) -> Duration {
    let Some(follow) = follow.filter(|follow| !follow.expired(now)) else { return normal };
    match follow.wait_secs(now) {
        Some(0) => normal.min(Duration::from_secs(2)),
        Some(secs) => normal.min(Duration::from_secs(secs as u64)),
        None => normal,
    }
}

fn expect_text(expect: &Expect) -> String {
    match expect {
        Expect::On => "on".into(),
        Expect::Off => "off".into(),
        Expect::Temp(tenths) => format!("temp:{tenths}"),
        Expect::Refresh => "refresh".into(),
        Expect::WindowsOpen => "windows:open".into(),
        Expect::WindowsClosed => "windows:closed".into(),
        Expect::FrunkOpen => "frunk:open".into(),
        Expect::TrunkOpen => "trunk:open".into(),
        Expect::Charging => "charge:on".into(),
        Expect::ChargeStopped => "charge:off".into(),
        Expect::Limit(limit) => format!("limit:{limit}"),
        Expect::Amps(amps) => format!("amps:{amps}"),
        Expect::SeatHeat { seat, level } => format!("seat:{seat}:{level}"),
        Expect::SeatCool { seat, level } => format!("cool:{seat}:{level}"),
        Expect::Wheel(on) => format!("wheel:{}", if *on { "on" } else { "off" }),
        Expect::Defrost(on) => format!("defrost:{}", if *on { "on" } else { "off" }),
        Expect::Keeper(mode) => format!("keeper:{mode}"),
        Expect::Overheat(mode) => format!("overheat:{mode}"),
        Expect::AutoSeat { seat, on } => format!("autoseat:{seat}:{}", if *on { "on" } else { "off" }),
    }
}

fn parse_expect(raw: &str) -> Result<Expect, ()> {
    Ok(match raw {
        "on" => Expect::On,
        "off" => Expect::Off,
        "refresh" => Expect::Refresh,
        "windows:open" => Expect::WindowsOpen,
        "windows:closed" => Expect::WindowsClosed,
        "frunk:open" => Expect::FrunkOpen,
        "trunk:open" => Expect::TrunkOpen,
        "charge:on" => Expect::Charging,
        "charge:off" => Expect::ChargeStopped,
        "wheel:on" => Expect::Wheel(true),
        "wheel:off" => Expect::Wheel(false),
        "defrost:on" => Expect::Defrost(true),
        "defrost:off" => Expect::Defrost(false),
        other => {
            if let Some(tenths) = other.strip_prefix("temp:") {
                Expect::Temp(tenths.parse().map_err(|_| ())?)
            } else if let Some(limit) = other.strip_prefix("limit:") {
                Expect::Limit(limit.parse().map_err(|_| ())?)
            } else if let Some(amps) = other.strip_prefix("amps:") {
                Expect::Amps(amps.parse().map_err(|_| ())?)
            } else if let Some(rest) = other.strip_prefix("seat:") {
                let (seat, level) = rest.split_once(':').ok_or(())?;
                Expect::SeatHeat { seat: seat.into(), level: level.parse().map_err(|_| ())? }
            } else if let Some(rest) = other.strip_prefix("cool:") {
                let (seat, level) = rest.split_once(':').ok_or(())?;
                Expect::SeatCool { seat: seat.into(), level: level.parse().map_err(|_| ())? }
            } else if let Some(mode) = other.strip_prefix("keeper:") {
                Expect::Keeper(mode.into())
            } else if let Some(mode) = other.strip_prefix("overheat:") {
                Expect::Overheat(mode.into())
            } else if let Some(rest) = other.strip_prefix("autoseat:") {
                let (seat, flag) = rest.split_once(':').ok_or(())?;
                Expect::AutoSeat { seat: seat.into(), on: flag == "on" }
            } else {
                return Err(());
            }
        }
    })
}

pub fn save(path: &Path, follow: FollowUp) -> std::io::Result<()> {
    if let Some(dir) = path.parent() { fs::create_dir_all(dir)? }
    fs::write(path, format!("{} {} {} {}\n", follow.category.as_str(), expect_text(&follow.expect), follow.started_unix, follow.reads_done))
}

pub fn load(path: &Path) -> Option<FollowUp> {
    parse(&fs::read_to_string(path).ok()?).ok()
}

pub fn clear(path: &Path) {
    let _ = fs::remove_file(path);
}

pub fn parse(text: &str) -> Result<FollowUp, ()> {
    let mut parts = text.split_whitespace();
    let category = match parts.next() {
        Some("climate") => Category::Climate,
        Some("sentry") => Category::Sentry,
        Some("port") => Category::Port,
        Some("closures") => Category::Closures,
        Some("charge") => Category::Charge,
        _ => return Err(()),
    };
    let expect = parse_expect(parts.next().ok_or(())?)?;
    let started_unix = parts.next().ok_or(())?.parse::<i64>().map_err(|_| ())?;
    let reads_done = parts.next().ok_or(())?.parse::<u32>().map_err(|_| ())?;
    Ok(FollowUp { category, expect, started_unix, reads_done })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_climate_command_is_read_immediately_then_at_two_five_and_ten_seconds() {
        let follow = plan("climate_on", None, None, None, 1_000).unwrap();
        assert!(follow.due(1_000));
        assert_eq!(follow.wait_secs(1_000), Some(0));
        let after_first = follow.after_read(false).unwrap();
        assert_eq!(after_first.wait_secs(1_000), Some(2));
        assert!(!after_first.due(1_001));
        assert!(after_first.due(1_002));
        let after_second = after_first.after_read(false).unwrap();
        assert_eq!(after_second.wait_secs(1_002), Some(3));
        let after_third = after_second.after_read(false).unwrap();
        assert_eq!(after_third.wait_secs(1_005), Some(5));
        assert!(after_third.after_read(false).is_none());
    }

    #[test]
    fn a_match_ends_the_burst_and_the_steady_interval_stays() {
        let follow = plan("sentry_off", None, None, None, 50).unwrap();
        assert!(follow.clone().after_read(true).is_none());
        assert_eq!(sooner(Duration::from_secs(30), Some(follow.clone()), 50).as_secs(), 2);
        assert_eq!(sooner(Duration::from_secs(30), follow.after_read(false), 50).as_secs(), 2);
        assert_eq!(sooner(Duration::from_secs(30), None, 50).as_secs(), 30);
        assert_eq!(sooner(Duration::from_secs(30), Some(plan("sentry_off", None, None, None, 50).unwrap()), 90).as_secs(), 30);
    }

    #[test]
    fn only_the_commanded_category_counts_and_lock_plans_nothing() {
        assert!(plan("lock", None, None, None, 1).is_none());
        assert!(plan("unlock", None, None, None, 1).is_none());
        assert!(plan("honk", None, None, None, 1).is_none());
        assert!(plan("flash_lights", None, None, None, 1).is_none());
        assert!(plan("wake", None, None, None, 1).is_none());
        assert!(plan("media_play", None, None, None, 1).is_none());
        let climate = plan("climate_on", None, None, None, 1).unwrap();
        assert!(climate.matches_flag(Some(true)));
        assert!(!climate.matches_flag(Some(false)));
        assert!(!climate.matches_flag(None));
        let temp = plan("set_temp", Some(21.5), None, None, 1).unwrap();
        assert!(temp.matches_temp(Some(21.5)));
        assert!(temp.matches_temp(Some(21.4)));
        assert!(!temp.matches_temp(Some(22.0)));
        let port = plan("charge_port_open", None, None, None, 1).unwrap();
        assert_eq!(port.category, Category::Port);
        assert!(port.matches_flag(Some(true)));
    }

    #[test]
    fn windows_trunks_and_charging_ask_for_their_own_reading() {
        let vent = plan("windows_vent", None, None, None, 1).unwrap();
        assert_eq!(vent.category, Category::Closures);
        assert!(vent.matches_windows(Some(true)));
        assert!(!vent.matches_windows(Some(false)));
        let close = plan("windows_close", None, None, None, 1).unwrap();
        assert!(close.matches_windows(Some(false)));
        assert_eq!(plan("frunk_open", None, None, None, 1).unwrap().expect, Expect::FrunkOpen);
        assert_eq!(plan("trunk_open", None, None, None, 1).unwrap().expect, Expect::TrunkOpen);
        assert_eq!(plan("charge_start", None, None, None, 1).unwrap().category, Category::Charge);
        assert_eq!(plan("set_charge_limit", None, Some(80.0), None, 1).unwrap().expect, Expect::Limit(80));
        assert_eq!(plan("set_charging_amps", None, Some(16.0), None, 1).unwrap().expect, Expect::Amps(16));
        let seat = plan("seat_heat", None, Some(2.0), Some("fl"), 1).unwrap();
        assert_eq!(seat.expect, Expect::SeatHeat { seat: "fl".into(), level: 2 });
        assert!(plan("seat_heat", None, Some(2.0), Some("nope"), 1).is_none());
    }

    #[test]
    fn the_file_round_trips_and_a_stale_one_does_not_keep_polling() {
        let dir = std::env::temp_dir().join(format!("followup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("follow");
        let follow = plan("setTemp", Some(20.0), None, None, 5_000).unwrap();
        save(&path, follow.clone()).unwrap();
        assert_eq!(load(&path), Some(follow.clone()));
        let windows = plan("windows_close", None, None, None, 9).unwrap();
        save(&path, windows.clone()).unwrap();
        assert_eq!(load(&path), Some(windows));
        assert!(follow.expired(5_000 + EXPIRE_SECS + 1));
        let _ = fs::remove_dir_all(&dir);
    }
}
