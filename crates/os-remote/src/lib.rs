// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQUILA Remote: an embedded local-network control server for a running Studio session.
//!
//! Security: explicit activation, chosen local interface, short-lived single-use pairing code with a global wrong-code
//! penalty and desktop confirmation for every new device, per-device sessions with expiry and revocation, Host and
//! Origin validation against localhost and local interface addresses only, per-connection workers with limits on
//! connections, request size and total time, OS random tokens, rate limiting, a strict command allowlist, per-command
//! permissions and replay protection. All networking runs on its own threads; the audio thread never touches it.

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub mod assets;
pub mod qr;

/// Commands a paired device may send. Anything else is rejected before reaching the application.
pub const COMMANDS: &[&str] = &[
    "live.setlist_next", "live.setlist_prev", "live.play", "live.stop", "live.mic_level",
    "live.mic_mute", "live.mute_all", "live.effect_bypass", "live.pad", "live.release",
    "live.record_start", "live.record_stop", "live.lyrics",
    "play", "pause", "stop", "record", "to_start", "prev_marker", "next_marker", "loop", "count_in", "metronome",
    "set_bpm", "record.arm", "record.monitor", "record.precount", "record.punch_in", "record.punch_out", "record.keep",
    "record.undo_take", "record.again", "mixer.volume", "mixer.pan", "mixer.mute", "mixer.solo", "mixer.arm",
    "mixer.master", "vocal.tune", "vocal.key", "vocal.scale", "vocal.retune", "vocal.humanize", "vocal.reverb",
    "vocal.delay", "vocal.compress", "vocal.denoise", "lyrics.size", "select_track",
];

/// Destructive or state-ending commands that must carry a fresh id (replay protection applies to all commands anyway).
pub const DESTRUCTIVE: &[&str] = &["record.undo_take", "record.again", "record.keep", "stop"];

/// Permissions a new device gets without the owner doing anything: transport control, lyrics and hearing the mix only.
pub const DEFAULT_PERMISSIONS: &[&str] = &["transport", "lyrics", "listen"];
/// Session-scoped, desktop-only grants. A normal transport grant never operates the stage.
pub const LIVE_PERMISSIONS: &[&str] = &["live.lyrics", "live.setlist", "live.playback", "live.levels", "live.mute", "live.effects", "live.pads", "live.recording"];
pub const ALL_PERMISSIONS: &[&str] = &["transport", "record", "mixer", "vocals", "lyrics", "listen"];

pub const SESSION_TTL: Duration = Duration::from_secs(8 * 3600);
pub const PAIR_TTL: Duration = Duration::from_secs(300);
pub const RATE_LIMIT: usize = 30;
pub const RATE_WINDOW: Duration = Duration::from_secs(1);
pub const WRONG_BEFORE_ROTATE: u32 = 5;
pub const MAX_CONNECTIONS: usize = 32;
pub const MAX_REQUEST_BYTES: usize = 64 * 1024;
pub const MAX_BODY_BYTES: usize = 16 * 1024;

#[cfg(test)]
const REQUEST_TIME_LIMIT: Duration = Duration::from_millis(500);
#[cfg(not(test))]
const REQUEST_TIME_LIMIT: Duration = Duration::from_secs(5);

/// Devices that may be a loudspeaker at the same time; each has a connection of its own for as long as it listens.
pub const MAX_LISTENERS: usize = 4;
/// How often a listener gets what was played since the last time.
const LISTEN_PACE: Duration = Duration::from_millis(20);

/// Where the mix is read from, on the listener's own thread. It is told how many frames were read so far (0 at first), puts
/// the stereo frames that were played since then into the vector, and returns how many there are now and their rate.
pub type Source = Arc<dyn Fn(u64, &mut Vec<f32>) -> (u64, u32) + Send + Sync>;

/// A validated command from a paired device. The application drains these on its own thread.
#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub id: String,
    pub cmd: String,
    pub track: Option<u16>,
    pub value: Option<f64>,
    pub text: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Device {
    pub name: String,
    pub token: String,
    pub connected_at: Instant,
    pub last_seen: Instant,
    pub expires: Instant,
    pub permissions: Vec<String>,
}

/// A device waiting for the owner to confirm it on the desktop.
#[derive(Debug, Clone)]
pub struct PendingDevice {
    pub id: String,
    pub name: String,
    pub since: Instant,
}

struct Pending {
    id: String,
    name: String,
    expires: Instant,
    token: Option<String>,
    denied: bool,
    delivered: bool,
}

struct Session {
    device: Device,
    recent: HashMap<String, Instant>,
    window_at: Instant,
    window_count: usize,
}

struct Inner {
    pair_code: String,
    pair_until: Instant,
    pair_failures: u32,
    pair_rotations: u32,
    pair_wait_until: Instant,
    pending: Vec<Pending>,
    sessions: Vec<Session>,
    live: bool,
    commands: VecDeque<(String, Command)>,
    state: String,
    stop: AtomicBool,
    port: u16,
    bind_host: String,
    local_ips: Vec<IpAddr>,
    last_error: Option<String>,
    source: Option<Source>,
    listeners: usize,
}

/// A running Remote server. Dropping it stops the listener thread.
pub struct RemoteServer {
    inner: Arc<Mutex<Inner>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for RemoteServer {
    fn drop(&mut self) {
        if let Ok(inner) = self.inner.lock() {
            inner.stop.store(true, Ordering::SeqCst);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// OS cryptographically secure random bytes. There is no time fallback: without the OS source, no code or token is made.
fn random_hex(bytes: usize) -> Result<String, String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).map_err(|e| format!("system random source failed: {e}"))?;
    let mut out = String::with_capacity(bytes * 2);
    for b in buf {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    Ok(out)
}

fn fresh_code() -> Result<String, String> {
    let hex = random_hex(4)?;
    let n = u64::from_str_radix(&hex, 16).unwrap_or(0) % 1_000_000;
    Ok(format!("{n:06}"))
}

/// The addresses of this computer's own interfaces plus loopback. Used for Host validation.
fn local_addresses() -> Vec<IpAddr> {
    let mut out = vec![IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)];
    #[cfg(unix)]
    unsafe {
        let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifap) == 0 {
            let mut cur = ifap;
            while !cur.is_null() {
                let ifa = &*cur;
                if !ifa.ifa_addr.is_null() {
                    let family = i32::from((*ifa.ifa_addr).sa_family);
                    if family == libc::AF_INET {
                        let sin = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                        out.push(IpAddr::V4(Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr))));
                    } else if family == libc::AF_INET6 {
                        let sin6 = &*(ifa.ifa_addr as *const libc::sockaddr_in6);
                        out.push(IpAddr::V6(Ipv6Addr::from(sin6.sin6_addr.s6_addr)));
                    }
                }
                cur = ifa.ifa_next;
            }
            libc::freeifaddrs(ifap);
        }
    }
    // Also ask the routing table where a few typical destinations leave from; harmless when offline.
    for target in ["10.255.255.255:9", "192.168.0.1:9", "172.16.0.1:9", "1.1.1.1:80"] {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect(target).is_ok() {
                if let Ok(addr) = sock.local_addr() {
                    out.push(addr.ip());
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Starts the server on `host:port` (`port` 0 picks a free port). Fails if the OS random source is missing.
pub fn start(host: &str, port: u16) -> Result<RemoteServer, String> {
    let code = fresh_code().map_err(|e| format!("remote cannot start without a secure random source: {e}"))?;
    let local_ips = local_addresses();
    let addr = format!("{host}:{port}");
    let listener = TcpListener::bind(&addr).map_err(|e| format!("{addr}: {e}"))?;
    let local = listener.local_addr().map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let now = Instant::now();
    let inner = Arc::new(Mutex::new(Inner {
        pair_code: code,
        pair_until: now + PAIR_TTL,
        pair_failures: 0,
        pair_rotations: 0,
        pair_wait_until: now,
        pending: Vec::new(),
        sessions: Vec::new(),
        live: false,
        commands: VecDeque::new(),
        state: "{}".into(),
        stop: AtomicBool::new(false),
        port: local.port(),
        bind_host: host.rsplit(':').next().unwrap_or(host).trim_matches(['[', ']']).to_owned(),
        local_ips,
        last_error: None,
        source: None,
        listeners: 0,
    }));
    let worker = inner.clone();
    let thread = std::thread::Builder::new()
        .name("aquila-remote".into())
        .spawn(move || accept_loop(listener, worker))
        .map_err(|e| e.to_string())?;
    Ok(RemoteServer { inner, thread: Some(thread) })
}

struct SlotGuard(Arc<AtomicUsize>);
impl Drop for SlotGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn reserve_slot(active: &AtomicUsize) -> bool {
    active
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| (n < MAX_CONNECTIONS).then_some(n + 1))
        .is_ok()
}

fn accept_loop(listener: TcpListener, inner: Arc<Mutex<Inner>>) {
    let active = Arc::new(AtomicUsize::new(0));
    while !inner.lock().map(|i| i.stop.load(Ordering::SeqCst)).unwrap_or(true) {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = stream.set_nonblocking(false);
                if !reserve_slot(&active) {
                    drop(stream);
                    continue;
                }
                let guard = SlotGuard(active.clone());
                let worker = inner.clone();
                let _ = std::thread::Builder::new().name("aquila-remote-conn".into()).spawn(move || {
                    let _guard = guard;
                    let _ = handle(stream, &worker);
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(15)),
            Err(_) => std::thread::sleep(Duration::from_millis(30)),
        }
    }
}

struct Request {
    method: String,
    path: String,
    query: HashMap<String, String>,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn parse_request(raw: &[u8]) -> Option<Request> {
    let head_end = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&raw[..head_end]).ok()?;
    let mut lines = head.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_ascii_uppercase();
    let target = parts.next()?;
    let (path, query_raw) = target.split_once('?').unwrap_or((target, ""));
    let mut query = HashMap::new();
    for pair in query_raw.split('&').filter(|s| !s.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        query.insert(k.to_owned(), v.to_owned());
    }
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }
    let body = raw[head_end + 4..].to_vec();
    Some(Request { method, path: path.to_owned(), query, headers, body })
}

fn response(status: &str, content_type: &str, body: &[u8], extra: &[(&str, &str)]) -> Vec<u8> {
    let mut out = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra {
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str("\r\n");
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

fn json_response(status: &str, value: serde_json::Value) -> Vec<u8> {
    response(status, "application/json; charset=utf-8", value.to_string().as_bytes(), &[])
}

/// Splits a Host header into its host name/IP and port. IPv6 literals must be bracketed.
fn split_host_port(host: &str) -> Option<(String, u16)> {
    if let Some(rest) = host.strip_prefix('[') {
        let end = rest.find(']')?;
        let name = &rest[..end];
        let port = rest[end + 1..].strip_prefix(':')?.parse::<u16>().ok()?;
        return Some((name.to_owned(), port));
    }
    let (name, port) = host.rsplit_once(':')?;
    if name.contains(':') {
        return None;
    }
    Some((name.to_owned(), port.parse::<u16>().ok()?))
}

fn authorize_host(req: &Request, inner: &Inner) -> bool {
    let Some(host) = req.headers.get("host") else { return false };
    let Some((name, port)) = split_host_port(host.trim()) else { return false };
    if port != inner.port {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    let allowed = if lower == "localhost" {
        true
    } else if let Ok(ip) = name.parse::<IpAddr>() {
        ip.is_loopback() || inner.local_ips.contains(&ip) || inner.bind_host.parse::<IpAddr>().is_ok_and(|b| b == ip)
    } else {
        false
    };
    if !allowed {
        return false;
    }
    if let Some(origin) = req.headers.get("origin") {
        if origin != &format!("http://{host}") {
            return false;
        }
    }
    true
}

fn find_session<'a>(inner: &'a mut Inner, req: &Request) -> Option<&'a mut Session> {
    let auth = req.headers.get("authorization")?;
    let token = auth.strip_prefix("Bearer ").or_else(|| auth.strip_prefix("bearer "))?;
    let now = Instant::now();
    inner.sessions.retain(|s| s.device.expires > now);
    inner.sessions.iter_mut().find(|s| s.device.token == token)
}

/// The permission needed for a command; `None` means the command is not in the allowlist.
pub fn required_permission(cmd: &str) -> Option<&'static str> {
    if !COMMANDS.contains(&cmd) {
        return None;
    }
    if cmd.starts_with("live.") {
        return match cmd {
            "live.lyrics" => Some("live.lyrics"),
            "live.setlist_next" | "live.setlist_prev" => Some("live.setlist"),
            "live.play" | "live.stop" => Some("live.playback"),
            "live.mic_level" => Some("live.levels"),
            "live.mic_mute" | "live.mute_all" => Some("live.mute"),
            "live.effect_bypass" => Some("live.effects"),
            "live.pad" | "live.release" => Some("live.pads"),
            "live.record_start" | "live.record_stop" => Some("live.recording"),
            _ => None,
        };
    }
    Some(if cmd.starts_with("record") {
        "record"
    } else if cmd.starts_with("mixer.") {
        "mixer"
    } else if cmd.starts_with("vocal.") {
        "vocals"
    } else if cmd == "lyrics.size" {
        "lyrics"
    } else {
        "transport"
    })
}

fn cleanup_pending(inner: &mut Inner, now: Instant) {
    inner.pending.retain(|p| p.expires > now);
}

fn execute(req: &Request, inner: &mut Inner) -> Vec<u8> {
    if !authorize_host(req, inner) {
        return json_response("403 Forbidden", serde_json::json!({"error": "host or origin not allowed"}));
    }
    if req.method == "OPTIONS" {
        return response("204 No Content", "text/plain", &[], &[]);
    }
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => {
            response("200 OK", "text/html; charset=utf-8", assets::INDEX.as_bytes(), &[("X-Frame-Options", "DENY")])
        }
        ("GET", "/app.js") => response("200 OK", "application/javascript; charset=utf-8", assets::APP_JS.as_bytes(), &[]),
        ("GET", "/app.css") => response("200 OK", "text/css; charset=utf-8", assets::APP_CSS.as_bytes(), &[]),
        ("POST", "/api/pair") => {
            let Ok(v) = serde_json::from_slice::<serde_json::Value>(&req.body) else {
                return json_response("400 Bad Request", serde_json::json!({"error": "bad json"}));
            };
            let code = v["code"].as_str().unwrap_or("").trim();
            let device = v["device"].as_str().unwrap_or("Device").trim().chars().take(48).collect::<String>();
            let now = Instant::now();
            if now < inner.pair_wait_until {
                let wait = inner.pair_wait_until.saturating_duration_since(now).as_secs().max(1);
                return json_response("429 Too Many Requests", serde_json::json!({"error": "too many wrong codes; try again later", "retry_after": wait}));
            }
            if code.is_empty() || now > inner.pair_until || !constant_time_eq(code.as_bytes(), inner.pair_code.as_bytes()) {
                inner.pair_failures = inner.pair_failures.saturating_add(1);
                if inner.pair_failures % WRONG_BEFORE_ROTATE == 0 {
                    let Ok(new_code) = fresh_code() else {
                        return json_response("500 Internal Server Error", serde_json::json!({"error": "random source unavailable"}));
                    };
                    inner.pair_code = new_code;
                    inner.pair_until = now + PAIR_TTL;
                    inner.pair_rotations = inner.pair_rotations.saturating_add(1);
                    let shift = (inner.pair_rotations - 1).min(4);
                    let wait = 30u64.saturating_mul(1u64 << shift).min(300);
                    inner.pair_wait_until = now + Duration::from_secs(wait);
                }
                return json_response("401 Unauthorized", serde_json::json!({"error": "pairing code not valid", "wrong": inner.pair_failures}));
            }
            // Single use: rotate the code at once and queue this device for desktop confirmation.
            let Ok(new_code) = fresh_code() else {
                return json_response("500 Internal Server Error", serde_json::json!({"error": "random source unavailable"}));
            };
            let Ok(request_id) = random_hex(16) else {
                return json_response("500 Internal Server Error", serde_json::json!({"error": "random source unavailable"}));
            };
            inner.pair_code = new_code;
            inner.pair_until = now + PAIR_TTL;
            inner.pair_failures = 0;
            inner.pair_rotations = 0;
            inner.pair_wait_until = now;
            cleanup_pending(inner, now);
            inner.pending.push(Pending {
                id: request_id.clone(),
                name: if device.is_empty() { "Device".into() } else { device },
                expires: now + PAIR_TTL,
                token: None,
                denied: false,
                delivered: false,
            });
            json_response("202 Accepted", serde_json::json!({"status": "pending", "request": request_id, "ttl": PAIR_TTL.as_secs()}))
        }
        ("GET", "/api/pair/status") => {
            let Some(id) = req.query.get("id").map(String::as_str) else {
                return json_response("400 Bad Request", serde_json::json!({"error": "missing request id"}));
            };
            let now = Instant::now();
            cleanup_pending(inner, now);
            let Some(p) = inner.pending.iter_mut().find(|p| p.id == id) else {
                return json_response("404 Not Found", serde_json::json!({"error": "pair request not found"}));
            };
            if p.denied {
                return json_response("403 Forbidden", serde_json::json!({"error": "device was not allowed"}));
            }
            if let Some(token) = p.token.take() {
                p.delivered = true;
                inner.pending.retain(|x| x.id != id);
                return json_response("200 OK", serde_json::json!({"token": token, "ttl": SESSION_TTL.as_secs()}));
            }
            json_response("202 Accepted", serde_json::json!({"status": "pending"}))
        }
        ("GET", "/api/state") => {
            let has_source = inner.source.is_some();
            let Some(s) = find_session(inner, req) else {
                return json_response("401 Unauthorized", serde_json::json!({"error": "pair first"}));
            };
            let now = Instant::now();
            if !rate_ok(s, now) {
                return json_response("429 Too Many Requests", serde_json::json!({"error": "slow down"}));
            }
            s.device.last_seen = now;
            let permissions = s.device.permissions.clone();
            let mut state: serde_json::Value = serde_json::from_str(&inner.state).unwrap_or_else(|_| serde_json::json!({}));
            if state.is_object() {
                state["can_listen"] = serde_json::json!(has_source && permissions.iter().any(|p| p == "listen"));
                let lyric_perm = if inner.live { "live.lyrics" } else { "lyrics" };
                if !permissions.iter().any(|p| p == lyric_perm) {
                    state["lyrics"] = serde_json::json!([]);
                    state["lyric_line"] = serde_json::Value::Null;
                }
                if inner.live {
                    state["live_permissions"] = serde_json::json!(permissions);
                }
            }
            json_response("200 OK", state)
        }
        ("POST", "/api/command") => {
            if find_session(inner, req).is_none() {
                return json_response("401 Unauthorized", serde_json::json!({"error": "pair first"}));
            }
            let Ok(v) = serde_json::from_slice::<serde_json::Value>(&req.body) else {
                return json_response("400 Bad Request", serde_json::json!({"error": "bad json"}));
            };
            let cmd = v["cmd"].as_str().unwrap_or("").to_owned();
            let id = v["id"].as_str().unwrap_or("").chars().take(64).collect::<String>();
            let track = v["track"].as_u64().and_then(|n| u16::try_from(n).ok());
            let value = v["value"].as_f64().or_else(|| v["value"].as_u64().map(|n| n as f64));
            let text = v["text"].as_str().map(|s| s.chars().take(400).collect::<String>());
            let Some(permission) = required_permission(&cmd) else {
                return json_response("403 Forbidden", serde_json::json!({"error": "command not allowed"}));
            };
            if inner.live != cmd.starts_with("live.") {
                return json_response("403 Forbidden", serde_json::json!({"error":"inactive control surface"}));
            }
            if id.is_empty() {
                return json_response("400 Bad Request", serde_json::json!({"error": "missing command id"}));
            }
            let Some(s) = find_session(inner, req) else {
                return json_response("401 Unauthorized", serde_json::json!({"error": "pair first"}));
            };
            if !s.device.permissions.iter().any(|p| p == permission) {
                return json_response("403 Forbidden", serde_json::json!({"error": "permission not granted", "permission": permission}));
            }
            let now = Instant::now();
            if !rate_ok(s, now) {
                return json_response("429 Too Many Requests", serde_json::json!({"error": "slow down"}));
            }
            // Replay protection: a command id is accepted once per session.
            s.recent.retain(|_, at| now.duration_since(*at) < Duration::from_secs(300));
            if s.recent.contains_key(&id) || s.recent.len() > 512 {
                return json_response("409 Conflict", serde_json::json!({"error": "command already received"}));
            }
            s.recent.insert(id.clone(), now);
            s.device.last_seen = now;
            let owner = s.device.token.clone();
            inner.commands.push_back((owner, Command { id, cmd: cmd.clone(), track, value, text }));
            json_response("200 OK", serde_json::json!({"ok": true, "cmd": cmd}))
        }
        ("POST", "/api/disconnect") => {
            let Some(s) = find_session(inner, req) else {
                return json_response("401 Unauthorized", serde_json::json!({"error": "pair first"}));
            };
            let token = s.device.token.clone();
            inner.sessions.retain(|x| x.device.token != token);
            json_response("200 OK", serde_json::json!({"ok": true}))
        }
        ("GET", "/api/qr") => json_response("404 Not Found", serde_json::json!({"error": "qr is drawn in the desktop panel"})),
        _ => json_response("404 Not Found", serde_json::json!({"error": "not found"})),
    }
}

fn rate_ok(s: &mut Session, now: Instant) -> bool {
    if now.duration_since(s.window_at) >= RATE_WINDOW {
        s.window_at = now;
        s.window_count = 0;
    }
    s.window_count += 1;
    s.window_count <= RATE_LIMIT
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    diff == 0
}

/// A listener leaves its place when its connection ends, however it ends.
struct Seat(Arc<Mutex<Inner>>);
impl Drop for Seat {
    fn drop(&mut self) {
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        inner.listeners = inner.listeners.saturating_sub(1);
    }
}

/// Takes a seat for the device that asks, or says why there is none.
fn seat(req: &Request, inner: &Arc<Mutex<Inner>>) -> Result<(Source, String, Seat), Vec<u8>> {
    let refuse = |status: &str, why: &str| Err(json_response(status, serde_json::json!({"error": why})));
    let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
    if !authorize_host(req, &guard) { return refuse("403 Forbidden", "host or origin not allowed"); }
    let Some(session) = find_session(&mut guard, req) else { return refuse("401 Unauthorized", "pair first") };
    if !session.device.permissions.iter().any(|p| p == "listen") { return refuse("403 Forbidden", "this device may not listen"); }
    let token = session.device.token.clone();
    let Some(source) = guard.source.clone() else { return refuse("503 Service Unavailable", "a microphone is open on the computer: this device stays silent") };
    if guard.listeners >= MAX_LISTENERS { return refuse("503 Service Unavailable", "too many devices are listening"); }
    guard.listeners += 1;
    Ok((source, token, Seat(inner.clone())))
}

/// The mix as it is played: 16 bits, two sides, one chunk after the other until somebody has enough of it, the device loses its
/// permission or the sound changes its rate (then the page asks again).
fn listen(stream: &mut TcpStream, req: &Request, inner: &Arc<Mutex<Inner>>) -> std::io::Result<()> {
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let (source, token, _seat) = match seat(req, inner) { Ok(seat) => seat, Err(refusal) => return stream.write_all(&refusal) };
    let mut frames = Vec::new();
    let (mut at, rate) = source(0, &mut frames);
    write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nX-Rate: {rate}\r\nCache-Control: no-store\r\nConnection: close\r\nTransfer-Encoding: chunked\r\n\r\n")?;
    let (mut chunk, mut quiet) = (Vec::new(), 0u32);
    loop {
        std::thread::sleep(LISTEN_PACE);
        {
            let (mut guard, now) = (inner.lock().unwrap_or_else(|e| e.into_inner()), Instant::now());
            if guard.stop.load(Ordering::SeqCst) || guard.source.is_none() { break; }
            let Some(session) = guard.sessions.iter_mut().find(|s| s.device.token == token && s.device.expires > now) else { break };
            if !session.device.permissions.iter().any(|p| p == "listen") { break; }
            session.device.last_seen = now;
        }
        frames.clear();
        let (to, now) = source(at, &mut frames);
        if now != rate { break; }
        at = to;
        // Nothing is played: a moment of silence once in a second tells whether anybody is still there.
        quiet = if frames.is_empty() { quiet + 1 } else { 0 };
        if quiet > 50 { (quiet, frames) = (0, vec![0.0; 2]); }
        if frames.is_empty() { continue; }
        chunk.clear();
        write!(chunk, "{:x}\r\n", frames.len() * 2)?;
        for v in &frames { chunk.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32_767.0) as i16).to_le_bytes()); }
        chunk.extend_from_slice(b"\r\n");
        stream.write_all(&chunk)?;
    }
    stream.write_all(b"0\r\n\r\n")?;
    stream.flush()
}

fn handle(mut stream: TcpStream, inner: &Arc<Mutex<Inner>>) -> std::io::Result<()> {
    let deadline = Instant::now() + REQUEST_TIME_LIMIT;
    let mut raw = Vec::with_capacity(2048);
    let mut buf = [0u8; 4096];
    let mut header_end = None;
    let mut content_len = 0usize;
    let mut timed_out = false;
    let mut too_large = false;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            timed_out = true;
            break;
        }
        let step = remaining.min(Duration::from_millis(100));
        let _ = stream.set_read_timeout(Some(step));
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&buf[..n]);
                if raw.len() > MAX_REQUEST_BYTES {
                    too_large = true;
                    break;
                }
                if header_end.is_none() {
                    header_end = raw.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
                    if let Some(end) = header_end {
                        let head = String::from_utf8_lossy(&raw[..end]).to_ascii_lowercase();
                        if let Some(pos) = head.find("content-length:") {
                            content_len = head[pos + 15..].split("\r\n").next().unwrap_or("").trim().parse().unwrap_or(0);
                            if content_len > MAX_BODY_BYTES {
                                too_large = true;
                                break;
                            }
                        }
                    }
                }
                if let Some(end) = header_end {
                    if raw.len() >= end + content_len {
                        break;
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => {
                if Instant::now() >= deadline {
                    timed_out = true;
                    break;
                }
            }
            Err(e) => return Err(e),
        }
    }
    let out = if too_large {
        json_response("413 Payload Too Large", serde_json::json!({"error": "request too large"}))
    } else if timed_out {
        json_response("408 Request Timeout", serde_json::json!({"error": "request took too long"}))
    } else if let Some(mut req) = parse_request(&raw) {
        if let Some(end) = header_end {
            req.body = raw[end..raw.len().min(end + content_len.max(req.body.len()))].to_vec();
        }
        if req.body.len() > MAX_BODY_BYTES {
            json_response("413 Payload Too Large", serde_json::json!({"error": "body too large"}))
        } else if (req.method.as_str(), req.path.as_str()) == ("GET", "/api/listen") {
            return listen(&mut stream, &req, inner);
        } else {
            let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
            execute(&req, &mut guard)
        }
    } else {
        response("400 Bad Request", "text/plain", b"bad request", &[])
    };
    let remaining = deadline.saturating_duration_since(Instant::now());
    let _ = stream.set_write_timeout(Some(remaining.max(Duration::from_millis(100))));
    stream.write_all(&out)?;
    stream.flush()
}

impl RemoteServer {
    /// What the paired devices hear; `None` and there is nothing to hear.
    pub fn set_source(&self, source: Option<Source>) { self.inner.lock().unwrap_or_else(|e| e.into_inner()).source = source; }

    /// How many devices are listening now.
    pub fn listeners(&self) -> usize { self.inner.lock().unwrap_or_else(|e| e.into_inner()).listeners }

    pub fn port(&self) -> u16 {
        self.inner.lock().map(|i| i.port).unwrap_or(0)
    }

    pub fn pairing_code(&self) -> String {
        self.inner.lock().map(|i| i.pair_code.clone()).unwrap_or_default()
    }

    pub fn regenerate_pairing(&self) {
        if let Ok(mut i) = self.inner.lock() {
            if let Ok(code) = fresh_code() {
                i.pair_code = code;
                i.pair_until = Instant::now() + PAIR_TTL;
                i.pair_failures = 0;
                i.pair_rotations = 0;
                i.pair_wait_until = Instant::now();
            }
        }
    }

    pub fn devices(&self) -> Vec<Device> {
        let now = Instant::now();
        let Ok(mut i) = self.inner.lock() else { return Vec::new() };
        i.sessions.retain(|s| s.device.expires > now);
        i.sessions.iter().map(|s| s.device.clone()).collect()
    }

    /// Devices that entered the correct code and wait for the owner to confirm them.
    pub fn pending_devices(&self) -> Vec<PendingDevice> {
        let now = Instant::now();
        let Ok(mut i) = self.inner.lock() else { return Vec::new() };
        cleanup_pending(&mut i, now);
        i.pending
            .iter()
            .filter(|p| !p.denied && p.token.is_none())
            .map(|p| PendingDevice { id: p.id.clone(), name: p.name.clone(), since: now })
            .collect()
    }

    /// Confirms a waiting device: creates its session with transport and lyrics only.
    pub fn confirm_device(&self, id: &str) -> Result<String, String> {
        let mut i = self.inner.lock().map_err(|e| e.to_string())?;
        let now = Instant::now();
        cleanup_pending(&mut i, now);
        let Some(idx) = i.pending.iter().position(|p| p.id == id && !p.denied) else {
            return Err("pair request not found".into());
        };
        if let Some(token) = i.pending[idx].token.clone() {
            return Ok(token);
        }
        let token = random_hex(32)?;
        let name = i.pending[idx].name.clone();
        i.pending[idx].token = Some(token.clone());
        i.pending[idx].expires = now + PAIR_TTL;
        i.sessions.push(Session {
            device: Device {
                name,
                token: token.clone(),
                connected_at: now,
                last_seen: now,
                expires: now + SESSION_TTL,
                permissions: DEFAULT_PERMISSIONS.iter().map(|p| (*p).to_string()).collect(),
            },
            recent: HashMap::new(),
            window_at: now,
            window_count: 0,
        });
        Ok(token)
    }

    pub fn deny_device(&self, id: &str) {
        if let Ok(mut i) = self.inner.lock() {
            if let Some(p) = i.pending.iter_mut().find(|p| p.id == id) {
                p.denied = true;
                p.token = None;
                p.expires = Instant::now() + Duration::from_secs(30);
            }
        }
    }

    pub fn disconnect(&self, token: &str) {
        if let Ok(mut i) = self.inner.lock() {
            i.sessions.retain(|s| s.device.token != token);
        }
    }

    pub fn revoke_all(&self) {
        if let Ok(mut i) = self.inner.lock() {
            i.sessions.clear();
            i.pending.clear();
            if let Ok(code) = fresh_code() {
                i.pair_code = code;
                i.pair_until = Instant::now() + PAIR_TTL;
            }
        }
    }

    /// Publishes the desktop state as JSON for `/api/state`. Called on the application thread at a throttled rate.
    pub fn set_state(&self, json: String) {
        if let Ok(mut i) = self.inner.lock() {
            i.state = json;
        }
    }

    /// Takes the commands received since the last call; the application handles them on its own thread.
    pub fn poll(&self) -> Vec<Command> {
        if let Ok(mut i) = self.inner.lock() {
            // Recheck on consumption: a disconnect, expiry or revocation invalidates queued actions.
            let now = Instant::now();
            let queue = std::mem::take(&mut i.commands);
            queue.into_iter().filter_map(|(owner, cmd)| {
                let permission = required_permission(&cmd.cmd)?;
                let valid = i.sessions.iter().any(|s| s.device.token == owner
                    && s.device.expires > now && s.device.permissions.iter().any(|p| p == permission));
                valid.then_some(cmd)
            }).collect()
        } else {
            Vec::new()
        }
    }

    /// Revoke all Live grants when the desktop switches control surfaces.
    pub fn live_mode(&self, active: bool) {
        if let Ok(mut inner) = self.inner.lock() {
            if inner.live == active { return; }
            inner.live = active;
            inner.state = "{}".into();
            inner.commands.clear();
            for session in &mut inner.sessions {
                session.device.permissions.retain(|p| !p.starts_with("live."));
            }
        }
    }

    /// Set a session grant from the desktop.
    pub fn set_permission(&self, token: &str, permission: &str, allowed: bool) {
        if let Ok(mut i) = self.inner.lock() {
            if let Some(s) = i.sessions.iter_mut().find(|s| s.device.token == token) {
                if allowed {
                    if !s.device.permissions.iter().any(|p| p == permission) {
                        s.device.permissions.push(permission.to_owned());
                    }
                } else {
                    s.device.permissions.retain(|p| p != permission);
                }
            }
        }
    }
}

/// Pairing code TTL left, for the panel.
pub fn pair_seconds_left(server: &RemoteServer) -> u64 {
    server.inner.lock().map(|i| i.pair_until.saturating_duration_since(Instant::now()).as_secs()).unwrap_or(0)
}

/// Seconds left in the wrong-code wait, for the panel.
pub fn pair_wait_seconds(server: &RemoteServer) -> u64 {
    server.inner.lock().map(|i| i.pair_wait_until.saturating_duration_since(Instant::now()).as_secs()).unwrap_or(0)
}

/// Allowlist check for tests and the application.
pub fn allowed(cmd: &str) -> bool {
    COMMANDS.contains(&cmd)
}

/// Commands that must never be accepted twice with the same id.
pub fn destructive(cmd: &str) -> bool {
    DESTRUCTIVE.contains(&cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n", body.len());
        for (k, v) in headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        req.push_str("\r\n");
        req.push_str(body);
        s.write_all(req.as_bytes()).unwrap();
        let mut raw = Vec::new();
        s.read_to_end(&mut raw).unwrap();
        let text = String::from_utf8_lossy(&raw).into_owned();
        let status = text.split_whitespace().nth(1).and_then(|x| x.parse().ok()).unwrap_or(0);
        let body = text.split_once("\r\n\r\n").map(|(_, b)| b.to_owned()).unwrap_or_default();
        (status, body)
    }

    fn pair_start(port: u16, code: &str, device: &str) -> (u16, String) {
        request(port, "POST", "/api/pair", &[], &format!("{{\"code\":\"{code}\",\"device\":\"{device}\"}}"))
    }

    /// Pairs a device: enters the code, has the owner confirm it, and fetches the token from the status endpoint.
    fn paired(server: &RemoteServer, device: &str) -> String {
        let port = server.port();
        let (status, body) = pair_start(port, &server.pairing_code(), device);
        assert_eq!(status, 202, "{body}");
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        let id = v["request"].as_str().unwrap().to_owned();
        let (status, body) = request(port, "GET", &format!("/api/pair/status?id={id}"), &[], "");
        assert_eq!(status, 202, "not confirmed yet: {body}");
        assert!(server.pending_devices().iter().any(|p| p.name == device));
        server.confirm_device(&id).unwrap();
        let (status, body) = request(port, "GET", &format!("/api/pair/status?id={id}"), &[], "");
        assert_eq!(status, 200, "{body}");
        serde_json::from_str::<serde_json::Value>(&body).unwrap()["token"].as_str().unwrap().to_owned()
    }

    /// Listens for so many frames and returns the head of the answer and the samples, or what came instead.
    fn heard(port: u16, token: &str, frames: usize) -> (String, Vec<i16>) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        write!(s, "GET /api/listen HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\n\r\n").unwrap();
        let (mut raw, mut buf) = (Vec::new(), [0u8; 4096]);
        let whole = |raw: &[u8]| -> (String, Vec<i16>) {
            let Some(end) = raw.windows(4).position(|w| w == b"\r\n\r\n") else { return (String::new(), Vec::new()) };
            let (head, mut rest, mut bytes) = (String::from_utf8_lossy(&raw[..end]).into_owned(), &raw[end + 4..], Vec::new());
            while let Some(line) = rest.windows(2).position(|w| w == b"\r\n") {
                let Some(size) = std::str::from_utf8(&rest[..line]).ok().and_then(|n| usize::from_str_radix(n, 16).ok()).filter(|n| *n > 0) else { break };
                if rest.len() < line + 4 + size { break; }
                bytes.extend_from_slice(&rest[line + 2..line + 2 + size]);
                rest = &rest[line + 4 + size..];
            }
            (head, bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect())
        };
        loop {
            match s.read(&mut buf) { Ok(0) | Err(_) => return whole(&raw), Ok(n) => raw.extend_from_slice(&buf[..n]) }
            let (head, samples) = whole(&raw);
            if samples.len() >= 2 * frames { return (head, samples); }
        }
    }

    #[test]
    fn a_paired_device_hears_the_mix_without_a_hole_and_nobody_else_does() {
        let server = start("127.0.0.1", 0).unwrap();
        let port = server.port();
        let token = paired(&server, "Phone");
        let auth = format!("Bearer {token}");
        let can = |server: &RemoteServer| { let _ = server; serde_json::from_str::<serde_json::Value>(&request(port, "GET", "/api/state", &[("Authorization", &auth)], "").1).unwrap()["can_listen"] == true };
        assert!(heard(port, &token, 1).0.starts_with("HTTP/1.1 503"), "there is nothing to hear yet");
        assert!(!can(&server));
        // A mix in which the left side counts the frames and the right one counts them backwards, at 48 kHz.
        let begun = Instant::now();
        server.set_source(Some(Arc::new(move |from, out: &mut Vec<f32>| {
            let now = (begun.elapsed().as_secs_f64() * 48_000.0) as u64;
            let from = if from == 0 { now } else { from };
            for n in from..now { let v = (n % 20_000) as f32 / 32_767.0; out.extend([v, -v]); }
            (now, 48_000)
        })));
        assert!(can(&server));
        let (head, samples) = heard(port, &token, 9_600);
        assert!(head.starts_with("HTTP/1.1 200") && head.contains("X-Rate: 48000"), "{head}");
        for w in samples.chunks_exact(2).collect::<Vec<_>>().windows(2) {
            assert!((i32::from(w[1][0]) - i32::from(w[0][0])).rem_euclid(20_000) <= 2 && (i32::from(w[0][0]) + i32::from(w[0][1])).abs() <= 1, "{w:?}");
        }
        // Who is not paired, who comes from elsewhere and who lost the permission hear nothing.
        assert!(heard(port, "somebody", 1).0.starts_with("HTTP/1.1 401"));
        assert_eq!(request(port, "GET", "/api/listen", &[("Authorization", &auth), ("Origin", "http://evil.example")], "").0, 403);
        server.set_permission(&token, "listen", false);
        assert!(heard(port, &token, 1).0.starts_with("HTTP/1.1 403") && !can(&server));
        // And a device that listens stops as soon as it may not any more, or there is nothing to hear.
        server.set_permission(&token, "listen", true);
        let stops = |end: &dyn Fn()| {
            let listener = std::thread::spawn({ let token = token.clone(); move || heard(port, &token, usize::MAX / 4) });
            let waited = Instant::now();
            while server.listeners() == 0 { assert!(waited.elapsed() < Duration::from_secs(3)); std::thread::sleep(Duration::from_millis(5)); }
            std::thread::sleep(Duration::from_millis(120));
            end();
            assert!(!listener.join().unwrap().1.is_empty());
            let waited = Instant::now();
            while server.listeners() > 0 { assert!(waited.elapsed() < Duration::from_secs(3), "its place is free again"); std::thread::sleep(Duration::from_millis(5)); }
        };
        let source = server.inner.lock().unwrap().source.clone();
        stops(&|| server.set_source(None));
        assert!(!can(&server));
        server.set_source(source);
        stops(&|| server.revoke_all());
    }

    #[test]
    fn pairing_needs_desktop_confirmation_defaults_to_transport_lyrics_and_listening_and_hides_pair_code() {
        let server = start("127.0.0.1", 0).unwrap();
        let port = server.port();
        let code = server.pairing_code();
        assert_eq!(code.len(), 6);
        let (status, _) = pair_start(port, "000000", "Wrong");
        assert_eq!(status, 401, "a wrong code is refused");
        let (status, body) = pair_start(port, &code, "Test Phone");
        assert_eq!(status, 202, "{body}");
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["status"], "pending");
        assert!(v.get("token").is_none(), "no session token before the desktop confirms");
        let id = v["request"].as_str().unwrap().to_owned();
        assert!(server.devices().is_empty(), "a waiting device has no session");
        assert_eq!(server.pending_devices().len(), 1);
        // State without a session token is refused.
        let (status, _) = request(port, "GET", "/api/state", &[], "");
        assert_eq!(status, 401);
        // Commands and QR without a session token reveal nothing about Live mode or allowlist.
        let (status, _) = request(port, "POST", "/api/command", &[], "{\"id\":\"u1\",\"cmd\":\"live.play\"}");
        assert_eq!(status, 401);
        let (status, _) = request(port, "POST", "/api/command", &[], "{\"id\":\"u2\",\"cmd\":\"not.real\"}");
        assert_eq!(status, 401);
        let (status, _) = request(port, "POST", "/api/disconnect", &[], "{}");
        assert_eq!(status, 401);
        let (status, _) = request(port, "GET", "/api/qr", &[], "");
        assert_eq!(status, 404);
        // The pairing code is single use even while the device waits.
        let (status, _) = pair_start(port, &code, "Again");
        assert_eq!(status, 401);
        // Owner confirms; the device fetches its token once.
        let token = server.confirm_device(&id).unwrap();
        assert_eq!(token.len(), 64);
        let (status, body) = request(port, "GET", &format!("/api/pair/status?id={id}"), &[], "");
        assert_eq!(status, 200);
        assert_eq!(serde_json::from_str::<serde_json::Value>(&body).unwrap()["token"], token);
        let (status, _) = request(port, "GET", &format!("/api/pair/status?id={id}"), &[], "");
        assert_eq!(status, 404, "the token is handed out once");
        // New device starts with transport and lyrics only.
        let devices = server.devices();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].name, "Test Phone");
        let mut perms = devices[0].permissions.clone();
        perms.sort();
        assert_eq!(perms, ["listen", "lyrics", "transport"]);
        let auth = format!("Bearer {token}");
        // State works, carries no pairing code, and text says the project.
        server.set_state("{\"project\":\"Song\",\"bpm\":120}".into());
        let (status, body) = request(port, "GET", "/api/state", &[("Authorization", &auth)], "");
        assert_eq!(status, 200);
        assert!(body.contains("\"project\":\"Song\""));
        assert!(!body.contains("pair_code"), "pairing code must not leak to devices: {body}");
        // Transport and lyrics commands work; recording and mixer wait for the owner.
        let (status, _) = request(port, "POST", "/api/command", &[("Authorization", &auth)], "{\"id\":\"t1\",\"cmd\":\"play\"}");
        assert_eq!(status, 200);
        let (status, _) = request(port, "POST", "/api/command", &[("Authorization", &auth)], "{\"id\":\"l1\",\"cmd\":\"lyrics.size\",\"value\":1}");
        assert_eq!(status, 200);
        let (status, _) = request(port, "POST", "/api/command", &[("Authorization", &auth)], "{\"id\":\"r1\",\"cmd\":\"record.arm\",\"track\":1}");
        assert_eq!(status, 403, "recording needs the owner's permission");
        let (status, _) = request(port, "POST", "/api/command", &[("Authorization", &auth)], "{\"id\":\"m1\",\"cmd\":\"mixer.mute\",\"track\":1}");
        assert_eq!(status, 403, "mixer needs the owner's permission");
        // The owner allows recording and the mixer; now those commands work.
        server.set_permission(&token, "record", true);
        server.set_permission(&token, "mixer", true);
        let (status, _) = request(port, "POST", "/api/command", &[("Authorization", &auth)], "{\"id\":\"r2\",\"cmd\":\"record.arm\",\"track\":1}");
        assert_eq!(status, 200);
        let (status, _) = request(port, "POST", "/api/command", &[("Authorization", &auth)], "{\"id\":\"m2\",\"cmd\":\"mixer.mute\",\"track\":1}");
        assert_eq!(status, 200);
        assert!(server.devices()[0].permissions.iter().any(|p| p == "record"));
        server.set_permission(&token, "record", false);
        assert!(!server.devices()[0].permissions.iter().any(|p| p == "record"));
        // Host and Origin validation.
        let (status, _) = request(port, "GET", "/api/state", &[("Host", "evil.example"), ("Authorization", &auth)], "");
        assert_eq!(status, 403);
        let (status, _) = request(port, "GET", "/api/state", &[("Host", &format!("127.0.0.1.evil:{port}")), ("Authorization", &auth)], "");
        assert_eq!(status, 403);
        let (status, _) = request(port, "GET", "/api/state", &[("Origin", "http://evil.example"), ("Authorization", &auth)], "");
        assert_eq!(status, 403);
        let origin = format!("http://127.0.0.1:{port}");
        let (status, _) = request(port, "GET", "/api/state", &[("Origin", &origin), ("Authorization", &auth)], "");
        assert_eq!(status, 200);
        // Static page is embedded and needs no session.
        let (status, body) = request(port, "GET", "/", &[], "");
        assert_eq!(status, 200);
        assert!(body.contains("AQUILA Remote"));
        // A denied device gets no session and its request is refused.
        let (_, body) = pair_start(port, &server.pairing_code(), "Intruder");
        let id: serde_json::Value = serde_json::from_str(&body).unwrap();
        let deny_id = id["request"].as_str().unwrap();
        server.deny_device(deny_id);
        let (status, _) = request(port, "GET", &format!("/api/pair/status?id={deny_id}"), &[], "");
        assert_eq!(status, 403);
        assert_eq!(server.devices().len(), 1);
        // Revoking all sessions disconnects every device.
        server.revoke_all();
        let (status, _) = request(port, "GET", "/api/state", &[("Authorization", &auth)], "");
        assert_eq!(status, 401);
        assert!(server.devices().is_empty());
    }

    #[test]
    fn pairing_wrong_codes_rotate_after_five_and_wait_longer_globally() {
        let server = start("127.0.0.1", 0).unwrap();
        let port = server.port();
        let code = server.pairing_code();
        for _ in 0..WRONG_BEFORE_ROTATE - 1 {
            let (status, _) = pair_start(port, "000000", "Guess");
            assert_eq!(status, 401);
        }
        assert_eq!(server.pairing_code(), code, "the code holds until the fifth wrong try");
        let (status, _) = pair_start(port, "000000", "Guess");
        assert_eq!(status, 401);
        let new_code = server.pairing_code();
        assert_ne!(new_code, code, "five wrong codes make a new code");
        assert!(pair_wait_seconds(&server) > 0, "a wait follows the rotation");
        // Even the correct new code is refused while the wait runs.
        let (status, _) = pair_start(port, &new_code, "Now");
        assert_eq!(status, 429);
        // Let the first wait pass; five more wrong codes rotate again and wait longer.
        server.inner.lock().unwrap().pair_wait_until = Instant::now() - Duration::from_secs(1);
        let first_rotation_wait = 30u64;
        for _ in 0..WRONG_BEFORE_ROTATE {
            let (status, _) = pair_start(port, "000000", "Other client");
            assert_eq!(status, 401);
        }
        let second = server.inner.lock().unwrap().pair_wait_until.saturating_duration_since(Instant::now()).as_secs();
        assert!(second > first_rotation_wait, "the second wait is longer: {second}s");
        assert_ne!(server.pairing_code(), new_code, "another new code after five more wrong tries");
        assert_eq!(server.inner.lock().unwrap().pair_failures, 10, "failures count all clients together");
    }

    #[test]
    fn random_tokens_come_from_the_os_source_only() {
        let a = random_hex(32).unwrap();
        let b = random_hex(32).unwrap();
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b, "tokens are not predictable or repeated");
        assert_eq!(random_hex(0).unwrap(), "");
        let code = fresh_code().unwrap();
        assert_eq!(code.len(), 6);
        assert!(code.chars().all(|c| c.is_ascii_digit()));
        // The server uses fresh OS random values for each code and token.
        let server = start("127.0.0.1", 0).unwrap();
        let code1 = server.pairing_code();
        let token = paired(&server, "Phone");
        let code2 = server.pairing_code();
        assert_ne!(code1, code2);
        assert_eq!(token.len(), 64);
    }

    #[test]
    fn wildcard_bind_accepts_only_localhost_and_local_interface_addresses() {
        let server = start("0.0.0.0", 0).unwrap();
        let port = server.port();
        // DNS rebinding: a name that ends with the port was accepted before, now refused.
        let (status, _) = request(port, "GET", "/", &[("Host", &format!("evil.example:{port}"))], "");
        assert_eq!(status, 403);
        let (status, _) = request(port, "GET", "/", &[("Host", &format!("127.0.0.1.attacker.test:{port}"))], "");
        assert_eq!(status, 403);
        let (status, _) = request(port, "GET", "/", &[("Host", &format!("localhost.evil:{port}"))], "");
        assert_eq!(status, 403);
        let (status, _) = request(port, "GET", "/", &[("Host", &format!("127.0.0.1:{port}"))], "");
        assert_eq!(status, 200);
        let (status, _) = request(port, "GET", "/", &[("Host", &format!("localhost:{port}"))], "");
        assert_eq!(status, 200);
        let (status, _) = request(port, "GET", "/", &[("Host", &format!("[::1]:{port}"))], "");
        assert_eq!(status, 200);
        // A local interface address is accepted only with the exact port.
        let ips = server.inner.lock().unwrap().local_ips.clone();
        if let Some(ip) = ips.iter().find(|ip| !ip.is_loopback()).copied() {
            let host = match ip {
                IpAddr::V4(v) => format!("{v}:{port}"),
                IpAddr::V6(v) => format!("[{v}]:{port}"),
            };
            let (status, _) = request(port, "GET", "/", &[("Host", &host)], "");
            assert_eq!(status, 200, "own interface address is accepted");
            let other = port.wrapping_add(1).max(1);
            let wrong_port = match ip {
                IpAddr::V4(v) => format!("{v}:{other}"),
                IpAddr::V6(v) => format!("[{v}]:{other}"),
            };
            let (status, _) = request(port, "GET", "/", &[("Host", &wrong_port)], "");
            assert_eq!(status, 403, "a wrong port is refused");
        }
    }

    #[test]
    fn connections_have_workers_size_limit_and_total_time_limit() {
        let server = start("127.0.0.1", 0).unwrap();
        let port = server.port();
        // A slow client does not block another client.
        let mut slow = TcpStream::connect(("127.0.0.1", port)).unwrap();
        slow.write_all(b"GET / HTTP/1.1\r\n").unwrap();
        std::thread::sleep(Duration::from_millis(40));
        let started = Instant::now();
        let (status, _) = request(port, "GET", "/", &[], "");
        assert_eq!(status, 200);
        assert!(started.elapsed() < Duration::from_millis(400), "other clients are served while one is slow: {:?}", started.elapsed());
        // The slow request is cut off at the total time limit.
        slow.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut raw = Vec::new();
        let _ = slow.read_to_end(&mut raw);
        let text = String::from_utf8_lossy(&raw);
        assert!(text.is_empty() || text.contains("408"), "slow request is ended at the deadline: {text}");
        // A request body larger than the limit is refused from its headers.
        let mut big = TcpStream::connect(("127.0.0.1", port)).unwrap();
        big.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        big.write_all(format!("POST /api/pair HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: {}\r\n\r\n", MAX_BODY_BYTES + 1).as_bytes()).unwrap();
        let mut raw = Vec::new();
        let _ = big.read_to_end(&mut raw);
        let text = String::from_utf8_lossy(&raw);
        assert!(text.contains("413"), "oversized request is refused: {text}");
        // A request over the whole-request byte limit is refused too.
        let mut huge = TcpStream::connect(("127.0.0.1", port)).unwrap();
        huge.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let head = format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Pad: ");
        let pad = "a".repeat(MAX_REQUEST_BYTES + 1024);
        let _ = huge.write_all(head.as_bytes());
        let _ = huge.write_all(pad.as_bytes());
        let mut raw = Vec::new();
        let _ = huge.read_to_end(&mut raw);
        let text = String::from_utf8_lossy(&raw);
        assert!(text.contains("413"), "oversized header is refused: {text}");
        // The connection limit is enforced.
        let active = AtomicUsize::new(MAX_CONNECTIONS - 1);
        assert!(reserve_slot(&active));
        assert!(!reserve_slot(&active), "one more than the limit is refused");
        assert_eq!(active.load(Ordering::SeqCst), MAX_CONNECTIONS);
    }

    #[test]
    fn live_requires_separate_session_grants_and_rechecks_before_drain() {
        let server = start("127.0.0.1", 0).unwrap();
        let phone = paired(&server, "Phone");
        let tablet = paired(&server, "Tablet");
        let post = |device: &str, id: &str, cmd: &str| {
            let auth = format!("Bearer {device}");
            let json = serde_json::json!({"id":id,"cmd":cmd,"track":1});
            request(server.port(), "POST", "/api/command", &[("Authorization", &auth)], &json.to_string()).0
        };
        server.live_mode(true);
        server.set_state(serde_json::json!({"lyrics":[{"text":"Rehearsal lyric"}]}).to_string());
        let lyric_allowed = |token:&str| {
            let auth = format!("Bearer {token}");
            let (code, body) = request(server.port(), "GET", "/api/state", &[("Authorization", &auth)], "");
            assert_eq!(code,200);
            body.contains("Rehearsal lyric")
        };
        assert!(!lyric_allowed(&phone));
        server.set_permission(&phone, "live.lyrics", true);
        assert!(lyric_allowed(&phone));
        assert!(!lyric_allowed(&tablet));
        assert_eq!(post(&phone,"a","play"),403);
        assert_eq!(post(&phone,"b","live.play"),403);
        server.set_permission(&phone, "live.playback", true);
        assert_eq!(post(&tablet,"c","live.play"),403);
        assert_eq!(post(&phone,"d","live.record_start"),403);
        assert_eq!(post(&phone,"e","live.play"),200);
        assert_eq!(server.poll()[0].cmd,"live.play");
        assert_eq!(post(&phone,"f","live.play"),200);
        server.set_permission(&phone, "live.playback", false);
        assert!(server.poll().is_empty());
        server.set_permission(&phone, "live.recording", true);
        assert_eq!(post(&phone,"g","live.record_start"),200);
        server.live_mode(false);
        assert!(server.poll().is_empty());
        server.live_mode(true);
        assert_eq!(post(&phone,"h","live.record_start"),403);
    }

    #[test]
    fn commands_are_allowlisted_validated_and_replay_protected() {
        let server = start("127.0.0.1", 0).unwrap();
        let port = server.port();
        let token = paired(&server, "Phone");
        // Allow the owner permissions used in this test.
        for p in ["record", "mixer"] {
            server.set_permission(&token, p, true);
        }
        let auth = format!("Bearer {token}");
        let bad = "{\"id\":\"1\",\"cmd\":\"shell.exec\",\"value\":1}";
        let (status, _) = request(port, "POST", "/api/command", &[("Authorization", &auth)], bad);
        assert_eq!(status, 403, "not in the allowlist");
        assert!(server.poll().is_empty());
        let play = "{\"id\":\"a\",\"cmd\":\"play\"}";
        let (status, _) = request(port, "POST", "/api/command", &[("Authorization", &auth)], play);
        assert_eq!(status, 200);
        let cmds = server.poll();
        assert_eq!(cmds.len(), 1);
        assert_eq!((cmds[0].cmd.as_str(), cmds[0].id.as_str()), ("play", "a"));
        // The same id again is refused, including destructive commands.
        let (status, _) = request(port, "POST", "/api/command", &[("Authorization", &auth)], play);
        assert_eq!(status, 409);
        let (status, _) = request(port, "POST", "/api/command", &[("Authorization", &auth)], "{\"id\":\"b\",\"cmd\":\"record.undo_take\"}");
        assert_eq!(status, 200);
        let (status, _) = request(port, "POST", "/api/command", &[("Authorization", &auth)], "{\"id\":\"b\",\"cmd\":\"record.undo_take\"}");
        assert_eq!(409, status);
        assert!(server.poll().len() == 1);
        // Unknown command and missing id are refused.
        let (status, _) = request(port, "POST", "/api/command", &[("Authorization", &auth)], "{\"id\":\"c\",\"cmd\":\"record.evil\"}");
        assert_eq!(status, 403);
        let (status, _) = request(port, "POST", "/api/command", &[("Authorization", &auth)], "{\"cmd\":\"play\"}");
        assert_eq!(status, 400);
        // Mixer command carries validated track and value.
        let (status, _) = request(port, "POST", "/api/command", &[("Authorization", &auth)], "{\"id\":\"d\",\"cmd\":\"mixer.volume\",\"track\":3,\"value\":0.42}");
        assert_eq!(status, 200);
        let cmds = server.poll();
        assert_eq!(cmds[0].track, Some(3));
        assert!((cmds[0].value.unwrap() - 0.42).abs() < 1e-9);
        // Disconnect revokes only that device.
        let (status, _) = request(port, "POST", "/api/disconnect", &[("Authorization", &auth)], "{}");
        assert_eq!(status, 200);
        let (status, _) = request(port, "GET", "/api/state", &[("Authorization", &auth)], "");
        assert_eq!(status, 401);
    }

    #[test]
    fn rate_limiting_and_permissions() {
        let server = start("127.0.0.1", 0).unwrap();
        let port = server.port();
        let token = paired(&server, "Phone");
        let auth = format!("Bearer {token}");
        // Revoking lyrics in normal mode hides lyrics from /api/state too.
        server.set_permission(&token, "lyrics", false);
        let d = server.devices();
        assert!(!d[0].permissions.iter().any(|p| p == "lyrics"));
        server.set_state(serde_json::json!({"lyrics":[{"text":"Secret line"}],"lyric_line":0}).to_string());
        let (status, body) = request(port, "GET", "/api/state", &[("Authorization", &auth)], "");
        assert_eq!(status, 200);
        assert!(!body.contains("Secret line"), "revoked lyrics must not leak: {body}");
        assert!(body.contains("\"lyric_line\":null"), "{body}");
        // One window for the whole burst: on a slow computer thirty requests take longer than a second, and each second is a new window.
        let window = |at: Instant| server.inner.lock().unwrap().sessions.iter_mut().for_each(|s| (s.window_at, s.window_count) = (at, 0));
        window(Instant::now() + Duration::from_secs(600));
        let mut limited = false;
        for i in 0..(RATE_LIMIT + 5) {
            let (status, _) = request(port, "POST", "/api/command", &[("Authorization", &auth)], &format!("{{\"id\":\"r{i}\",\"cmd\":\"play\"}}"));
            if status == 429 {
                limited = true;
                break;
            }
        }
        assert!(limited, "bursts are throttled");
        // The next window lets it in again.
        server.inner.lock().unwrap().sessions.iter_mut().for_each(|s| s.window_at = Instant::now() - RATE_WINDOW);
        let (status, _) = request(port, "POST", "/api/command", &[("Authorization", &auth)], "{\"id\":\"later\",\"cmd\":\"play\"}");
        assert_eq!(status, 200, "a burst does not lock the device out");
    }

    #[test]
    fn abandoned_confirmed_pair_token_expires() {
        let server = start("127.0.0.1", 0).unwrap();
        let (_, body) = pair_start(server.port(), &server.pairing_code(), "Closed Tab");
        let id = serde_json::from_str::<serde_json::Value>(&body).unwrap()["request"].as_str().unwrap().to_owned();
        server.confirm_device(&id).unwrap();
        {
            let mut inner = server.inner.lock().unwrap();
            inner.pending[0].expires = Instant::now() - Duration::from_secs(1);
            cleanup_pending(&mut inner, Instant::now());
            assert!(inner.pending.is_empty());
        }
    }

    #[test]
    fn ui_assets_have_no_external_urls() {
        for (name, text) in [("index", assets::INDEX), ("js", assets::APP_JS), ("css", assets::APP_CSS)] {
            assert!(!text.contains("https://"), "{name} must not fetch external resources");
            assert!(!text.contains("http://"), "{name} must not fetch external resources");
            if name == "index" { assert!(text.contains("viewport"), "{name} is mobile ready"); }
        }
        assert!(assets::APP_CSS.contains("safe-area-inset"));
        assert!(assets::APP_CSS.contains("orientation:landscape"));
    }
}
