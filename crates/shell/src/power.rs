//! A durable line in the shutdown trace before this process reboots or powers off.
//!
//! The write is synced. A reboot that follows immediately used to drop the
//! line when it was still sitting in the page cache, and a failed open was
//! ignored, so the trace had no initiator at all.

use std::io::Write;
use std::path::Path;

const SHUTDOWN_LOG: &str = "/mutable/shutdown-trace.log";
const REBOOT_REASON: &str = "/mutable/.reboot-reason";

/// Appends `initiator` to the shutdown trace and writes the one-line reason
/// the next boot prints. `kind` is `reboot` or `shutdown`.
pub fn record_power_request(kind: &str, initiator: &str) {
    record_power_request_at(kind, initiator, SHUTDOWN_LOG, REBOOT_REASON);
}

fn record_power_request_at(kind: &str, initiator: &str, log_path: &str, reason_path: &str) {
    let initiator: String = initiator
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == ' ')
        .take(80)
        .collect();
    let kind = if kind == "shutdown" { "shutdown" } else { "reboot" };
    let now = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%:z");
    let line = format!("===== {now} [{kind}-request] initiator={initiator} =====\n");
    if let Err(e) = write_synced(log_path, line.as_bytes(), true) {
        tracing::error!("power request was not saved to the shutdown trace ({e})");
    }
    if let Err(e) = write_synced(reason_path, format!("{initiator}\n").as_bytes(), false) {
        tracing::error!("power request reason was not saved ({e})");
    } else {
        tracing::info!("{kind} requested by {initiator}");
    }
}

fn write_synced(path: &str, bytes: &[u8], append: bool) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true);
    if append {
        options.append(true);
    } else {
        options.truncate(true);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    if let Some(parent) = Path::new(path).parent() {
        if let Ok(dir) = std::fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_power_request_is_on_disk_before_the_caller_reboots() {
        let dir = std::env::temp_dir().join(format!(
            "sentryusb-power-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("shutdown-trace.log");
        let reason = dir.join("reason");
        record_power_request_at(
            "reboot",
            "update-install",
            log.to_str().unwrap(),
            reason.to_str().unwrap(),
        );
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.contains("[reboot-request] initiator=update-install"), "{text}");
        assert_eq!(std::fs::read_to_string(&reason).unwrap(), "update-install\n");
        record_power_request_at(
            "shutdown",
            "settings-shutdown",
            log.to_str().unwrap(),
            reason.to_str().unwrap(),
        );
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.contains("[shutdown-request] initiator=settings-shutdown"), "{text}");
        assert!(text.contains("update-install"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
