//! Remembered browsers.
//!
//! The cookie is a random token. The Pi stores only its hash, with a label,
//! when it was first remembered, and when it was last used. A token lasts
//! about 90 days and is replaced about once a day. Revoking the row, or
//! signing out everywhere, makes the cookie stop working.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};

pub const COOKIE_NAME: &str = "sentryusb_device";
pub const LIFETIME_SECS: i64 = 90 * 24 * 60 * 60;
const ROTATE_AFTER_SECS: i64 = 24 * 60 * 60;
const MAX_DEVICES: usize = 20;

#[derive(Debug, Clone, Serialize)]
pub struct DeviceRow {
    pub id: String,
    pub label: String,
    pub created: i64,
    pub last_seen: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredDevice {
    id: String,
    hash: String,
    label: String,
    created: i64,
    last_seen: i64,
    rotated: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct File {
    login: String,
    devices: Vec<StoredDevice>,
}

pub struct DeviceStore {
    path: PathBuf,
    login: String,
}

impl DeviceStore {
    pub fn open(path: PathBuf, login: &str) -> Self {
        Self { path, login: login.to_string() }
    }

    pub fn list(&self, now: i64) -> Vec<DeviceRow> {
        self.load(now)
            .devices
            .into_iter()
            .map(|device| DeviceRow {
                id: device.id,
                label: device.label,
                created: device.created,
                last_seen: device.last_seen,
            })
            .collect()
    }

    /// Remember this browser. Returns the cookie token, which is not stored.
    pub fn issue(&self, label: &str, now: i64) -> Option<String> {
        let token = random_token()?;
        let mut file = self.load(now);
        if file.devices.len() >= MAX_DEVICES {
            file.devices.sort_by_key(|device| device.last_seen);
            file.devices.remove(0);
        }
        file.devices.push(StoredDevice {
            id: random_id()?,
            hash: token_hash(&token),
            label: clean_label(label),
            created: now,
            last_seen: now,
            rotated: now,
        });
        self.store(&file)?;
        Some(token)
    }

    /// Accept a cookie. When the token is due to rotate, the new token is
    /// returned and the old one stops working.
    pub fn accept(&self, token: &str, now: i64) -> Option<(String, Option<String>)> {
        let mut file = self.load(now);
        let hash = token_hash(token);
        let device = file.devices.iter_mut().find(|device| constant_time_eq(device.hash.as_bytes(), hash.as_bytes()))?;
        if now.saturating_sub(device.rotated) > LIFETIME_SECS {
            let id = device.id.clone();
            file.devices.retain(|device| device.id != id);
            self.store(&file)?;
            return None;
        }
        device.last_seen = now;
        let id = device.id.clone();
        let rotated = if now.saturating_sub(device.rotated) >= ROTATE_AFTER_SECS {
            let new_token = random_token()?;
            device.hash = token_hash(&new_token);
            device.rotated = now;
            Some(new_token)
        } else {
            None
        };
        self.store(&file)?;
        Some((id, rotated))
    }

    pub fn id_for(&self, token: &str, now: i64) -> Option<String> {
        let file = self.load(now);
        let hash = token_hash(token);
        file.devices.into_iter().find(|device| constant_time_eq(device.hash.as_bytes(), hash.as_bytes())).map(|device| device.id)
    }

    pub fn revoke(&self, id: &str, now: i64) -> bool {
        let mut file = self.load(now);
        let before = file.devices.len();
        file.devices.retain(|device| device.id != id);
        if file.devices.len() == before {
            return false;
        }
        self.store(&file).is_some()
    }

    pub fn revoke_token(&self, token: &str, now: i64) -> bool {
        let hash = token_hash(token);
        let mut file = self.load(now);
        let before = file.devices.len();
        file.devices.retain(|device| !constant_time_eq(device.hash.as_bytes(), hash.as_bytes()));
        if file.devices.len() == before {
            return false;
        }
        self.store(&file).is_some()
    }

    pub fn clear(&self) {
        if self.path.as_os_str().is_empty() {
            return;
        }
        let _ = fs::remove_file(&self.path);
    }

    fn load(&self, now: i64) -> File {
        let text = fs::read_to_string(&self.path).unwrap_or_default();
        let mut file = serde_json::from_str::<File>(&text).unwrap_or(File {
            login: self.login.clone(),
            devices: Vec::new(),
        });
        if file.login != self.login {
            return File { login: self.login.clone(), devices: Vec::new() };
        }
        file.devices.retain(|device| now.saturating_sub(device.rotated) <= LIFETIME_SECS);
        file
    }

    fn store(&self, file: &File) -> Option<()> {
        if self.path.as_os_str().is_empty() {
            return Some(());
        }
        if file_refuses_footage(&self.path) {
            return None;
        }
        let data = serde_json::to_vec(file).ok()?;
        write_private(&self.path, &data).ok()
    }
}

fn file_refuses_footage(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text.contains("/backingfiles/") || text.ends_with(".bin")
}

pub fn clean_label(raw: &str) -> String {
    let label: String = raw.chars().filter(|c| !c.is_control()).take(80).collect();
    let label = label.trim();
    if label.is_empty() { "This browser".to_string() } else { label.to_string() }
}

pub fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn token_hash(token: &str) -> String {
    hex::encode(digest(&SHA256, token.as_bytes()))
}

fn random_token() -> Option<String> {
    let mut bytes = [0u8; 32];
    SystemRandom::new().fill(&mut bytes).ok()?;
    Some(hex::encode(bytes))
}

fn random_id() -> Option<String> {
    let mut bytes = [0u8; 8];
    SystemRandom::new().fill(&mut bytes).ok()?;
    Some(hex::encode(bytes))
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut result = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        result |= x ^ y;
    }
    result == 0
}

fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.new");
    {
        use std::io::Write;
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        file.write_all(data)?;
    }
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remembered_device_can_be_revoked_and_is_not_a_footage_file() {
        let dir = std::env::temp_dir().join(format!("sentryusb-devices-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let store = DeviceStore::open(dir.join("sentryusb-devices.json"), "mark");
        let token = store.issue("Phone", 1_000).unwrap();
        let (id, rotated) = store.accept(&token, 1_000 + 10).unwrap();
        assert!(rotated.is_none());
        assert_eq!(store.list(1_010).len(), 1);
        assert!(store.revoke(&id, 1_010));
        assert!(store.accept(&token, 1_020).is_none());
        assert!(file_refuses_footage(Path::new("/backingfiles/cam_disk.bin")));
        assert!(!file_refuses_footage(&dir.join("sentryusb-devices.json")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_device_from_another_login_is_not_accepted() {
        let dir = std::env::temp_dir().join(format!("sentryusb-devices-login-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sentryusb-devices.json");
        let token = DeviceStore::open(path.clone(), "first").issue("Laptop", 50).unwrap();
        assert!(DeviceStore::open(path, "second").accept(&token, 60).is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
