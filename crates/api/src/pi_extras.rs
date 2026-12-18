//! Opt-in Pi extras that used to live outside SentryUSB.
//!
//! Nothing here runs unless the matching setting is on, except the
//! timesyncd PrivateTmp fix: on a read-only root, `/etc/resolv.conf` points
//! at `/tmp/resolv.conf` and timesyncd's private /tmp hides it, so NTP can
//! never resolve a host. That fix applies itself when the symlink is in
//! place, and `TIMESYNCD_PRIVATETMP=false` turns it back off.
//!
//! Applying is a no-op unless `/backingfiles` exists, so unit tests and a
//! dev machine do not write systemd units.

use std::collections::HashMap;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const QUIRK_STAMP: &str = "/mutable/sentryusb-boot-quirk";

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Plan {
    pub watchdog: bool,
    pub clean_shutdown: bool,
    pub savetime: bool,
    pub archive_low_priority: bool,
    pub timesyncd_share_tmp: bool,
    pub usb_max_current: bool,
    pub usb_quirk: Option<String>,
}

pub(crate) fn plan_from(cfg: &HashMap<String, String>, resolv_in_tmp: bool) -> Plan {
    Plan {
        watchdog: on(cfg.get("USB_WATCHDOG_ENABLED").map(String::as_str)),
        clean_shutdown: on(cfg.get("CLEAN_SHUTDOWN_ENABLED").map(String::as_str)),
        savetime: on(cfg.get("SAVETIME_ENABLED").map(String::as_str)),
        archive_low_priority: on(cfg.get("ARCHIVE_LOW_PRIORITY").map(String::as_str)),
        timesyncd_share_tmp: timesyncd_on(
            cfg.get("TIMESYNCD_PRIVATETMP").map(String::as_str),
            resolv_in_tmp,
        ),
        usb_max_current: on(cfg.get("USB_MAX_CURRENT_ENABLE").map(String::as_str)),
        usb_quirk: cfg
            .get("USB_STORAGE_QUIRK")
            .map(String::as_str)
            .and_then(valid_quirk),
    }
}

fn on(value: Option<&str>) -> bool {
    matches!(norm(value).as_deref(), Some("true" | "yes" | "1" | "on"))
}

/// Unset follows the resolv.conf layout. `false` forces off. `true` forces on.
fn timesyncd_on(value: Option<&str>, resolv_in_tmp: bool) -> bool {
    match norm(value).as_deref() {
        Some("false" | "no" | "0" | "off") => false,
        Some("true" | "yes" | "1" | "on") => true,
        _ => resolv_in_tmp,
    }
}

fn norm(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
}

/// `152d:0580:u` — vendor:product:flags, no spaces.
pub(crate) fn valid_quirk(value: &str) -> Option<String> {
    let value = value.trim();
    let mut parts = value.split(':');
    let vendor = parts.next()?;
    let product = parts.next()?;
    let flags = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let hex = |s: &str| s.len() == 4 && s.chars().all(|c| c.is_ascii_hexdigit());
    if hex(vendor)
        && hex(product)
        && !flags.is_empty()
        && flags.chars().all(|c| c.is_ascii_alphanumeric())
    {
        Some(value.to_ascii_lowercase())
    } else {
        None
    }
}

pub(crate) fn patch_cmdline(text: &str, add: Option<&str>, remove: Option<&str>) -> String {
    let had_nl = text.ends_with('\n') || text.is_empty();
    let mut tokens: Vec<String> = text.split_whitespace().map(str::to_string).collect();
    if let Some(i) = tokens
        .iter()
        .position(|t| t.starts_with("usb-storage.quirks="))
    {
        let mut quirks: Vec<String> = tokens[i]
            .trim_start_matches("usb-storage.quirks=")
            .split(',')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        if let Some(rm) = remove {
            if Some(rm) != add {
                quirks.retain(|q| q != rm);
            }
        }
        if let Some(q) = add {
            if !quirks.iter().any(|have| have == q) {
                quirks.push(q.to_string());
            }
        }
        if quirks.is_empty() {
            tokens.remove(i);
        } else {
            tokens[i] = format!("usb-storage.quirks={}", quirks.join(","));
        }
    } else if let Some(q) = add {
        tokens.push(format!("usb-storage.quirks={q}"));
    }
    let mut line = tokens.join(" ");
    if had_nl || !line.is_empty() {
        line.push('\n');
    }
    line
}

pub(crate) fn patch_config_txt(text: &str, enable: bool) -> String {
    const LINE: &str = "usb_max_current_enable=1";
    if !enable {
        let mut out = text
            .lines()
            .filter(|l| l.trim() != LINE)
            .collect::<Vec<_>>()
            .join("\n");
        if text.ends_with('\n') || text.is_empty() {
            out.push('\n');
        }
        return out;
    }
    if text.lines().any(|l| l.trim() == LINE) {
        return text.to_string();
    }
    let mut out = text.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    if let Some(pos) = out.find("[all]") {
        let after = pos + "[all]".len();
        let nl = out[after..]
            .find('\n')
            .map(|i| after + i + 1)
            .unwrap_or(out.len());
        out.insert_str(nl, &format!("{LINE}\n"));
    } else {
        out.push_str(&format!("[all]\n{LINE}\n"));
    }
    out
}

/// Reconcile units with the saved config. No-op off a SentryUSB Pi.
pub fn apply_installed() {
    if !Path::new("/backingfiles").is_dir() {
        return;
    }
    let _rw = sentryusb_config::rootfs::WritableRoot::acquire();
    let path = sentryusb_config::find_config_path();
    let (active, _) = sentryusb_config::parse_file(path).unwrap_or_default();
    apply_plan(&plan_from(&active, resolv_in_tmp()));
}

/// Called from a config save that already holds the writable-root guard.
pub fn apply_saved(cfg: &HashMap<String, String>) {
    if !Path::new("/backingfiles").is_dir() {
        return;
    }
    apply_plan(&plan_from(cfg, resolv_in_tmp()));
}

fn resolv_in_tmp() -> bool {
    match std::fs::read_link("/etc/resolv.conf") {
        Ok(target) => {
            let text = target.to_string_lossy();
            text == "/tmp/resolv.conf" || text.contains("/tmp/")
        }
        Err(_) => false,
    }
}

fn apply_plan(plan: &Plan) {
    write_exec(
        "/usr/local/bin/usb-watchdog",
        include_str!("../../../setup/pi/extras/usb-watchdog"),
    );
    write_exec(
        "/usr/local/bin/savetime",
        include_str!("../../../setup/pi/extras/savetime"),
    );
    write_exec(
        "/usr/local/bin/savetime-restore",
        include_str!("../../../setup/pi/extras/savetime-restore"),
    );
    write_exec(
        "/usr/local/bin/sentryusb-clean-release",
        include_str!("../../../setup/pi/extras/sentryusb-clean-release"),
    );
    write_exec(
        "/usr/local/bin/sentryusb-shutdown-trace",
        include_str!("../../../setup/pi/extras/sentryusb-shutdown-trace"),
    );
    if !Path::new("/mutable/usb-watchdog.conf").exists() {
        let _ = write_text(
            "/mutable/usb-watchdog.conf",
            include_str!("../../../setup/pi/extras/usb-watchdog.conf.sample"),
            0o644,
        );
    }

    let units = [
        (
            "usb-watchdog.service",
            include_str!("../../../setup/pi/extras/usb-watchdog.service"),
            plan.watchdog,
        ),
        (
            "sentryusb-clean-release.service",
            include_str!("../../../setup/pi/extras/sentryusb-clean-release.service"),
            plan.clean_shutdown,
        ),
        (
            "sentryusb-shutdown-trace.service",
            include_str!("../../../setup/pi/extras/sentryusb-shutdown-trace.service"),
            plan.clean_shutdown,
        ),
        (
            "sentryusb-shutdown-trace-early.service",
            include_str!("../../../setup/pi/extras/sentryusb-shutdown-trace-early.service"),
            plan.clean_shutdown,
        ),
        (
            "savetime.service",
            include_str!("../../../setup/pi/extras/savetime.service"),
            plan.savetime,
        ),
        (
            "savetime.timer",
            include_str!("../../../setup/pi/extras/savetime.timer"),
            plan.savetime,
        ),
        (
            "savetime-restore.service",
            include_str!("../../../setup/pi/extras/savetime-restore.service"),
            plan.savetime,
        ),
    ];
    for (name, body, _) in units {
        let _ = write_text(&format!("/etc/systemd/system/{name}"), body, 0o644);
    }
    drop_in(
        "/etc/systemd/system/sentryusb-archive.service.d/low-priority.conf",
        include_str!("../../../setup/pi/extras/archive-low-priority.conf"),
        plan.archive_low_priority,
    );
    drop_in(
        "/etc/systemd/system/systemd-timesyncd.service.d/privatetmp.conf",
        include_str!("../../../setup/pi/extras/timesyncd-privatetmp.conf"),
        plan.timesyncd_share_tmp,
    );
    apply_boot(plan);
    let _ = std::process::Command::new("systemctl")
        .arg("daemon-reload")
        .status();
    for (name, _, enabled) in units {
        let args: &[&str] = if enabled {
            &["enable", "--now", name]
        } else {
            &["disable", "--now", name]
        };
        let _ = std::process::Command::new("systemctl").args(args).status();
    }
    let _ = std::process::Command::new("systemctl")
        .args(["try-restart", "systemd-timesyncd"])
        .status();
}

fn drop_in(path: &str, body: &str, enable: bool) {
    if enable {
        let _ = write_text(path, body, 0o644);
    } else if Path::new(path).exists() {
        let _ = std::fs::remove_file(path);
    }
}

fn apply_boot(plan: &Plan) {
    let previous = std::fs::read_to_string(QUIRK_STAMP)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(path) = boot_path("cmdline.txt") {
        if let Ok(text) = std::fs::read_to_string(&path) {
            let next = patch_cmdline(&text, plan.usb_quirk.as_deref(), previous.as_deref());
            if next != text {
                let _ = write_text(&path.to_string_lossy(), &next, 0o644);
            }
        }
    }
    match &plan.usb_quirk {
        Some(q) => {
            let _ = write_text(QUIRK_STAMP, q, 0o644);
        }
        None => {
            let _ = std::fs::remove_file(QUIRK_STAMP);
        }
    }
    if let Some(path) = boot_path("config.txt") {
        if let Ok(text) = std::fs::read_to_string(&path) {
            let next = patch_config_txt(&text, plan.usb_max_current);
            if next != text {
                let _ = write_text(&path.to_string_lossy(), &next, 0o644);
            }
        }
    }
}

fn boot_path(name: &str) -> Option<PathBuf> {
    for root in ["/boot/firmware", "/boot"] {
        let path = Path::new(root).join(name);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn write_exec(path: &str, body: &str) {
    let _ = write_text(path, body, 0o755);
}

fn write_text(path: &str, body: &str, mode: u32) -> std::io::Result<()> {
    if let Some(parent) = Path::new(path).parent() {
        std::fs::create_dir_all(parent)?;
    }
    if std::fs::read_to_string(path).ok().as_deref() == Some(body) {
        return Ok(());
    }
    let tmp = format!("{path}.tmp");
    {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(body.as_bytes())?;
        file.sync_all()?;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode))?;
    }
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect()
    }

    #[test]
    fn extras_stay_off_until_turned_on_and_timesyncd_follows_resolv() {
        let off = plan_from(&cfg(&[]), false);
        assert!(!off.watchdog && !off.clean_shutdown && !off.savetime && !off.archive_low_priority);
        assert!(!off.usb_max_current && off.usb_quirk.is_none());
        assert!(!off.timesyncd_share_tmp);
        let auto = plan_from(&cfg(&[]), true);
        assert!(auto.timesyncd_share_tmp);
        let forced_off = plan_from(&cfg(&[("TIMESYNCD_PRIVATETMP", "false")]), true);
        assert!(!forced_off.timesyncd_share_tmp);
        let on = plan_from(
            &cfg(&[
                ("USB_WATCHDOG_ENABLED", "true"),
                ("CLEAN_SHUTDOWN_ENABLED", "yes"),
                ("SAVETIME_ENABLED", "true"),
                ("ARCHIVE_LOW_PRIORITY", "true"),
                ("USB_MAX_CURRENT_ENABLE", "true"),
                ("USB_STORAGE_QUIRK", "152d:0580:u"),
            ]),
            false,
        );
        assert!(
            on.watchdog
                && on.clean_shutdown
                && on.savetime
                && on.archive_low_priority
                && on.usb_max_current
        );
        assert_eq!(on.usb_quirk.as_deref(), Some("152d:0580:u"));
        assert!(valid_quirk("not a quirk").is_none());
        assert!(valid_quirk("152d:0580:u;reboot").is_none());
    }

    #[test]
    fn cmdline_quirk_is_added_and_removed_without_touching_other_tokens() {
        let base = "console=serial0 root=PARTUUID=abc usb-storage.quirks=174c:55aa:u\n";
        let added = patch_cmdline(base, Some("152d:0580:u"), None);
        assert!(added.contains("174c:55aa:u,152d:0580:u"), "{added}");
        assert!(added.contains("root=PARTUUID=abc"));
        let removed = patch_cmdline(&added, None, Some("152d:0580:u"));
        assert_eq!(removed, base);
        let fresh = patch_cmdline("rootwait\n", Some("152d:0580:u"), None);
        assert!(fresh.contains("usb-storage.quirks=152d:0580:u"), "{fresh}");
    }

    #[test]
    fn config_txt_gains_and_loses_only_the_current_line() {
        let base = "[all]\narm_64bit=1\n";
        let on = patch_config_txt(base, true);
        assert!(on.contains("usb_max_current_enable=1\n"), "{on}");
        assert!(on.contains("arm_64bit=1"));
        assert_eq!(patch_config_txt(&on, true), on);
        assert_eq!(patch_config_txt(&on, false), base);
    }
}
