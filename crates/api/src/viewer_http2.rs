//! Secure multi-camera viewer.
//!
//! Browsers keep about six plain HTTP connections to one host, so six camera
//! streams stall. This listens on its own port with TLS and HTTP/2 so those
//! streams share one connection. The ordinary server keeps its port. Anything
//! already listening on 443, including Caddy, is left running.
//!
//! `VIEWER_HTTP2` defaults on when the key is missing, so an existing
//! `sentryusb.conf` is not rewritten at boot. `false` turns the listener off.
//! If the certificate cannot be made, or the port is taken, playback stays on
//! the connection the browser already has.

use std::fs;
use std::io::{Cursor, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use axum::Json;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair,
    KeyUsagePurpose,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use serde::Deserialize;
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use tower::Service;
use tower::ServiceExt;
use x509_parser::prelude::*;

pub const KEY: &str = "VIEWER_HTTP2";
pub const PORT: u16 = 8443;
const CA_CN: &str = "SentryMode Local Proxy CA";
const REASON_CERT: &str = "The certificate could not be created. Playback stays on the regular connection.";
const REASON_PORT: &str = "The secure viewer port is already in use. Playback stays on the regular connection.";

static APP: OnceLock<axum::Router> = OnceLock::new();
static HTTP_PORT: AtomicU16 = AtomicU16::new(0);
static GENERATION: AtomicU64 = AtomicU64::new(1);
static STOP: Mutex<Option<tokio::sync::watch::Sender<bool>>> = Mutex::new(None);
static SHARED: Mutex<Shared> = Mutex::new(Shared {
    running: false,
    reason: None,
    reused: false,
    ca_pem: None,
});

struct Shared {
    running: bool,
    reason: Option<String>,
    reused: bool,
    ca_pem: Option<String>,
}

struct Material {
    ca_pem: String,
    leaf_pem: String,
    key_pem: String,
    reused: bool,
}

/// True unless the setting is an explicit off. A missing key stays on, and
/// the file is not modified to record that.
pub fn enabled_value(value: Option<&str>) -> bool {
    match value.map(str::trim).filter(|text| !text.is_empty()) {
        None => true,
        Some(text) => !matches!(text.to_ascii_lowercase().as_str(), "false" | "0" | "no" | "off"),
    }
}

pub fn setting_enabled() -> bool {
    let path = sentryusb_config::find_config_path();
    let Ok((active, commented)) = sentryusb_config::parse_file(path) else {
        return true;
    };
    enabled_value(sentryusb_config::get_config_value(&active, &commented, KEY).as_deref())
}

/// Remember the layered app and open the secure listener if the setting is on.
pub fn install(app: axum::Router, http_port: u16) {
    HTTP_PORT.store(http_port, Ordering::Relaxed);
    let _ = APP.set(app);
    refresh();
}

/// Start or stop the listener after a settings save. Does not write config.
pub fn refresh() {
    if APP.get().is_none() {
        return;
    }
    let generation = GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
    tokio::spawn(async move {
        apply(generation).await;
    });
}

pub async fn status() -> impl IntoResponse {
    let shared = lock(&SHARED);
    let body = serde_json::json!({
        "enabled": setting_enabled(),
        "running": shared.running,
        "port": PORT,
        "http_port": http_port(),
        "reason": shared.reason,
        "reused_existing": shared.reused,
    });
    (StatusCode::OK, Json(body))
}

pub async fn ca() -> impl IntoResponse {
    let pem = lock(&SHARED).ca_pem.clone().and_then(|text| certificate_blocks(&text));
    let Some(pem) = pem else {
        return crate::json_error(StatusCode::NOT_FOUND, "The viewer certificate is not available.").into_response();
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/x-pem-file"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"SentryMode-Local-Proxy-CA.crt\""),
        ],
        pem,
    )
        .into_response()
}

#[derive(Deserialize)]
pub struct FallbackBody {
    reason: String,
}

pub async fn fallback(Json(body): Json<FallbackBody>) -> impl IntoResponse {
    let reason = match body.reason.as_str() {
        "handshake" => "handshake",
        "protocol" => "protocol",
        "timeout" => "timeout",
        "unavailable" => "unavailable",
        _ => "unknown",
    };
    tracing::info!("viewer HTTP/2 fallback: {reason}");
    crate::json_ok()
}

fn http_port() -> u16 {
    match HTTP_PORT.load(Ordering::Relaxed) {
        0 => 80,
        port => port,
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

async fn apply(generation: u64) {
    stop_listener();
    if !setting_enabled() {
        remember(false, Some("The secure viewer is off. Playback stays on the regular connection.".into()), false, None);
        return;
    }
    let Some(app) = APP.get().cloned() else {
        return;
    };
    let material = match tokio::task::spawn_blocking(prepare_default).await {
        Ok(Ok(material)) => material,
        Ok(Err(reason)) => {
            tracing::warn!("viewer HTTP/2 certificate was not created: {reason}");
            remember(false, Some(REASON_CERT.into()), false, None);
            return;
        }
        Err(error) => {
            tracing::warn!("viewer HTTP/2 certificate task failed: {error}");
            remember(false, Some(REASON_CERT.into()), false, None);
            return;
        }
    };
    if generation != GENERATION.load(Ordering::Relaxed) {
        return;
    }
    let config = match server_config(&material.leaf_pem, &material.key_pem, &material.ca_pem) {
        Ok(config) => config,
        Err(error) => {
            tracing::warn!("viewer HTTP/2 certificate was rejected: {error}");
            remember(false, Some(REASON_CERT.into()), false, None);
            return;
        }
    };
    let addr = SocketAddr::from((std::net::Ipv6Addr::UNSPECIFIED, PORT));
    let listener = match TcpListener::bind(addr).await {
        Ok(listener) => listener,
        Err(error) => {
            tracing::warn!("viewer HTTP/2 port was not opened: {error}");
            remember(false, Some(REASON_PORT.into()), false, Some(certificate_blocks(&material.ca_pem).unwrap_or_default()));
            return;
        }
    };
    if generation != GENERATION.load(Ordering::Relaxed) {
        return;
    }
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
    *lock(&STOP) = Some(stop_tx);
    remember(true, None, material.reused, certificate_blocks(&material.ca_pem));
    tracing::info!(
        reused = material.reused,
        "viewer HTTP/2 is listening. The regular server and port 443 are unchanged."
    );
    let acceptor = TlsAcceptor::from(config);
    tokio::spawn(accept_loop(listener, acceptor, app, stop_rx, generation));
}

fn remember(running: bool, reason: Option<String>, reused: bool, ca_pem: Option<String>) {
    let mut shared = lock(&SHARED);
    shared.running = running;
    shared.reason = reason;
    shared.reused = reused;
    if ca_pem.is_some() {
        shared.ca_pem = ca_pem.filter(|text| !text.is_empty());
    } else if !running {
        shared.ca_pem = None;
    }
}

fn stop_listener() {
    if let Some(stop) = lock(&STOP).take() {
        let _ = stop.send(true);
    }
    lock(&SHARED).running = false;
}

async fn accept_loop(
    listener: TcpListener,
    acceptor: TlsAcceptor,
    app: axum::Router,
    mut stop: tokio::sync::watch::Receiver<bool>,
    generation: u64,
) {
    loop {
        if generation != GENERATION.load(Ordering::Relaxed) || *stop.borrow() {
            break;
        }
        let accepted = tokio::select! {
            _ = stop.changed() => break,
            accepted = listener.accept() => accepted,
        };
        let Ok((stream, peer)) = accepted else {
            break;
        };
        let acceptor = acceptor.clone();
        let app = app.clone();
        tokio::spawn(async move {
            let Ok(tls) = acceptor.accept(stream).await else {
                tracing::info!("viewer TLS handshake failed; the regular connection is unchanged");
                return;
            };
            let io = hyper_util::rt::TokioIo::new(tls);
            let mut make = app.into_make_service_with_connect_info::<SocketAddr>();
            let service = Service::<SocketAddr>::call(&mut make, peer).await.expect("connect info");
            let service = service.map_request(|request: hyper::Request<hyper::body::Incoming>| {
                request.map(axum::body::Body::new)
            });
            let hyper = hyper_util::service::TowerToHyperService::new(service);
            let builder = hyper_util::server::conn::auto::Builder::new(hyper_util::rt::TokioExecutor::new());
            if let Err(error) = builder.serve_connection_with_upgrades(io, hyper).await {
                tracing::debug!("viewer connection ended: {error}");
            }
        });
    }
}

fn prepare_default() -> Result<Material, String> {
    let store = PathBuf::from(sentryusb_config::mutable_dir()).join("sentryusb-viewer-tls");
    let names = current_names();
    load_material(&store, &names, &search_roots())
}

fn search_roots() -> Vec<PathBuf> {
    ["/etc/caddy", "/etc/sentry-h2proxy", "/etc/sentryusb", "/var/lib/caddy", "/root/.local/share/caddy", "/root/.sentryusb"]
        .into_iter()
        .map(PathBuf::from)
        .collect()
}

fn current_names() -> Vec<String> {
    desired_names(&hostname(), &interface_addresses())
}

fn desired_names(hostname: &str, addresses: &[IpAddr]) -> Vec<String> {
    let host = hostname.trim().trim_matches('.');
    let mut names = Vec::new();
    if !host.is_empty() {
        names.push(host.to_string());
        if !host.to_ascii_lowercase().ends_with(".local") {
            names.push(format!("{host}.local"));
        }
    }
    names.extend(["sentrymode".to_string(), "SentryMode".to_string(), "sentrymode.local".to_string()]);
    for address in addresses {
        if usable_address(*address) {
            names.push(address.to_string());
        }
    }
    names.sort();
    names.dedup();
    names
}

fn usable_address(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(ip) => !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local() && !ip.is_multicast() && !ip.is_broadcast(),
        IpAddr::V6(ip) => !ip.is_loopback() && !ip.is_unspecified() && !ip.is_unicast_link_local() && !ip.is_multicast(),
    }
}

fn hostname() -> String {
    fs::read_to_string("/etc/hostname")
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "sentrymode".to_string())
}

fn interface_addresses() -> Vec<IpAddr> {
    #[cfg(unix)]
    {
        read_interface_addresses()
    }
    #[cfg(not(unix))]
    {
        Vec::new()
    }
}

#[cfg(unix)]
fn read_interface_addresses() -> Vec<IpAddr> {
    let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
    // getifaddrs writes a list we free on drop. A null result means there are no addresses.
    if unsafe { libc::getifaddrs(&mut head) } != 0 {
        return Vec::new();
    }
    struct Free(*mut libc::ifaddrs);
    impl Drop for Free {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { libc::freeifaddrs(self.0) }
            }
        }
    }
    let _free = Free(head);
    let mut found = Vec::new();
    let mut cursor = head;
    while !cursor.is_null() {
        let entry = unsafe { &*cursor };
        if !entry.ifa_addr.is_null() {
            let family = unsafe { (*entry.ifa_addr).sa_family } as i32;
            if family == libc::AF_INET {
                let inet = unsafe { &*(entry.ifa_addr as *const libc::sockaddr_in) };
                let octets = inet.sin_addr.s_addr.to_ne_bytes();
                found.push(IpAddr::V4(Ipv4Addr::new(octets[0], octets[1], octets[2], octets[3])));
            } else if family == libc::AF_INET6 {
                let inet = unsafe { &*(entry.ifa_addr as *const libc::sockaddr_in6) };
                found.push(IpAddr::V6(Ipv6Addr::from(inet.sin6_addr.s6_addr)));
            }
        }
        cursor = entry.ifa_next;
    }
    found.sort();
    found.dedup();
    found
}

fn load_material(store: &Path, names: &[String], search: &[PathBuf]) -> Result<Material, String> {
    if let Some(found) = find_existing(search) {
        return Ok(found);
    }
    let recorded = read_names(&store.join("names.txt"));
    if recorded.as_deref() == Some(names) {
        if let Some(material) = read_store(store) {
            return Ok(material);
        }
    }
    if store.join("ca.pem").is_file() && store.join("ca.key").is_file() {
        if let Some(material) = reissue_leaf(store, names) {
            return Ok(material);
        }
    }
    create_store(store, names)
}

fn find_existing(search: &[PathBuf]) -> Option<Material> {
    for root in search {
        let mut files = Vec::new();
        let mut budget = 400u32;
        walk(root, 6, &mut budget, &mut files);
        let mut ca: Option<PathBuf> = None;
        let mut leaves: Vec<PathBuf> = Vec::new();
        for path in &files {
            let Some(kind) = inspect_cert(path) else { continue };
            if kind.is_ca && kind.cn == CA_CN {
                ca.get_or_insert_with(|| path.clone());
            } else if !kind.is_ca && kind.issuer == CA_CN {
                leaves.push(path.clone());
            }
        }
        let Some(ca_path) = ca else { continue };
        let Some(ca_pem) = fs::read_to_string(&ca_path).ok().and_then(|text| certificate_blocks(&text)) else {
            continue;
        };
        for leaf_path in leaves {
            let Some(leaf_pem) = fs::read_to_string(&leaf_path).ok().and_then(|text| certificate_blocks(&text)) else {
                continue;
            };
            for key_path in key_candidates(&leaf_path) {
                let Some(key_pem) = fs::read_to_string(&key_path).ok() else { continue };
                if !key_pem.contains("PRIVATE KEY") {
                    continue;
                }
                if server_config(&leaf_pem, &key_pem, &ca_pem).is_ok() {
                    return Some(Material { ca_pem, leaf_pem, key_pem, reused: true });
                }
            }
        }
    }
    None
}

struct CertKind {
    is_ca: bool,
    cn: String,
    issuer: String,
}

fn inspect_cert(path: &Path) -> Option<CertKind> {
    let name = path.file_name()?.to_str()?;
    let lower = name.to_ascii_lowercase();
    if !lower.ends_with(".crt") && !lower.ends_with(".pem") && !lower.ends_with(".cer") {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let (_, pem) = x509_parser::pem::parse_x509_pem(&bytes).ok()?;
    if pem.label != "CERTIFICATE" {
        return None;
    }
    let cert = pem.parse_x509().ok()?;
    Some(CertKind {
        is_ca: cert.is_ca(),
        cn: common_name(cert.subject()).unwrap_or_default(),
        issuer: common_name(cert.issuer()).unwrap_or_default(),
    })
}

fn common_name(name: &X509Name<'_>) -> Option<String> {
    name.iter_common_name().next().and_then(|cn| cn.as_str().ok()).map(str::to_string)
}

fn key_candidates(cert: &Path) -> Vec<PathBuf> {
    let Some(dir) = cert.parent() else { return Vec::new() };
    let stem = cert.file_stem().and_then(|stem| stem.to_str()).unwrap_or("leaf");
    [format!("{stem}.key"), "leaf.key".into(), "root.key".into(), "ca.key".into(), "key.pem".into()]
        .into_iter()
        .map(|name| dir.join(name))
        .filter(|path| path != cert)
        .collect()
}

fn walk(dir: &Path, depth: u8, budget: &mut u32, out: &mut Vec<PathBuf>) {
    if depth == 0 || *budget == 0 || !dir.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        if *budget == 0 {
            return;
        }
        *budget = budget.saturating_sub(1);
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_symlink() {
            continue;
        }
        let path = entry.path();
        if kind.is_dir() {
            let skipped = path.file_name().and_then(|name| name.to_str()).is_some_and(|name| {
                matches!(name, "TeslaCam" | "snapshots" | "lost+found")
            });
            if !skipped {
                walk(&path, depth - 1, budget, out);
            }
        } else if kind.is_file() {
            out.push(path);
        }
    }
}

fn read_store(store: &Path) -> Option<Material> {
    let ca_pem = certificate_blocks(&fs::read_to_string(store.join("ca.pem")).ok()?)?;
    let leaf_pem = certificate_blocks(&fs::read_to_string(store.join("leaf.pem")).ok()?)?;
    let key_pem = fs::read_to_string(store.join("leaf.key")).ok()?;
    server_config(&leaf_pem, &key_pem, &ca_pem).ok()?;
    Some(Material { ca_pem, leaf_pem, key_pem, reused: false })
}

fn reissue_leaf(store: &Path, names: &[String]) -> Option<Material> {
    let ca_pem = fs::read_to_string(store.join("ca.pem")).ok()?;
    let ca_key_pem = fs::read_to_string(store.join("ca.key")).ok()?;
    let ca_params = CertificateParams::from_ca_cert_pem(&ca_pem).ok()?;
    let ca_key = KeyPair::from_pem(&ca_key_pem).ok()?;
    let issuer = ca_params.self_signed(&ca_key).ok()?;
    let leaf_key = KeyPair::generate().ok()?;
    let leaf = leaf_params(names).ok()?.signed_by(&leaf_key, &issuer, &ca_key).ok()?;
    let leaf_pem = leaf.pem();
    let key_pem = leaf_key.serialize_pem();
    write_store_leaf(store, &leaf_pem, &key_pem, names).ok()?;
    let ca_public = certificate_blocks(&ca_pem)?;
    Some(Material { ca_pem: ca_public, leaf_pem, key_pem, reused: false })
}

fn create_store(store: &Path, names: &[String]) -> Result<Material, String> {
    let ca_key = KeyPair::generate().map_err(|_| REASON_CERT.to_string())?;
    let mut ca_params = CertificateParams::new(Vec::<String>::new()).map_err(|_| REASON_CERT.to_string())?;
    ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca_params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    ca_params.distinguished_name.push(DnType::CommonName, CA_CN);
    let ca = ca_params.self_signed(&ca_key).map_err(|_| REASON_CERT.to_string())?;
    let leaf_key = KeyPair::generate().map_err(|_| REASON_CERT.to_string())?;
    let leaf = leaf_params(names)
        .map_err(|_| REASON_CERT.to_string())?
        .signed_by(&leaf_key, &ca, &ca_key)
        .map_err(|_| REASON_CERT.to_string())?;
    let ca_pem = ca.pem();
    let ca_key_pem = ca_key.serialize_pem();
    let leaf_pem = leaf.pem();
    let key_pem = leaf_key.serialize_pem();
    write_new_store(store, &ca_pem, &ca_key_pem, &leaf_pem, &key_pem, names)?;
    Ok(Material {
        ca_pem: certificate_blocks(&ca_pem).ok_or_else(|| REASON_CERT.to_string())?,
        leaf_pem,
        key_pem,
        reused: false,
    })
}

fn leaf_params(names: &[String]) -> Result<CertificateParams, rcgen::Error> {
    let mut params = CertificateParams::new(names.to_vec())?;
    let cn = names.iter().find(|name| name.eq_ignore_ascii_case("sentrymode.local")).map(String::as_str).unwrap_or("sentrymode.local");
    params.distinguished_name.push(DnType::CommonName, cn);
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature, KeyUsagePurpose::KeyEncipherment];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    params.use_authority_key_identifier_extension = true;
    Ok(params)
}

fn write_new_store(store: &Path, ca_pem: &str, ca_key: &str, leaf_pem: &str, leaf_key: &str, names: &[String]) -> Result<(), String> {
    fs::create_dir_all(store).map_err(|_| REASON_CERT.to_string())?;
    write_public(&store.join("ca.pem"), ca_pem)?;
    write_secret(&store.join("ca.key"), ca_key)?;
    write_store_leaf(store, leaf_pem, leaf_key, names)
}

fn write_store_leaf(store: &Path, leaf_pem: &str, leaf_key: &str, names: &[String]) -> Result<(), String> {
    fs::create_dir_all(store).map_err(|_| REASON_CERT.to_string())?;
    write_public(&store.join("leaf.pem"), leaf_pem)?;
    write_secret(&store.join("leaf.key"), leaf_key)?;
    write_public(&store.join("names.txt"), &names.join("\n"))?;
    Ok(())
}

fn write_public(path: &Path, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|_| REASON_CERT.to_string())
}

fn write_secret(path: &Path, text: &str) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .map_err(|_| REASON_CERT.to_string())?;
        file.write_all(text.as_bytes()).map_err(|_| REASON_CERT.to_string())?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        fs::write(path, text).map_err(|_| REASON_CERT.to_string())
    }
}

fn read_names(path: &Path) -> Option<Vec<String>> {
    let text = fs::read_to_string(path).ok()?;
    let mut names: Vec<String> = text.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_string).collect();
    names.sort();
    names.dedup();
    Some(names)
}

fn certificate_blocks(text: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    let begin = "-----BEGIN CERTIFICATE-----";
    let end_mark = "-----END CERTIFICATE-----";
    while let Some(start) = rest.find(begin) {
        let after = &rest[start..];
        let end = after.find(end_mark)? + end_mark.len();
        out.push_str(&after[..end]);
        out.push('\n');
        rest = &after[end..];
    }
    if out.contains("PRIVATE KEY") || out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn server_config(leaf_pem: &str, key_pem: &str, ca_pem: &str) -> Result<std::sync::Arc<rustls::ServerConfig>, String> {
    sentryusb_tls::ensure_provider();
    let chain = if leaf_pem.contains("END CERTIFICATE") && ca_pem != leaf_pem {
        format!("{leaf_pem}\n{ca_pem}")
    } else {
        leaf_pem.to_string()
    };
    let mut reader = Cursor::new(chain.into_bytes());
    let certs = rustls_pemfile::certs(&mut reader).collect::<Result<Vec<CertificateDer<'static>>, _>>().map_err(|_| "certificate".to_string())?;
    if certs.is_empty() {
        return Err("certificate".into());
    }
    let mut reader = Cursor::new(key_pem.as_bytes());
    let key: PrivateKeyDer<'static> = rustls_pemfile::private_key(&mut reader).map_err(|_| "key".to_string())?.ok_or_else(|| "key".to_string())?;
    let mut config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|_| "certificate and key do not match".to_string())?;
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok(std::sync::Arc::new(config))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_setting_is_on_and_an_explicit_off_is_off() {
        assert!(enabled_value(None));
        assert!(enabled_value(Some("")));
        assert!(enabled_value(Some("true")));
        assert!(!enabled_value(Some("false")));
        assert!(!enabled_value(Some("off")));
        assert!(!enabled_value(Some("0")));
    }

    #[test]
    fn names_are_hostnames_until_an_address_is_supplied() {
        let names = desired_names("camhost", &[]);
        assert!(names.contains(&"camhost".to_string()));
        assert!(names.contains(&"camhost.local".to_string()));
        assert!(names.contains(&"sentrymode.local".to_string()));
        assert!(names.contains(&"SentryMode".to_string()));
        assert!(names.iter().all(|name| name.parse::<IpAddr>().is_err()));
    }

    #[test]
    fn the_downloadable_certificate_drops_a_private_key() {
        let mixed = "-----BEGIN PRIVATE KEY-----\nSECRET\n-----END PRIVATE KEY-----\n-----BEGIN CERTIFICATE-----\nQUJD\n-----END CERTIFICATE-----\n";
        let public = certificate_blocks(mixed).unwrap();
        assert!(!public.contains("PRIVATE"));
        assert!(public.contains("BEGIN CERTIFICATE"));
    }

    #[test]
    fn a_new_store_serves_http2_and_reissue_keeps_the_ca_key() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("store");
        let names = desired_names("camhost", &[]);
        let created = load_material(&store, &names, &[]).unwrap();
        assert!(!created.reused);
        assert!(!created.ca_pem.contains("PRIVATE"));
        let config = server_config(&created.leaf_pem, &created.key_pem, &created.ca_pem).unwrap();
        assert_eq!(config.alpn_protocols[0], b"h2");
        let ca_key = fs::read(store.join("ca.key")).unwrap();
        let renamed = desired_names("otherhost", &[]);
        let again = load_material(&store, &renamed, &[]).unwrap();
        assert_eq!(fs::read(store.join("ca.key")).unwrap(), ca_key);
        assert_ne!(again.leaf_pem, created.leaf_pem);
        assert!(again.ca_pem.contains("BEGIN CERTIFICATE"));
    }

    #[test]
    fn an_existing_local_ca_is_reused_and_not_rewritten() {
        let dir = tempfile::tempdir().unwrap();
        let made = dir.path().join("made");
        let names = desired_names("camhost", &[]);
        let created = load_material(&made, &names, &[]).unwrap();
        let external = dir.path().join("proxy");
        fs::create_dir_all(&external).unwrap();
        fs::write(external.join("root.crt"), &created.ca_pem).unwrap();
        fs::write(external.join("root.key"), fs::read(made.join("ca.key")).unwrap()).unwrap();
        fs::write(external.join("leaf.crt"), &created.leaf_pem).unwrap();
        fs::write(external.join("leaf.key"), &created.key_pem).unwrap();
        let leaf_before = fs::read(external.join("leaf.crt")).unwrap();
        let empty = dir.path().join("empty");
        let found = load_material(&empty, &names, &[external.clone()]).unwrap();
        assert!(found.reused);
        assert_eq!(fs::read(external.join("leaf.crt")).unwrap(), leaf_before);
        assert!(!empty.join("ca.key").exists());
        assert!(!found.ca_pem.contains("PRIVATE"));
    }
}
