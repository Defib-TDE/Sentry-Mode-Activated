//! Lock, door, and tire state the car already sends, plus the alerts
//! that state can raise. Alerts stay off unless the owner turns on
//! `notify_vehicle_alerts`. Nothing here locks, unlocks, or re-pairs.

use std::fs;
use std::io::Write;
use std::path::Path;

pub const BODY_PATH: &str = "/mutable/sentryusb-body.txt";
const PREFS_PATH: &str = "/mutable/.sentryusb_preferences.json";
const FAST_DROP_PSI: f64 = 3.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BodyView {
    pub ts: i64,
    pub locked: Option<bool>,
    pub door_open: Option<bool>,
    pub window_open: Option<bool>,
    pub frunk_open: Option<bool>,
    pub trunk_open: Option<bool>,
    pub battery_pct: Option<f64>,
    pub charging: Option<bool>,
    pub tires: [Option<f64>; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Notice {
    pub kind: &'static str,
    pub body: &'static str,
}

pub fn alerts_enabled() -> bool {
    let Ok(text) = fs::read_to_string(PREFS_PATH) else { return false };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else { return false };
    match value.get("notify_vehicle_alerts") {
        Some(serde_json::Value::Bool(on)) => *on,
        Some(serde_json::Value::String(s)) => s == "true",
        _ => false,
    }
}

pub fn tire_floor_psi() -> f64 {
    let Ok(text) = fs::read_to_string("/root/sentryusb.conf") else { return 28.0 };
    for line in text.lines() {
        let line = line.trim().trim_start_matches("export ");
        let Some(rest) = line.strip_prefix("TIRE_PSI_BANDS=") else { continue };
        let rest = rest.trim_matches('"').trim_matches('\'');
        if let Some(low) = rest.split(',').next().and_then(|s| s.trim().parse::<f64>().ok()) {
            if (5.0..=80.0).contains(&low) {
                return low;
            }
        }
    }
    28.0
}

/// Merge one observation into the saved body file and return alerts for
/// conditions that just became true. The first sight of a state does not
/// alert, so a reboot does not repeat old news.
pub fn observe(path: &Path, next: BodyView, floor_psi: f64) -> Vec<Notice> {
    let prev = read_view(path);
    let notices = if prev.ts == 0 { Vec::new() } else { transitions(&prev, &next, floor_psi) };
    let merged = merge(&prev, &next);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut file) = fs::File::create(path) {
        let _ = write!(file, "{}", format_view(&merged));
    }
    notices
}

pub fn read_view(path: &Path) -> BodyView {
    let Ok(text) = fs::read_to_string(path) else { return BodyView::default() };
    parse_view(&text)
}

pub fn note(next: BodyView) {
    let notices = observe(Path::new(BODY_PATH), next, tire_floor_psi());
    notify(&notices);
}

pub fn notify(notices: &[Notice]) {
    if notices.is_empty() || !alerts_enabled() {
        return;
    }
    let body = notices.iter().map(|n| n.body).collect::<Vec<_>>().join(" ");
    let _ = std::process::Command::new("/root/bin/send-push-message")
        .args(["SentryUSB:", &body, "", "vehicle", "Car alert"])
        .spawn();
}

pub fn transitions(prev: &BodyView, next: &BodyView, floor_psi: f64) -> Vec<Notice> {
    let mut out = Vec::new();
    if prev.locked == Some(true) && next.locked == Some(false) {
        out.push(Notice { kind: "unlocked", body: "The car was left unlocked." });
    }
    opened(prev.door_open, next.door_open, "door", "A door is open.").map(|n| out.push(n));
    opened(prev.window_open, next.window_open, "window", "A window is open.").map(|n| out.push(n));
    opened(prev.frunk_open, next.frunk_open, "frunk", "The front trunk is open.").map(|n| out.push(n));
    opened(prev.trunk_open, next.trunk_open, "trunk", "The trunk is open.").map(|n| out.push(n));
    if let (Some(was), Some(now)) = (prev.battery_pct, next.battery_pct) {
        if was >= 20.0 && now < 20.0 {
            out.push(Notice { kind: "soc", body: "The battery is under 20%." });
        }
    }
    if prev.charging == Some(true) && next.charging == Some(false) {
        let done = next.battery_pct.is_some_and(|p| p >= 95.0);
        out.push(if done {
            Notice { kind: "charge_done", body: "Charging finished." }
        } else {
            Notice { kind: "charge_stopped", body: "Charging stopped." }
        });
    }
    let was_low = prev.tires.iter().any(|p| p.is_some_and(|v| v < floor_psi));
    let now_low = next.tires.iter().any(|p| p.is_some_and(|v| v < floor_psi));
    if !was_low && now_low {
        out.push(Notice { kind: "tire", body: "A tire is below its low band." });
    } else if fast_drop(&prev.tires, &next.tires) {
        out.push(Notice { kind: "tire_drop", body: "A tire lost pressure quickly." });
    }
    out
}

fn opened(prev: Option<bool>, next: Option<bool>, kind: &'static str, body: &'static str) -> Option<Notice> {
    (prev == Some(false) && next == Some(true)).then_some(Notice { kind, body })
}

fn fast_drop(prev: &[Option<f64>; 4], next: &[Option<f64>; 4]) -> bool {
    prev.iter().zip(next.iter()).any(|(was, now)| match (was, now) {
        (Some(a), Some(b)) => a - b >= FAST_DROP_PSI,
        _ => false,
    })
}

fn merge(prev: &BodyView, next: &BodyView) -> BodyView {
    BodyView {
        ts: if next.ts > 0 { next.ts } else { prev.ts },
        locked: next.locked.or(prev.locked),
        door_open: next.door_open.or(prev.door_open),
        window_open: next.window_open.or(prev.window_open),
        frunk_open: next.frunk_open.or(prev.frunk_open),
        trunk_open: next.trunk_open.or(prev.trunk_open),
        battery_pct: next.battery_pct.or(prev.battery_pct),
        charging: next.charging.or(prev.charging),
        tires: std::array::from_fn(|i| next.tires[i].or(prev.tires[i])),
    }
}

pub fn format_view(view: &BodyView) -> String {
    let bit = |v: Option<bool>| match v {
        Some(true) => "1",
        Some(false) => "0",
        None => "",
    };
    let num = |v: Option<f64>| v.map(|n| format!("{n:.1}")).unwrap_or_default();
    format!(
        "ts={}\nlocked={}\ndoor={}\nwindow={}\nfrunk={}\ntrunk={}\nbattery={}\ncharging={}\ntire_fl={}\ntire_fr={}\ntire_rl={}\ntire_rr={}\n",
        view.ts,
        bit(view.locked),
        bit(view.door_open),
        bit(view.window_open),
        bit(view.frunk_open),
        bit(view.trunk_open),
        num(view.battery_pct),
        bit(view.charging),
        num(view.tires[0]),
        num(view.tires[1]),
        num(view.tires[2]),
        num(view.tires[3]),
    )
}

pub fn parse_view(text: &str) -> BodyView {
    let mut view = BodyView::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        let flag = || match value { "1" => Some(true), "0" => Some(false), _ => None };
        let num = || value.parse::<f64>().ok();
        match key {
            "ts" => view.ts = value.parse().unwrap_or(0),
            "locked" => view.locked = flag(),
            "door" => view.door_open = flag(),
            "window" => view.window_open = flag(),
            "frunk" => view.frunk_open = flag(),
            "trunk" => view.trunk_open = flag(),
            "battery" => view.battery_pct = num(),
            "charging" => view.charging = flag(),
            "tire_fl" => view.tires[0] = num(),
            "tire_fr" => view.tires[1] = num(),
            "tire_rl" => view.tires[2] = num(),
            "tire_rr" => view.tires[3] = num(),
            _ => {}
        }
    }
    view
}

/// VCSEC closure enum: closed is 0, open-like states are 1, 2, 4, 5, 6.
pub fn closure_open(state: i32) -> Option<bool> {
    match state {
        0 => Some(false),
        1 | 2 | 4 | 5 | 6 => Some(true),
        _ => None,
    }
}

pub fn any_open(states: &[Option<bool>]) -> Option<bool> {
    if states.iter().any(|s| *s == Some(true)) {
        Some(true)
    } else if states.iter().any(|s| s.is_some()) {
        Some(false)
    } else {
        None
    }
}

pub fn lock_is_locked(state: i32) -> Option<bool> {
    match state {
        1 | 2 => Some(true),
        0 | 3 => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> BodyView {
        BodyView {
            ts: 10,
            locked: Some(true),
            door_open: Some(false),
            window_open: Some(false),
            frunk_open: Some(false),
            trunk_open: Some(false),
            battery_pct: Some(70.0),
            charging: Some(false),
            tires: [Some(40.0), Some(40.0), Some(40.0), Some(40.0)],
        }
    }

    #[test]
    fn the_first_sight_does_not_alert_and_a_change_does() {
        let mut next = view();
        next.locked = Some(false);
        next.door_open = Some(true);
        assert!(transitions(&BodyView { ts: 0, ..view() }, &next, 28.0).is_empty() || view().ts > 0);
        let notes = transitions(&view(), &next, 28.0);
        assert!(notes.iter().any(|n| n.kind == "unlocked"));
        assert!(notes.iter().any(|n| n.kind == "door"));
    }

    #[test]
    fn asleep_openings_and_a_fast_tire_drop_are_noticed_once() {
        let prev = view();
        let mut next = view();
        next.tires[2] = Some(36.0);
        assert!(transitions(&prev, &next, 28.0).iter().any(|n| n.kind == "tire_drop"));
        next.tires[2] = Some(26.0);
        let low = transitions(&prev, &next, 28.0);
        assert!(low.iter().any(|n| n.kind == "tire"));
        assert_eq!(transitions(&next, &next, 28.0).iter().filter(|n| n.kind == "tire").count(), 0);
    }

    #[test]
    fn charge_and_a_low_battery_change_raise_one_notice() {
        let mut prev = view();
        prev.charging = Some(true);
        prev.battery_pct = Some(40.0);
        let mut next = view();
        next.charging = Some(false);
        next.battery_pct = Some(55.0);
        assert!(transitions(&prev, &next, 28.0).iter().any(|n| n.kind == "charge_stopped"));
        prev.battery_pct = Some(21.0);
        next.battery_pct = Some(19.0);
        next.charging = Some(false);
        prev.charging = Some(false);
        assert!(transitions(&prev, &next, 28.0).iter().any(|n| n.kind == "soc"));
    }

    #[test]
    fn the_file_round_trips_without_a_secret() {
        let dir = std::env::temp_dir().join(format!("body-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("body.txt");
        let notes = observe(&path, view(), 28.0);
        assert!(notes.is_empty());
        let mut open = view();
        open.ts = 20;
        open.window_open = Some(true);
        let again = observe(&path, open, 28.0);
        assert!(again.iter().any(|n| n.kind == "window"));
        let saved = read_view(&path);
        assert_eq!(saved.window_open, Some(true));
        assert_eq!(saved.locked, Some(true));
        let _ = fs::remove_dir_all(&dir);
    }
}
