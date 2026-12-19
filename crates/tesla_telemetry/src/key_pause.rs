//! Pause active car polls when the car rejects this Pi's key.
//!
//! A missing key is not a flaky read. Retrying every few seconds fills the
//! journal and does not put the key back. The pause grows, and a new pairing
//! clears it by deleting the file.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const PATH: &str = "/mutable/sentryusb-ble-key-rejected";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pause {
    pub count: u32,
    pub until_unix: i64,
}

pub fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub fn is_rejected_text(text: &str) -> bool {
    let upper = text.to_ascii_uppercase();
    upper.contains("KEY_NOT_ON_WHITELIST")
        || upper.contains("UNKNOWN_KEY_ID")
        || upper.contains("KEY NOT PAIRED")
}

/// 30s, 60s, 120s, 240s, then 8 minutes. Not the 3-second read retry.
pub fn backoff_secs(count: u32) -> u64 {
    let shift = count.saturating_sub(1).min(4);
    (30u64 << shift).min(8 * 60)
}

pub fn next_pause(previous: u32, now: i64) -> Pause {
    let count = previous.saturating_add(1);
    Pause { count, until_unix: now.saturating_add(backoff_secs(count) as i64) }
}

pub fn remaining(pause: Option<Pause>, now: i64) -> Option<Duration> {
    let pause = pause?;
    // A second rejection is enough. Stay stopped until a new pairing deletes
    // the file. The five-minute return only rechecks that file.
    if pause.count >= 2 {
        return Some(Duration::from_secs(300));
    }
    let left = pause.until_unix.saturating_sub(now);
    (left > 0).then(|| Duration::from_secs(left.max(1) as u64))
}

pub fn encode(pause: Pause) -> String {
    format!("count={}\nuntil={}\n", pause.count, pause.until_unix)
}

pub fn decode(text: &str) -> Option<Pause> {
    let mut count = None;
    let mut until = None;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("count=") {
            count = value.trim().parse().ok();
        } else if let Some(value) = line.strip_prefix("until=") {
            until = value.trim().parse().ok();
        }
    }
    Some(Pause { count: count?, until_unix: until? })
}

pub fn save(path: &Path, pause: Pause) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, encode(pause))
}

pub fn load(path: &Path) -> Option<Pause> {
    decode(&fs::read_to_string(path).ok()?)
}

pub fn clear(path: &Path) {
    let _ = fs::remove_file(path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rejected_key_waits_longer_each_time_and_not_three_seconds() {
        assert!(is_rejected_text("SESSION_INFO_STATUS_KEY_NOT_ON_WHITELIST"));
        assert!(is_rejected_text("MESSAGEFAULT_ERROR_UNKNOWN_KEY_ID"));
        assert!(!is_rejected_text("deadline has elapsed"));
        let first = next_pause(0, 1_000);
        assert_eq!(first.count, 1);
        assert_eq!(remaining(Some(first), 1_000).unwrap().as_secs(), 30);
        let second = next_pause(first.count, first.until_unix);
        assert_eq!(second.until_unix - first.until_unix, 60);
        assert_eq!(remaining(Some(second), second.until_unix).unwrap().as_secs(), 300);
        assert_eq!(backoff_secs(8), 8 * 60);
    }

    #[test]
    fn the_pause_file_round_trips_and_can_be_cleared() {
        let dir = std::env::temp_dir().join(format!("key-pause-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rejected");
        let pause = next_pause(1, 50);
        save(&path, pause).unwrap();
        assert_eq!(load(&path), Some(pause));
        clear(&path);
        assert!(load(&path).is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
