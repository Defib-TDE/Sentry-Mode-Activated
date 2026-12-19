//! A short confirmation after a car command.
//!
//! Parked, climate and the charge port are read about every three minutes.
//! A command already woke the car. This file asks the sampler for that one
//! category immediately, then about 2s, 5s and 10s later, and then stops.
//! The steady poll is unchanged, and nothing here runs unless a command
//! was just accepted.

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
}

impl Category {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Climate => "climate",
            Self::Sentry => "sentry",
            Self::Port => "port",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expect {
    On,
    Off,
    /// Cabin setpoint in tenths of a degree Celsius, so 21.5 °C is 215.
    Temp(i32),
    /// Read the category through the burst. The page decides when it matches.
    Refresh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FollowUp {
    pub category: Category,
    pub expect: Expect,
    pub started_unix: i64,
    pub reads_done: u32,
}

pub fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// What a successful dashboard or Home Assistant command should confirm.
/// Lock and anything else plan nothing, so they add no poll.
pub fn plan(command: &str, temp_c: Option<f64>, now: i64) -> Option<FollowUp> {
    let (category, expect) = match command {
        "climate_on" | "on" => (Category::Climate, Expect::On),
        "climate_off" | "off" => (Category::Climate, Expect::Off),
        "set_temp" | "setTemp" => {
            let temp = temp_c?;
            if !temp.is_finite() { return None }
            (Category::Climate, Expect::Temp((temp * 10.0).round() as i32))
        }
        "sentry_on" => (Category::Sentry, Expect::On),
        "sentry_off" => (Category::Sentry, Expect::Off),
        "charge_port_open" => (Category::Port, Expect::On),
        "charge_port_close" => (Category::Port, Expect::Off),
        "seat_heat" | "seat_cool" | "wheel_heat" | "defrost_max" | "climate_keeper"
        | "cabin_overheat" | "auto_seat" | "windows_vent" | "windows_close" | "frunk_open"
        | "trunk_open" | "flash_lights" | "honk" | "wake" | "media_play" | "media_next"
        | "media_prev" | "charge_start" | "charge_stop" => (Category::Climate, Expect::Refresh),
        _ => return None,
    };
    Some(FollowUp { category, expect, started_unix: now, reads_done: 0 })
}

impl FollowUp {
    pub fn expired(self, now: i64) -> bool {
        now.saturating_sub(self.started_unix) > EXPIRE_SECS
    }

    fn offset(self) -> Option<i64> {
        BURST_OFFSETS_SECS.get(self.reads_done as usize).copied()
    }

    pub fn due(self, now: i64) -> bool {
        self.offset().is_some_and(|offset| now >= self.started_unix.saturating_add(offset))
    }

    /// Seconds until the next read. None means the burst is over.
    pub fn wait_secs(self, now: i64) -> Option<i64> {
        let offset = self.offset()?;
        Some(self.started_unix.saturating_add(offset).saturating_sub(now))
    }

    /// A read happened. A match, or the last attempt, ends the burst.
    pub fn after_read(self, matched: bool) -> Option<Self> {
        if matched { return None }
        let next = Self { reads_done: self.reads_done.saturating_add(1), ..self };
        next.offset().map(|_| next)
    }

    pub fn matches_flag(self, observed: Option<bool>) -> bool {
        match self.expect {
            Expect::On => observed == Some(true),
            Expect::Off => observed == Some(false),
            Expect::Temp(_) | Expect::Refresh => false,
        }
    }

    pub fn matches_temp(self, celsius: Option<f64>) -> bool {
        let Expect::Temp(tenths) = self.expect else { return false };
        let Some(celsius) = celsius else { return false };
        (celsius * 10.0 - f64::from(tenths)).abs() <= 1.5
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

pub fn save(path: &Path, follow: FollowUp) -> std::io::Result<()> {
    if let Some(dir) = path.parent() { fs::create_dir_all(dir)? }
    let expect = match follow.expect {
        Expect::On => "on".to_string(),
        Expect::Off => "off".to_string(),
        Expect::Temp(tenths) => format!("temp:{tenths}"),
        Expect::Refresh => "refresh".to_string(),
    };
    fs::write(path, format!("{} {expect} {} {}\n", follow.category.as_str(), follow.started_unix, follow.reads_done))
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
        _ => return Err(()),
    };
    let expect = match parts.next() {
        Some("on") => Expect::On,
        Some("off") => Expect::Off,
        Some("refresh") => Expect::Refresh,
        Some(raw) => {
            let tenths = raw.strip_prefix("temp:").ok_or(())?.parse::<i32>().map_err(|_| ())?;
            Expect::Temp(tenths)
        }
        None => return Err(()),
    };
    let started_unix = parts.next().ok_or(())?.parse::<i64>().map_err(|_| ())?;
    let reads_done = parts.next().ok_or(())?.parse::<u32>().map_err(|_| ())?;
    Ok(FollowUp { category, expect, started_unix, reads_done })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_climate_command_is_read_immediately_then_at_two_five_and_ten_seconds() {
        let follow = plan("climate_on", None, 1_000).unwrap();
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
        let follow = plan("sentry_off", None, 50).unwrap();
        assert!(follow.after_read(true).is_none());
        assert_eq!(sooner(Duration::from_secs(30), Some(follow), 50).as_secs(), 2);
        assert_eq!(sooner(Duration::from_secs(30), follow.after_read(false), 50).as_secs(), 2);
        assert_eq!(sooner(Duration::from_secs(30), None, 50).as_secs(), 30);
        assert_eq!(sooner(Duration::from_secs(30), Some(follow), 90).as_secs(), 30);
    }

    #[test]
    fn only_the_commanded_category_counts_and_lock_plans_nothing() {
        assert!(plan("lock", None, 1).is_none());
        assert!(plan("unlock", None, 1).is_none());
        let climate = plan("climate_on", None, 1).unwrap();
        assert!(climate.matches_flag(Some(true)));
        assert!(!climate.matches_flag(Some(false)));
        assert!(!climate.matches_flag(None));
        let temp = plan("set_temp", Some(21.5), 1).unwrap();
        assert!(temp.matches_temp(Some(21.5)));
        assert!(temp.matches_temp(Some(21.4)));
        assert!(!temp.matches_temp(Some(22.0)));
        let port = plan("charge_port_open", None, 1).unwrap();
        assert_eq!(port.category, Category::Port);
        assert!(port.matches_flag(Some(true)));
    }

    #[test]
    fn the_file_round_trips_and_a_stale_one_does_not_keep_polling() {
        let dir = std::env::temp_dir().join(format!("followup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("follow");
        let follow = plan("setTemp", Some(20.0), 5_000).unwrap();
        save(&path, follow).unwrap();
        assert_eq!(load(&path), Some(follow));
        assert!(follow.expired(5_000 + EXPIRE_SECS + 1));
        let _ = fs::remove_dir_all(&dir);
    }
}
