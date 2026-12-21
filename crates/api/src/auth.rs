use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::Request;
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::Response;
use ring::rand::{SecureRandom, SystemRandom};
use serde_json;
use tracing::{info, warn};

const SESSION_COOKIE_NAME: &str = "sentryusb_session";
static AUTH_FOR_LOG: std::sync::OnceLock<AuthState> = std::sync::OnceLock::new();

pub fn remember_auth_for_log(auth: &AuthState) {
    let _ = AUTH_FOR_LOG.set(auth.clone());
}

pub fn log_viewer_handshake_failure(peer: &str) {
    rate_limited_log("tls", "handshake", &format!("viewer TLS handshake failed from {peer}; the regular connection is unchanged"));
}
const SESSION_TTL: Duration = Duration::from_secs(24 * 60 * 60); // 24 hours
const CLEANUP_INTERVAL: Duration = Duration::from_secs(60 * 60); // 1 hour

/// Authentication state shared across the application.
#[derive(Clone)]
pub struct AuthState {
    inner: std::sync::Arc<AuthInner>,
}

struct AuthInner {
    username: String,
    password: RwLock<String>,
    /// When set, a successful sign-in may replace a plaintext password with
    /// its hash. Tests leave this off so they never touch a config file.
    persist_hash: bool,
    sessions: RwLock<HashMap<String, LiveSession>>,
    sessions_file: PathBuf,
    devices_file: PathBuf,
    /// The Home Assistant integration's switch and access keys. A key opens
    /// `/api/integration/*` and nothing else; see `auth_middleware`.
    integration: crate::integration::Access,
}

/// One signed-in browser. The token is the map key and never leaves the server.
#[derive(Clone)]
struct LiveSession {
    expires: SystemTime,
    created: i64,
    last_seen: i64,
    device: String,
}

fn unix_secs(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Why a sign-in was turned away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoginRefusal {
    /// Too many failed attempts from this address; see `LOGIN_RATE_WINDOW`.
    RateLimited,
    WrongCredentials,
}

/// What the web login answers while an address is locked out. The Home
/// Assistant sign-in answers the same.
pub(crate) const RATE_LIMITED_MESSAGE: &str = "Too many failed attempts — try again in a few minutes";

impl AuthState {
    /// Create authentication state with no credentials.
    pub fn disabled() -> Self {
        Self::with_login("", "", PathBuf::new(), PathBuf::new(), crate::integration::Access::open(), false)
    }

    fn with_login(
        username: &str,
        password: &str,
        sessions_file: PathBuf,
        devices_file: PathBuf,
        integration: crate::integration::Access,
        persist_hash: bool,
    ) -> Self {
        AuthState {
            inner: std::sync::Arc::new(AuthInner {
                username: username.to_string(),
                password: RwLock::new(password.to_string()),
                persist_hash,
                sessions: RwLock::new(HashMap::new()),
                sessions_file,
                devices_file,
                integration,
            }),
        }
    }

    /// A state for tests: this web login (none when either part is empty),
    /// nothing on disk, and the Home Assistant integration on or off.
    #[cfg(test)]
    pub(crate) fn for_tests(username: &str, password: &str, integration_enabled: bool) -> Self {
        Self::for_tests_in(None, username, password, integration_enabled)
    }

    /// As `for_tests`, with the Home Assistant keys kept in `folder` the way
    /// `init_auth` keeps them on `/mutable`.
    #[cfg(test)]
    pub(crate) fn for_tests_in(
        folder: Option<&Path>,
        username: &str,
        password: &str,
        integration_enabled: bool,
    ) -> Self {
        use crate::integration::keys::KeyStore;
        let login = (!username.is_empty() && !password.is_empty()).then_some((username, password));
        let keys = match folder {
            Some(folder) => KeyStore::in_folder(folder, login),
            None => KeyStore::in_memory(login),
        };
        Self::with_login(
            username,
            password,
            PathBuf::new(),
            PathBuf::new(),
            crate::integration::Access::new(integration_enabled, keys),
            false,
        )
    }

    /// The Home Assistant integration's switch and access keys.
    pub fn integration(&self) -> &crate::integration::Access {
        &self.inner.integration
    }

    /// The one check of a username and password: the web login and the Home
    /// Assistant sign-in both go through it, so they share the lockout.
    /// A failure counts toward the lockout of `ip`.
    pub(crate) fn check_login(&self, ip: &str, username: &str, password: &str) -> Result<(), LoginRefusal> {
        if login_rate_limited(ip) {
            warn!("[auth] Login rate limit hit for {}", ip);
            return Err(LoginRefusal::RateLimited);
        }
        if !self.verify_password(password) || !constant_time_eq(username.as_bytes(), self.inner.username.as_bytes()) {
            record_login_failure(ip);
            warn!("[auth] Failed login attempt for user {:?} from {}", username, ip);
            return Err(LoginRefusal::WrongCredentials);
        }
        Ok(())
    }

    /// Whether authentication is required.
    pub fn auth_required(&self) -> bool {
        // Partial credentials cannot authenticate anyone, so either blank field
        // disables the gate.
        !self.inner.username.is_empty() && !self.password_now().is_empty()
    }

    fn password_now(&self) -> String {
        self.inner.password.read().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
    }

    /// True when `presented` is the current web password.
    pub fn verify_password(&self, presented: &str) -> bool {
        let stored = self.password_now();
        !self.inner.username.is_empty()
            && !stored.is_empty()
            && crate::password::verify_password(&stored, presented)
    }

    fn set_password(&self, password: &str) {
        *self.inner.password.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = password.to_string();
    }

    /// After a successful sign-in, store an Argon2 hash in place of a
    /// plaintext password. The username and every other setting stay.
    fn upgrade_stored_password(&self) {
        if !self.inner.persist_hash {
            return;
        }
        let current = self.password_now();
        if current.is_empty() || crate::password::is_hash(&current) {
            return;
        }
        let Some(hashed) = crate::password::hash_password(&current) else {
            return;
        };
        let path = sentryusb_config::find_config_path();
        let _rw = sentryusb_config::rootfs::WritableRoot::acquire();
        if let Err(error) = sentryusb_config::replace_active_export(path, "WEB_PASSWORD", &hashed) {
            warn!("[auth] could not store the hashed web password: {error}");
            return;
        }
        self.set_password(&hashed);
        self.inner.integration.keys().replace_login(&self.inner.username, &hashed, true);
        self.save_to_disk();
        info!("[auth] stored the web password as a hash");
    }

    /// Apply a password that Settings just wrote.
    /// The same password being hashed keeps Home Assistant signed in.
    /// A different password signs it out and ends remembered devices.
    pub fn note_saved_password(&self, presented: &str, stored: &str, same_password: bool) {
        if !crate::password::is_hash(stored) {
            return;
        }
        self.set_password(stored);
        if same_password {
            self.inner.integration.keys().replace_login(&self.inner.username, stored, true);
            self.save_to_disk();
        } else if !crate::password::is_hash(presented) {
            if let Ok(mut sessions) = self.inner.sessions.write() {
                sessions.clear();
            }
            self.devices().clear();
            self.save_to_disk();
            self.inner.integration.keys().replace_login(&self.inner.username, stored, false);
        }
    }

    fn devices(&self) -> crate::remembered::DeviceStore {
        crate::remembered::DeviceStore::open(self.inner.devices_file.clone(), &self.login_mark())
    }

    /// Create a new session token.
    pub fn create_session(&self) -> Option<String> {
        self.create_session_for("")
    }

    /// Create a session and remember the device label for the Security page.
    pub fn create_session_for(&self, agent: &str) -> Option<String> {
        let rng = SystemRandom::new();
        let mut bytes = [0u8; 32];
        if rng.fill(&mut bytes).is_err() {
            warn!("[auth] crypto random failed");
            return None;
        }
        let token = hex::encode(bytes);
        let now = SystemTime::now();
        let created = unix_secs(now);
        let session = LiveSession {
            expires: now + SESSION_TTL,
            created,
            last_seen: created,
            device: crate::signin_audit::device_label(agent),
        };
        if let Ok(mut sessions) = self.inner.sessions.write() {
            sessions.insert(token.clone(), session);
        }
        self.save_to_disk();
        Some(token)
    }

    /// Validate a session token and note that this browser was seen.
    pub fn validate_session(&self, token: &str) -> bool {
        self.validate_session_for(token, "")
    }

    pub fn validate_session_for(&self, token: &str, agent: &str) -> bool {
        let now = SystemTime::now();
        let now_unix = unix_secs(now);
        let mut persist = false;
        let ok = if let Ok(mut sessions) = self.inner.sessions.write() {
            match sessions.get_mut(token) {
                Some(session) if now < session.expires => {
                    if now_unix.saturating_sub(session.last_seen) >= 60 {
                        session.last_seen = now_unix;
                        persist = true;
                    }
                    if (session.device.is_empty() || session.device == "Unknown device") && !agent.is_empty() {
                        session.device = crate::signin_audit::device_label(agent);
                        persist = true;
                    }
                    true
                }
                _ => false,
            }
        } else {
            false
        };
        if persist {
            self.save_to_disk();
        }
        ok
    }

    /// Sessions for the Security page. The full token stays on the server.
    pub fn session_list(&self, current: &str) -> serde_json::Value {
        let now = SystemTime::now();
        let mut rows = Vec::new();
        if let Ok(sessions) = self.inner.sessions.read() {
            for (token, session) in sessions.iter() {
                if now >= session.expires { continue; }
                let prefix = crate::signin_audit::prefix(token);
                let (device, created, last_seen) = crate::signin_audit::session_details(&prefix, &session.device, session.created, session.last_seen);
                rows.push(serde_json::json!({
                    "session": prefix,
                    "device": device,
                    "created": created,
                    "last_seen": last_seen,
                    "expires": unix_secs(session.expires),
                    "current": token == current,
                }));
            }
        }
        serde_json::json!({ "sessions": rows })
    }

    pub fn revoke_prefix(&self, prefix: &str) -> bool {
        let mut removed = false;
        if let Ok(mut sessions) = self.inner.sessions.write() {
            let keys: Vec<String> = sessions.keys().filter(|token| crate::signin_audit::prefix(token) == prefix).cloned().collect();
            for key in keys {
                sessions.remove(&key);
                removed = true;
            }
        }
        if removed { self.save_to_disk(); }
        removed
    }

    pub fn revoke_others(&self, current: &str) -> usize {
        let mut count = 0;
        if let Ok(mut sessions) = self.inner.sessions.write() {
            let keys: Vec<String> = sessions.keys().filter(|token| token.as_str() != current).cloned().collect();
            count = keys.len();
            for key in keys { sessions.remove(&key); }
        }
        if count > 0 { self.save_to_disk(); }
        count
    }

    /// Remove a session.
    pub fn remove_session(&self, token: &str) {
        if let Ok(mut sessions) = self.inner.sessions.write() {
            sessions.remove(token);
        }
        self.save_to_disk();
    }

    /// Constant-time credential comparison.
    pub fn check_credentials(&self, username: &str, password: &str) -> bool {
        let u_match = constant_time_eq(username.as_bytes(), self.inner.username.as_bytes());
        u_match && self.verify_password(password)
    }

    /// Start the background cleanup task.
    pub fn start_cleanup_task(&self) {
        let state = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(CLEANUP_INTERVAL).await;
                let mut removed = 0;
                if let Ok(mut sessions) = state.inner.sessions.write() {
                    let now = SystemTime::now();
                    sessions.retain(|token, session| {
                        if now >= session.expires {
                            crate::signin_audit::record("session_expired", "", "", token, false);
                            removed += 1;
                            false
                        } else {
                            true
                        }
                    });
                }
                if removed > 0 {
                    state.save_to_disk();
                }
            }
        });
    }

    /// What ties saved sessions to the login they were made with: sessions
    /// saved under another username or password are not restored.
    fn login_mark(&self) -> String {
        let mut input = b"sentryusb-sessions\0".to_vec();
        input.extend_from_slice(self.inner.username.as_bytes());
        input.push(0);
        input.extend_from_slice(self.password_now().as_bytes());
        hex::encode(ring::digest::digest(&ring::digest::SHA256, &input))
    }

    fn load_from_disk(&self) {
        let path = &self.inner.sessions_file;
        let Ok(data) = std::fs::read_to_string(path) else { return };
        let Ok(stored) = serde_json::from_str::<StoredSessions>(&data) else { return };
        if stored.login != self.login_mark() {
            return;
        }

        let mut loaded = 0;
        if let Ok(mut sessions) = self.inner.sessions.write() {
            let now = SystemTime::now();
            for (token, saved) in stored.sessions {
                let session = saved.into_live();
                if now < session.expires {
                    sessions.insert(token, session);
                    loaded += 1;
                }
            }
        }
        if loaded > 0 {
            info!("[auth] Restored {} active sessions from disk", loaded);
        }
    }

    fn save_to_disk(&self) {
        let path = &self.inner.sessions_file;
        if path.as_os_str().is_empty() {
            return;
        }
        let sessions: HashMap<String, SavedSession> = if let Ok(sessions) = self.inner.sessions.read() {
            sessions
                .iter()
                .map(|(token, session)| {
                    (token.clone(), SavedSession::Detail {
                        expires: unix_secs(session.expires),
                        created: session.created,
                        last_seen: session.last_seen,
                        device: session.device.clone(),
                    })
                })
                .collect()
        } else {
            return;
        };

        let stored = StoredSessions { login: self.login_mark(), sessions };
        if let Ok(data) = serde_json::to_vec(&stored) {
            // Session tokens are bearer credentials: the file is created for
            // root only, then moved into place.
            let staged = path.with_extension("json.new");
            let written = {
                use std::io::Write;
                let mut options = std::fs::OpenOptions::new();
                options.write(true).create(true).truncate(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                options.open(&staged).and_then(|mut file| file.write_all(&data))
            };
            if written.and_then(|()| std::fs::rename(&staged, path)).is_err() {
                let _ = std::fs::remove_file(&staged);
            }
        }
    }
}

/// The sessions file: who was signed in, and the login they signed in with.
#[derive(serde::Serialize, serde::Deserialize)]
struct StoredSessions {
    login: String,
    sessions: HashMap<String, SavedSession>,
}

/// Older session files stored only the expiry. New files keep the device and times.
#[derive(serde::Deserialize, serde::Serialize)]
#[serde(untagged)]
enum SavedSession {
    Expiry(i64),
    Detail {
        expires: i64,
        #[serde(default)]
        created: i64,
        #[serde(default)]
        last_seen: i64,
        #[serde(default)]
        device: String,
    },
}

impl SavedSession {
    fn into_live(self) -> LiveSession {
        match self {
            SavedSession::Expiry(expires) => LiveSession {
                expires: UNIX_EPOCH + Duration::from_secs(expires.max(0) as u64),
                created: 0,
                last_seen: 0,
                device: "Unknown device".into(),
            },
            SavedSession::Detail { expires, created, last_seen, device } => LiveSession {
                expires: UNIX_EPOCH + Duration::from_secs(expires.max(0) as u64),
                created,
                last_seen: if last_seen > 0 { last_seen } else { created },
                device: if device.is_empty() { "Unknown device".into() } else { device },
            },
        }
    }
}

/// Initialize authentication from the config file.
pub fn init_auth() -> AuthState {
    let config_path = sentryusb_config::find_config_path();
    // On the data partition: the file used to sit beside the config, on the
    // system drive, which is read-only on a set-up Pi. Sign-ins were then
    // never saved, and every restart, an update's included, signed the
    // browser out.
    let sessions_file = Path::new(sentryusb_config::mutable_dir()).join(".sentryusb-sessions.json");
    let devices_file = Path::new(sentryusb_config::mutable_dir()).join("sentryusb-devices.json");

    let (active, _, _) = match sentryusb_config::parse_file(config_path) {
        Ok((a, c)) => (a, c, ()),
        Err(e) => {
            warn!("[auth] Could not read config for web auth: {}", e);
            return AuthState::disabled();
        }
    };

    let username = active.get("WEB_USERNAME").cloned().unwrap_or_default();
    let password = active.get("WEB_PASSWORD").cloned().unwrap_or_default();

    if !username.is_empty() {
        info!("[auth] Web authentication enabled for user {:?}", username);
    }

    // Home Assistant's access keys stand for this web login. Opening the
    // store with the login read just now is what signs Home Assistant out
    // when the password changed or the login was switched off: the daemon
    // reads the login only here, at start.
    let login = (!username.is_empty() && !password.is_empty()).then_some((username.as_str(), password.as_str()));
    let integration = crate::integration::Access::new(
        crate::integration::enabled_in(&active),
        integration_keys(login),
    );
    let state = AuthState::with_login(&username, &password, sessions_file, devices_file, integration, true);

    state.load_from_disk();
    state.start_cleanup_task();
    remember_auth_for_log(&state);
    state
}

/// Home Assistant's keys live on the data partition. On a Pi that is the
/// `/mutable` mount point, which exists, empty, until the partition is
/// mounted: the store must not read that as "no keys", or a valid key is
/// refused and Home Assistant asks its owner to sign in again. A folder
/// chosen with SENTRYUSB_MUTABLE_DIR (development) is used as it is.
fn integration_keys(login: Option<(&str, &str)>) -> crate::integration::keys::KeyStore {
    use crate::integration::keys::KeyStore;
    let folder = sentryusb_config::mutable_dir();
    if folder == "/mutable" {
        KeyStore::in_mounted_folder(Path::new(folder), login, |folder| {
            sentryusb_drives::storage::is_separate_mount(&folder.to_string_lossy())
        })
    } else {
        KeyStore::in_folder(Path::new(folder), login)
    }
}

/// True when setup has written a completion marker.
///
/// Both boot paths are supported across Pi OS layouts.
fn setup_is_finished() -> bool {
    const MARKERS: &[&str] = &[
        "/sentryusb/SENTRYUSB_SETUP_FINISHED",
        "/boot/firmware/SENTRYUSB_SETUP_FINISHED",
        "/boot/SENTRYUSB_SETUP_FINISHED",
    ];
    MARKERS.iter().any(|p| std::path::Path::new(p).exists())
}

/// Axum middleware for authentication.
pub async fn auth_middleware(
    axum::extract::State(auth): axum::extract::State<AuthState>,
    req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path().to_string();

    // The Home Assistant integration has its own rules: its switch applies
    // with or without a web login, and it is the only place an access key
    // is looked at. Nothing below reads the Authorization header, so a key
    // opens no other route.
    if crate::integration::is_integration_path(&path) {
        return crate::integration::gate(&auth, req, next).await;
    }

    if !auth.auth_required() {
        return next.run(req).await;
    }

    if !path.starts_with("/api/") {
        return next.run(req).await;
    }

    // Loopback is trusted for the Pi's own root services (archiveloop,
    // notification scripts, keep-accessory, the auto-update coordinator).
    // The one loopback client that forwards requests from someone else is
    // the BLE bridge (server/ble/sentryusb-ble.py), so it MUST enforce this
    // login itself: claiming over BLE requires these credentials when they
    // are set, and an unclaimed Pi serves nothing. Anything new that relays
    // remote requests to loopback (a tunnel, a reverse proxy) has to do the
    // same or this bypass becomes an open door.
    if is_loopback(&req) {
        return next.run(req).await;
    }

    // The frontend needs these endpoints before it can choose login or setup.
    const EXEMPT_ALWAYS: &[&str] = &[
        "/api/setup/status",
        "/api/auth/login",
        "/api/auth/logout",
        "/api/auth/check",
    ];
    if EXEMPT_ALWAYS.contains(&path.as_str()) {
        return next.run(req).await;
    }

    if csrf_blocked(&req) {
        return forbidden();
    }

    let rotation = auth.accept_request(&req);
    if rotation.allowed {
        let mut response = next.run(req).await;
        for cookie in rotation.cookies {
            if let Ok(value) = cookie.parse() {
                response.headers_mut().append(axum::http::header::SET_COOKIE, value);
            }
        }
        return response;
    }

    // Setup endpoints are unauthenticated only until provisioning completes.
    // Exempt only the setup log used by the wizard; all other logs stay gated.
    if !setup_is_finished()
        && (path.starts_with("/api/setup/") || path == "/api/logs/setup")
    {
        return next.run(req).await;
    }

    log_unauthorized(&req);
    unauthorized()
}

struct Accepted {
    allowed: bool,
    cookies: Vec<String>,
}

impl AuthState {
    fn accept_request(&self, req: &Request) -> Accepted {
        let header = cookie_header(req);
        if let Some(token) = extract_cookie(header, SESSION_COOKIE_NAME) {
            let agent = req.headers().get("user-agent").and_then(|value| value.to_str().ok()).unwrap_or("");
            if self.validate_session_for(token, agent) {
                return Accepted { allowed: true, cookies: Vec::new() };
            }
        }
        if let Some(token) = extract_cookie(header, crate::remembered::COOKIE_NAME) {
            let now = crate::remembered::unix_now();
            if let Some((_id, rotated)) = self.devices().accept(token, now) {
                let mut cookies = Vec::new();
                if let Some(token) = rotated {
                    cookies.push(device_cookie(&token));
                }
                // A remembered device is signed in again, so give the browser
                // a fresh session cookie instead of relying on the device cookie alone.
                let agent = req.headers().get("user-agent").and_then(|value| value.to_str().ok()).unwrap_or("");
                if let Some(session) = self.create_session_for(agent) {
                    cookies.push(session_cookie(&session, request_is_https(req)));
                }
                return Accepted { allowed: true, cookies };
            }
        }
        Accepted { allowed: false, cookies: Vec::new() }
    }
}

/// A cookie-authenticated change from another site. Loopback scripts do not
/// send the browser cookie, so they are not asked for the header.
fn csrf_blocked(req: &Request) -> bool {
    if is_loopback(req) {
        return false;
    }
    if matches!(
        *req.method(),
        axum::http::Method::GET | axum::http::Method::HEAD | axum::http::Method::OPTIONS
    ) {
        return false;
    }
    let header = cookie_header(req);
    let has_cookie = extract_cookie(header, SESSION_COOKIE_NAME).is_some()
        || extract_cookie(header, crate::remembered::COOKIE_NAME).is_some();
    if !has_cookie {
        return false;
    }
    req.headers().get("x-sentryusb-request").and_then(|value| value.to_str().ok()) != Some("1")
}

/// Login gate for what is served outside `/api`: dashcam clips, the drive
/// files under `/fs`, and the memory page. It is attached to those services
/// themselves rather than matched by path in `auth_middleware`, so no
/// spelling of a URL that reaches them can skip it. Same rules as the API:
/// loopback and a valid session pass.
pub async fn require_login(
    axum::extract::State(auth): axum::extract::State<AuthState>,
    req: Request,
    next: Next,
) -> Response {
    if !auth.auth_required() || is_loopback(&req) || auth.accept_request(&req).allowed {
        return next.run(req).await;
    }
    unauthorized()
}

/// Puts everything `router` serves, its fallback included, behind
/// `require_login`.
pub fn login_gated(auth: AuthState, router: axum::Router) -> axum::Router {
    router.layer(axum::middleware::from_fn_with_state(auth, require_login))
}

/// True for requests from this Pi itself (see the note in `auth_middleware`).
/// A reverse proxy on the Pi connects from loopback and names the real
/// client in a forwarding header. That client is trusted only when it is
/// also this Pi. A remote client, including one that sends a forged
/// loopback address, still needs the web login.
fn is_loopback(req: &Request) -> bool {
    let peer_loopback = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        // Canonicalize IPv4-mapped IPv6 on dual-stack listeners.
        .is_some_and(|addr| addr.ip().to_canonical().is_loopback());
    if !peer_loopback {
        return false;
    }
    match forwarded_clients(req) {
        None => true,
        Some(clients) => {
            !clients.is_empty() && clients.iter().all(|ip| ip.is_some_and(|ip| ip.is_loopback()))
        }
    }
}

/// Client addresses named by a reverse proxy. `None` when the request
/// was not forwarded. An address that does not parse stays `None` so a
/// garbled header cannot skip the login.
fn forwarded_clients(req: &Request) -> Option<Vec<Option<std::net::IpAddr>>> {
    let headers = req.headers();
    let forwarded = headers.get("x-forwarded-for");
    let real_ip = headers.get("x-real-ip");
    let forwarded_rfc = headers.get("forwarded");
    if forwarded.is_none() && real_ip.is_none() && forwarded_rfc.is_none() {
        return None;
    }
    let mut clients = Vec::new();
    if let Some(value) = forwarded.and_then(|v| v.to_str().ok()) {
        for part in value.split(',') {
            if !part.trim().is_empty() {
                clients.push(parse_forwarded_ip(part));
            }
        }
    }
    if let Some(value) = real_ip.and_then(|v| v.to_str().ok()) {
        if !value.trim().is_empty() {
            clients.push(parse_forwarded_ip(value));
        }
    }
    if let Some(value) = forwarded_rfc.and_then(|v| v.to_str().ok()) {
        for segment in value.split(',') {
            for param in segment.split(';') {
                let param = param.trim();
                if let Some(rest) = param
                    .strip_prefix("for=")
                    .or_else(|| param.strip_prefix("For="))
                {
                    clients.push(parse_forwarded_ip(rest));
                }
            }
        }
    }
    Some(clients)
}

fn parse_forwarded_ip(text: &str) -> Option<std::net::IpAddr> {
    let text = text.trim().trim_matches('"');
    if text.is_empty() {
        return None;
    }
    let ip = if let Some(inner) = text.strip_prefix('[') {
        inner.split(']').next().unwrap_or(inner)
    } else if text.matches(':').count() == 1 && text.contains('.') {
        text.split(':').next().unwrap_or(text)
    } else {
        text
    };
    ip.parse::<std::net::IpAddr>().ok().map(|ip| ip.to_canonical())
}

fn unauthorized() -> Response {
    let body = serde_json::json!({"error": "Authentication required"});
    let mut response = axum::response::Json(body).into_response();
    *response.status_mut() = StatusCode::UNAUTHORIZED;
    response
}

fn forbidden() -> Response {
    let body = serde_json::json!({"error": "Request blocked"});
    let mut response = axum::response::Json(body).into_response();
    *response.status_mut() = StatusCode::FORBIDDEN;
    response
}

fn cookie_header(req: &Request) -> &str {
    req.headers().get("cookie").and_then(|value| value.to_str().ok()).unwrap_or("")
}

fn peer_is_loopback(req: &Request) -> bool {
    req.extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .is_some_and(|addr| addr.ip().to_canonical().is_loopback())
}

fn request_is_https(req: &Request) -> bool {
    if peer_is_loopback(req) {
        if let Some(proto) = req.headers().get("x-forwarded-proto").and_then(|value| value.to_str().ok()) {
            if proto.split(',').next().unwrap_or("").trim().eq_ignore_ascii_case("https") {
                return true;
            }
        }
    }
    req.uri().scheme_str() == Some("https")
}

fn session_cookie(token: &str, https: bool) -> String {
    // Match the remembered-device cookie on HTTPS so one cookie is not kept
    // while the other is dropped.
    let secure = if https { "; Secure" } else { "" };
    format!(
        "{SESSION_COOKIE_NAME}={token}; Path=/; HttpOnly; SameSite=Strict{secure}; Max-Age={}",
        SESSION_TTL.as_secs()
    )
}

fn log_unauthorized(req: &Request) {
    let header = cookie_header(req);
    let session = extract_cookie(header, SESSION_COOKIE_NAME);
    let device = extract_cookie(header, crate::remembered::COOKIE_NAME);
    let agent = req.headers().get("user-agent").and_then(|value| value.to_str().ok()).unwrap_or("");
    let session_valid = session.is_some_and(|token| AUTH_FOR_LOG.get().is_some_and(|auth| auth.validate_session_for(token, agent)));
    let device_valid = device.is_some_and(|token| {
        AUTH_FOR_LOG.get().is_some_and(|auth| auth.devices().id_for(token, crate::remembered::unix_now()).is_some())
    });
    let host = req.headers().get("host").and_then(|value| value.to_str().ok()).unwrap_or("");
    let line = unauthorized_log_line(req.uri().path(), host, session.is_some(), session_valid, device.is_some(), device_valid);
    rate_limited_log("401", req.uri().path(), &line);
}

fn unauthorized_log_line(path: &str, host: &str, session_present: bool, session_valid: bool, device_present: bool, device_valid: bool) -> String {
    format!("auth 401 path={path} host={host} session_cookie={session_present} session_valid={session_valid} device_cookie={device_present} device_valid={device_valid}")
}

fn rate_limited_log(kind: &str, key: &str, line: &str) {
    use std::sync::Mutex;
    static LAST: Mutex<Option<HashMap<String, (std::time::Instant, u32)>>> = Mutex::new(None);
    let mut guard = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    let slot = format!("{kind}:{key}");
    let now = std::time::Instant::now();
    match map.get_mut(&slot) {
        Some((seen, skipped)) if now.duration_since(*seen) < Duration::from_secs(10) => {
            *skipped += 1;
        }
        Some((seen, skipped)) => {
            if *skipped > 0 {
                info!("{line} repeated={skipped}");
            } else {
                info!("{line}");
            }
            *seen = now;
            *skipped = 0;
        }
        None => {
            info!("{line}");
            map.insert(slot, (now, 0));
        }
    }
}

fn clear_cookie(name: &str) -> String {
    format!("{name}=; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=0")
}

/// Remembered-device cookie. Secure is always set: the browser stores it
/// only on HTTPS, which is the home-network viewer.
fn device_cookie(token: &str) -> String {
    format!(
        "{}={token}; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age={}",
        crate::remembered::COOKIE_NAME,
        crate::remembered::LIFETIME_SECS
    )
}

/// Extract a cookie value from a Cookie header string.
fn extract_cookie<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    for part in header.split(';') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix(name) {
            if let Some(value) = value.strip_prefix('=') {
                return Some(value);
            }
        }
    }
    None
}

/// Constant-time byte comparison.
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

use axum::Json;
use axum::response::IntoResponse;
use serde::Deserialize;


/// Lock an IP out after five failed logins within five minutes.
const LOGIN_RATE_WINDOW: Duration = Duration::from_secs(5 * 60);
const LOGIN_RATE_MAX_FAILS: usize = 5;

struct LoginFailures {
    fails: Vec<std::time::Instant>,
    strikes: u32,
    locked_until: Option<std::time::Instant>,
}

fn login_rate_store() -> &'static std::sync::Mutex<HashMap<String, LoginFailures>> {
    static STORE: std::sync::OnceLock<std::sync::Mutex<HashMap<String, LoginFailures>>> =
        std::sync::OnceLock::new();
    STORE.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

/// 1 minute, then 2, 4, 8, and 15 minutes.
fn backoff_secs(strikes: u32) -> u64 {
    (60u64 << strikes.min(4)).min(15 * 60)
}

fn login_rate_limited(ip: &str) -> bool {
    let mut map = match login_rate_store().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let Some(entry) = map.get_mut(ip) else {
        return false;
    };
    let now = std::time::Instant::now();
    if entry.locked_until.is_some_and(|until| now < until) {
        return true;
    }
    entry.locked_until = None;
    let cutoff = now.checked_sub(LOGIN_RATE_WINDOW);
    entry.fails.retain(|at| cutoff.map(|cutoff| *at > cutoff).unwrap_or(true));
    if entry.fails.is_empty() && entry.strikes == 0 {
        map.remove(ip);
    }
    false
}

fn record_login_failure(ip: &str) {
    let mut map = match login_rate_store().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let entry = map.entry(ip.to_string()).or_insert(LoginFailures {
        fails: Vec::new(),
        strikes: 0,
        locked_until: None,
    });
    let now = std::time::Instant::now();
    if entry.locked_until.is_some_and(|until| now < until) {
        return;
    }
    entry.fails.push(now);
    if entry.fails.len() >= LOGIN_RATE_MAX_FAILS {
        let wait = std::time::Duration::from_secs(backoff_secs(entry.strikes));
        entry.locked_until = Some(now + wait);
        entry.strikes = entry.strikes.saturating_add(1);
        entry.fails.clear();
    }
}

fn clear_login_failures(ip: &str) {
    let mut map = match login_rate_store().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    map.remove(ip);
}

#[derive(Deserialize)]
pub struct LoginRequest {
    username: String,
    password: String,
    #[serde(default)]
    remember: bool,
}

/// POST /api/auth/login
pub async fn handle_login(
    axum::extract::State(auth): axum::extract::State<AuthState>,
    axum::extract::ConnectInfo(addr): axum::extract::ConnectInfo<std::net::SocketAddr>,
    req: Request,
) -> Response {
    if !auth.auth_required() {
        return (StatusCode::BAD_REQUEST, Json(serde_json::json!({"error": "Authentication is not configured"}))).into_response();
    }

    let https = request_is_https(&req);
    let label = req.headers().get("user-agent").and_then(|value| value.to_str().ok()).unwrap_or("").to_string();
    let existing = cookie_header(&req).to_string();
    let bytes = axum::body::to_bytes(req.into_body(), 8 * 1024).await.unwrap_or_default();
    let req: LoginRequest = match serde_json::from_slice(&bytes) {
        Ok(req) => req,
        Err(_) => {
            return (StatusCode::BAD_REQUEST, Json(serde_json::json!({"error": "Invalid sign-in"}))).into_response();
        }
    };

    let ip = addr.ip().to_canonical().to_string();
    match auth.check_login(&ip, &req.username, &req.password) {
        Ok(()) => {}
        Err(LoginRefusal::RateLimited) => {
            crate::signin_audit::record("login_rate_limited", &ip, &label, "", false);
            return (StatusCode::TOO_MANY_REQUESTS, Json(serde_json::json!({ "error": RATE_LIMITED_MESSAGE })))
                .into_response();
        }
        Err(LoginRefusal::WrongCredentials) => {
            crate::signin_audit::record("login_failed", &ip, &label, "", false);
            return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({"error": "Invalid username or password"}))).into_response();
        }
    }
    clear_login_failures(&ip);
    if let Some(token) = extract_cookie(&existing, SESSION_COOKIE_NAME) {
        auth.remove_session(token);
    }
    let before = auth.password_now();
    auth.upgrade_stored_password();
    if !crate::password::is_hash(&before) && crate::password::is_hash(&auth.password_now()) {
        crate::signin_audit::record("password_hash_upgrade", &ip, &label, "", false);
    }

    let token = match auth.create_session_for(&label) {
        Some(token) => token,
        None => {
            return (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": "Failed to create session"}))).into_response();
        }
    };

    let mut response = Json(serde_json::json!({"success": true})).into_response();
    if let Ok(value) = session_cookie(&token, https).parse() {
        response.headers_mut().append(axum::http::header::SET_COOKIE, value);
    }
    crate::signin_audit::record("login_ok", &ip, &label, &token, req.remember);
    if req.remember {
        crate::signin_audit::record("remembered_device", &ip, &label, &token, true);
        if let Some(device) = auth.devices().issue(&label, crate::remembered::unix_now()) {
            if let Ok(value) = device_cookie(&device).parse() {
                response.headers_mut().append(axum::http::header::SET_COOKIE, value);
            }
        }
    }
    response
}

/// POST /api/auth/logout
pub async fn handle_logout(
    axum::extract::State(auth): axum::extract::State<AuthState>,
    req: Request,
) -> impl axum::response::IntoResponse {
    let cookie_header = req
        .headers()
        .get("cookie")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    if let Some(token) = extract_cookie(cookie_header, SESSION_COOKIE_NAME) {
        crate::signin_audit::record("logout", "", "", token, false);
        auth.remove_session(token);
    }
    if let Some(token) = extract_cookie(cookie_header, crate::remembered::COOKIE_NAME) {
        auth.devices().revoke_token(token, crate::remembered::unix_now());
    }

    let body = serde_json::json!({"success": true});
    let mut response = axum::response::Json(body).into_response();
    append_cleared_cookies(&mut response);
    response
}

/// POST /api/auth/logout-all — end every session and remembered device.
pub async fn handle_logout_all(
    axum::extract::State(auth): axum::extract::State<AuthState>,
) -> Response {
    if let Ok(mut sessions) = auth.inner.sessions.write() {
        sessions.clear();
    }
    auth.save_to_disk();
    auth.devices().clear();
    let mut response = Json(serde_json::json!({"success": true})).into_response();
    append_cleared_cookies(&mut response);
    response
}

/// GET /api/auth/devices
pub async fn handle_devices(
    axum::extract::State(auth): axum::extract::State<AuthState>,
    req: Request,
) -> Json<serde_json::Value> {
    let now = crate::remembered::unix_now();
    let current = cookie_header(&req)
        .to_string();
    let current_id = extract_cookie(&current, crate::remembered::COOKIE_NAME)
        .and_then(|token| auth.devices().id_for(token, now));
    Json(serde_json::json!({
        "devices": auth.devices().list(now),
        "current_id": current_id,
    }))
}

/// DELETE /api/auth/devices/{id}
pub async fn handle_revoke_device(
    axum::extract::State(auth): axum::extract::State<AuthState>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> (StatusCode, Json<serde_json::Value>) {
    if auth.devices().revoke(&id, crate::remembered::unix_now()) {
        (StatusCode::OK, Json(serde_json::json!({"success": true})))
    } else {
        (StatusCode::NOT_FOUND, Json(serde_json::json!({"error": "That device is not remembered"})))
    }
}

fn append_cleared_cookies(response: &mut Response) {
    for name in [SESSION_COOKIE_NAME, crate::remembered::COOKIE_NAME] {
        if let Ok(value) = clear_cookie(name).parse() {
            response.headers_mut().append(axum::http::header::SET_COOKIE, value);
        }
    }
}

/// GET /api/auth/check
pub async fn handle_auth_check(
    axum::extract::State(auth): axum::extract::State<AuthState>,
    req: Request,
) -> Response {
    let auth_required = auth.auth_required();
    // Loopback is already trusted by the API gate. The page follows this
    // check, so a browser on this Pi must be told it is signed in or it
    // asks for a password the API is not requiring.
    let mut authenticated = !auth_required || is_loopback(&req);

    let mut cookies = Vec::new();
    if auth_required && !authenticated {
        let accepted = auth.accept_request(&req);
        authenticated = accepted.allowed;
        cookies = accepted.cookies;
    }

    let mut response = Json(serde_json::json!({
        "authenticated": authenticated,
        "auth_required": auth_required,
    })).into_response();
    for cookie in cookies {
        if let Ok(value) = cookie.parse() {
            response.headers_mut().append(axum::http::header::SET_COOKIE, value);
        }
    }
    response
}

#[cfg(test)]
mod media_gate_tests {
    use super::*;
    use axum::body::Body;
    use axum::routing::get;
    use tower::ServiceExt;

    fn auth(username: &str, password: &str) -> AuthState {
        AuthState::for_tests(username, password, true)
    }

    /// Laid out like the real server: a media mount, a gated page outside
    /// /api, and the SPA fallback.
    fn app(auth: &AuthState) -> axum::Router {
        axum::Router::new()
            .nest_service(
                "/TeslaCam",
                login_gated(auth.clone(), axum::Router::new().fallback(|| async { "clip" })),
            )
            .route(
                "/memory",
                get(|| async { "memory" }).layer(axum::middleware::from_fn_with_state(
                    auth.clone(),
                    require_login,
                )),
            )
            .fallback(|| async { "spa" })
    }

    async fn get_body(app: axum::Router, path: &str, cookie: Option<&str>, peer: Option<&str>) -> (StatusCode, String) {
        let mut req = Request::builder().uri(path);
        if let Some(cookie) = cookie {
            req = req.header("cookie", cookie);
        }
        let mut req = req.body(Body::empty()).unwrap();
        if let Some(peer) = peer {
            req.extensions_mut()
                .insert(axum::extract::ConnectInfo::<std::net::SocketAddr>(peer.parse().unwrap()));
        }
        let res = app.oneshot(req).await.unwrap();
        let status = res.status();
        let body = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    const CLIP: &str = "/TeslaCam/SavedClips/2024-01-01_12-00-00/2024-01-01_11-59-00-front.mp4";

    #[test]
    fn sign_ins_survive_a_restart_but_not_a_changed_login() {
        let folder = std::env::temp_dir().join(format!("sentryusb-sessions-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join(".sentryusb-sessions.json");
        let start = |password: &str| {
            let state = AuthState::with_login("scott", password, file.clone(), PathBuf::new(), crate::integration::Access::open(), false);
            state.load_from_disk();
            state
        };

        let token = start("first").create_session().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // The same login after a restart: still signed in.
        assert!(start("first").validate_session(&token));
        // A changed password: the saved sign-in is not restored.
        assert!(!start("second").validate_session(&token));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[tokio::test]
    async fn media_and_memory_need_the_web_login_when_it_is_set() {
        let auth = auth("admin", "secret");
        for path in [CLIP, "/TeslaCam", "/TeslaCam/", "/memory"] {
            let (status, body) = get_body(app(&auth), path, None, None).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{path} served without login: {body}");
            let (status, _) = get_body(app(&auth), path, Some("sentryusb_session=forged"), None).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{path} accepted a forged session");
        }

        let token = auth.create_session().unwrap();
        let cookie = format!("theme=dark; {SESSION_COOKIE_NAME}={token}");
        assert_eq!(get_body(app(&auth), CLIP, Some(&cookie), None).await, (StatusCode::OK, "clip".into()));
        assert_eq!(get_body(app(&auth), "/memory", Some(&cookie), None).await, (StatusCode::OK, "memory".into()));
    }

    #[tokio::test]
    async fn other_spellings_never_reach_the_media() {
        let auth = auth("admin", "secret");
        for path in ["//TeslaCam/x.mp4", "/%54eslaCam/x.mp4", "/teslacam/x.mp4", "/TeslaCam/../TeslaCam/x.mp4"] {
            let (_, body) = get_body(app(&auth), path, None, None).await;
            assert_ne!(body, "clip", "{path} reached the media without login");
        }
    }

    #[tokio::test]
    async fn loopback_and_disabled_login_pass() {
        let auth_on = auth("admin", "secret");
        assert_eq!(get_body(app(&auth_on), CLIP, None, Some("127.0.0.1:5000")).await.0, StatusCode::OK);
        assert_eq!(get_body(app(&auth_on), CLIP, None, Some("[::ffff:127.0.0.1]:5000")).await.0, StatusCode::OK);
        assert_eq!(get_body(app(&auth_on), CLIP, None, Some("192.168.4.2:5000")).await.0, StatusCode::UNAUTHORIZED);

        let mut forwarded = Request::builder()
            .uri(CLIP)
            .header("x-forwarded-for", "203.0.113.5")
            .body(Body::empty())
            .unwrap();
        forwarded.extensions_mut().insert(axum::extract::ConnectInfo::<std::net::SocketAddr>(
            "127.0.0.1:5000".parse().unwrap(),
        ));
        let res = app(&auth_on).oneshot(forwarded).await.unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

        // The Pi's own browser, through the local proxy, is still loopback.
        let mut local_proxy = Request::builder()
            .uri(CLIP)
            .header("x-forwarded-for", "127.0.0.1")
            .body(Body::empty())
            .unwrap();
        local_proxy.extensions_mut().insert(axum::extract::ConnectInfo::<std::net::SocketAddr>(
            "127.0.0.1:5000".parse().unwrap(),
        ));
        let res = app(&auth_on).oneshot(local_proxy).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        // A LAN client that claims to be loopback is not.
        let mut spoofed = Request::builder()
            .uri(CLIP)
            .header("x-forwarded-for", "127.0.0.1")
            .body(Body::empty())
            .unwrap();
        spoofed.extensions_mut().insert(axum::extract::ConnectInfo::<std::net::SocketAddr>(
            "192.168.4.2:5000".parse().unwrap(),
        ));
        let res = app(&auth_on).oneshot(spoofed).await.unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

        // Partial credentials disable web login, as for the API.
        for off in [auth("", ""), auth("admin", "")] {
            assert_eq!(get_body(app(&off), CLIP, None, None).await, (StatusCode::OK, "clip".into()));
        }
    }

    #[tokio::test]
    async fn loopback_auth_check_does_not_ask_the_ui_to_sign_in() {
        let auth = auth("defib", "secret");
        let check = |peer: &str, forwarded: Option<&str>| {
            let auth = auth.clone();
            let peer = peer.to_string();
            let forwarded = forwarded.map(str::to_string);
            async move {
                let mut req = Request::builder().uri("/api/auth/check");
                if let Some(forwarded) = forwarded {
                    req = req.header("x-forwarded-for", forwarded);
                }
                let mut req = req.body(Body::empty()).unwrap();
                req.extensions_mut().insert(axum::extract::ConnectInfo::<std::net::SocketAddr>(
                    peer.parse().unwrap(),
                ));
                let response = handle_auth_check(axum::extract::State(auth), req).await;
                let bytes = axum::body::to_bytes(response.into_body(), 1024).await.unwrap();
                let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                body["authenticated"].as_bool().unwrap()
            }
        };
        assert!(check("127.0.0.1:9", None).await);
        assert!(check("[::1]:9", None).await);
        assert!(check("127.0.0.1:9", Some("127.0.0.1")).await);
        assert!(!check("127.0.0.1:9", Some("203.0.113.5")).await);
        assert!(!check("192.168.4.2:9", None).await);
        assert!(!check("192.168.4.2:9", Some("127.0.0.1")).await);
    }

    /// Loopback trust requires both ends. The TCP peer must be this Pi
    /// (127.0.0.1 or ::1) and, when a proxy names a client, that client
    /// must be loopback too. A LAN client that sends X-Forwarded-For,
    /// X-Real-IP, or Forwarded claiming to be loopback is not trusted.
    #[tokio::test]
    async fn a_lan_client_cannot_spoof_loopback_headers() {
        let auth_on = auth("defib", "secret");
        for (name, value) in [
            ("x-forwarded-for", "127.0.0.1"),
            ("x-forwarded-for", "::1"),
            ("x-real-ip", "127.0.0.1"),
            ("x-real-ip", "::1"),
            ("forwarded", "for=127.0.0.1"),
            ("forwarded", "for=\"[::1]\""),
        ] {
            let mut req = Request::builder()
                .uri(CLIP)
                .header(name, value)
                .body(Body::empty())
                .unwrap();
            req.extensions_mut().insert(axum::extract::ConnectInfo::<std::net::SocketAddr>(
                "192.168.4.2:5000".parse().unwrap(),
            ));
            let res = app(&auth_on).oneshot(req).await.unwrap();
            assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{name}: {value} from the LAN was trusted");
        }

        // The proxy is on this Pi and the client it names is this Pi.
        let mut local = Request::builder()
            .uri(CLIP)
            .header("x-real-ip", "::1")
            .header("x-forwarded-for", "127.0.0.1")
            .body(Body::empty())
            .unwrap();
        local.extensions_mut().insert(axum::extract::ConnectInfo::<std::net::SocketAddr>(
            "[::1]:9".parse().unwrap(),
        ));
        assert_eq!(app(&auth_on).oneshot(local).await.unwrap().status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn remote_status_requires_a_login() {
        use axum::middleware::from_fn_with_state;
        use axum::routing::{get, post};
        let auth = auth("defib", "secret");
        let app = || {
            axum::Router::new()
                .route("/api/status", get(|| async { "status" }))
                .route("/api/car/command", post(|| async { "command" }))
                .layer(from_fn_with_state(auth.clone(), auth_middleware))
        };
        let send = |method: &str, peer: &str, cookie: Option<String>, header: bool| {
            let app = app();
            let peer = peer.to_string();
            let method = method.to_string();
            async move {
                let mut builder = Request::builder().method(method.as_str()).uri(if method == "POST" { "/api/car/command" } else { "/api/status" });
                if let Some(cookie) = cookie {
                    builder = builder.header("cookie", cookie);
                }
                if header {
                    builder = builder.header("x-sentryusb-request", "1");
                }
                let mut req = builder.body(Body::empty()).unwrap();
                req.extensions_mut().insert(axum::extract::ConnectInfo::<std::net::SocketAddr>(peer.parse().unwrap()));
                app.oneshot(req).await.unwrap().status()
            }
        };
        assert_eq!(send("GET", "192.168.4.2:9", None, false).await, StatusCode::UNAUTHORIZED);
        assert_eq!(send("GET", "127.0.0.1:9", None, false).await, StatusCode::OK);
        assert_eq!(send("GET", "[::1]:9", None, false).await, StatusCode::OK);
        let token = auth.create_session().unwrap();
        let cookie = format!("sentryusb_session={token}");
        assert_eq!(send("GET", "192.168.4.2:9", Some(cookie.clone()), false).await, StatusCode::OK);
        assert_eq!(send("POST", "192.168.4.2:9", Some(cookie.clone()), false).await, StatusCode::FORBIDDEN);
        assert_eq!(send("POST", "192.168.4.2:9", Some(cookie), true).await, StatusCode::OK);
        assert_eq!(send("POST", "127.0.0.1:9", None, false).await, StatusCode::OK);
    }

    #[test]
    fn unauthorized_diagnostics_never_include_cookie_values() {
        let line = unauthorized_log_line("/api/drives", "sentryusb.local", true, false, true, true);
        assert!(line.contains("path=/api/drives"));
        assert!(line.contains("session_cookie=true"));
        assert!(line.contains("device_cookie=true"));
        assert!(!line.contains("sentryusb_session="));
        assert!(!line.contains("sentryusb_device="));
        let secret = "abc123secrettoken";
        assert!(!line.contains(secret));
    }

    #[test]
    fn lockout_grows_and_stops_at_fifteen_minutes() {
        assert_eq!(backoff_secs(0), 60);
        assert_eq!(backoff_secs(1), 120);
        assert_eq!(backoff_secs(3), 480);
        assert_eq!(backoff_secs(8), 15 * 60);
    }
}
