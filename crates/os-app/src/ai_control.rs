// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Opt-in loopback MCP endpoint. All application commands execute on the UI thread.
//! No listener, worker, inference or analysis exists while disabled.
use crate::{
    app::{Action, App},
    dialog::Body,
};
use serde_json::{json, Value};
use std::{
    io::{BufRead, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc,
    },
    time::{Duration, Instant},
};
const VERSION: &str = "2025-06-18";
const LIMIT: usize = 262144;
const MIX_LENS_TTL: Duration = Duration::from_secs(300);
pub(crate) fn random() -> Result<String, String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|e| e.to_string())?;
    Ok(b.iter().map(|b| format!("{b:02x}")).collect())
}
fn private_write(path: &std::path::Path, content: String) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(0o600);
        if let Some(parent) = path.parent() {
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    let mut file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(content.as_bytes())
}
fn root() -> Result<PathBuf, String> {
    os_paths::user_dir()
        .map(|p| p.join("AI control"))
        .ok_or("User folder unavailable".into())
}
pub(crate) const ACTIVITY_ORB_VISIBILITY: &str = "visible_mcp-activity-orb";
const ORB_LINGER: Duration = Duration::from_millis(1500);
const ORB_FADE: Duration = Duration::from_millis(220);

struct OrbActivity {
    started: Instant,
    last_command: Instant,
}

#[derive(Default)]
pub struct UiState {
    pub enabled: bool,
    pub client: String,
    pub pending: String,
    pub remember: bool,
    pub status: String,
    pub address: String,
    pub calls: u64,
    activity: Option<OrbActivity>,
}

impl UiState {
    fn mark_command(&mut self, now: Instant) {
        let activity = self.activity.get_or_insert(OrbActivity {
            started: now,
            last_command: now,
        });
        activity.last_command = now;
    }

    pub(crate) fn orb_frame(&self, now: Instant) -> Option<(f32, f32)> {
        let activity = self.activity.as_ref()?;
        let remaining = ORB_LINGER.checked_sub(now.duration_since(activity.last_command))?;
        let phase = now.duration_since(activity.started).as_secs_f32() * 1.8;
        let opacity = (remaining.as_secs_f32() / ORB_FADE.as_secs_f32()).min(1.);
        Some((phase, opacity))
    }

    pub(crate) fn orb_active(&self) -> bool {
        self.activity.is_some() && crate::workspace_visibility::shown(ACTIVITY_ORB_VISIBILITY)
    }
}
pub struct Request {
    rpc: Value,
    session: String,
    reply: SyncSender<Response>,
    deadline: Instant,
}
struct Response {
    status: u16,
    body: Value,
    session: Option<String>,
}
impl Response {
    fn result(id: Value, result: Value) -> Self {
        Self {
            status: 200,
            body: json!({"jsonrpc":"2.0","id":id,"result":result}),
            session: None,
        }
    }
    fn error(id: Value, code: i32, msg: &str) -> Self {
        Self {
            status: 200,
            body: json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":msg}}),
            session: None,
        }
    }
}
struct MixLensTicket {
    job: u64,
    expires: Instant,
}

pub struct Runtime {
    rx: Receiver<Request>,
    stop: Arc<AtomicBool>,
    pending: Option<Request>,
    session: String,
    client: String,
    trusted: String,
    key: String,
    pub(crate) preview: Option<crate::ai_commands::studio::Preview>,
    pub(crate) measurement: Option<(String, Value)>,
    pub controls: Vec<(String, Action)>,
    pub serial: u64,
    pub await_paint: bool,
    pub last: Instant,
    rate_start: Instant,
    rate_count: u32,
    connection: Option<PathBuf>,
    mix_lens: Option<MixLensTicket>,
}
impl Drop for Runtime {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(p) = &self.connection {
            let _ = std::fs::remove_file(p);
        }
    }
}
fn serve(listener: TcpListener, key: String) -> Result<Runtime, String> {
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let off = stop.clone();
    let (tx, rx) = mpsc::sync_channel(8);
    let count = Arc::new(AtomicUsize::new(0));
    std::thread::spawn(move || {
        while !off.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((mut stream, addr)) => {
                    if !addr.ip().is_loopback() {
                        continue;
                    }
                    // A connection accepted from a non-blocking listener is non-blocking too on macOS and Windows:
                    // its first read would fail before the request arrives, and the client would find it closed.
                    let _ = stream.set_nonblocking(false);
                    if count.fetch_add(1, Ordering::AcqRel) >= 4 {
                        count.fetch_sub(1, Ordering::Release);
                        let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));
                        let _ = write_http(
                            &mut stream,
                            Response {
                                status: 503,
                                body: json!({"error":"Busy"}),
                                session: None,
                            },
                        );
                        // Without waiting here: read what of the request has arrived, so the close is no reset.
                        let _ = stream.shutdown(std::net::Shutdown::Write);
                        let _ = stream.set_nonblocking(true);
                        let mut sink = [0u8; 4096];
                        while matches!(stream.read(&mut sink), Ok(n) if n > 0) {}
                        continue;
                    }
                    let (tx, key, off, count) =
                        (tx.clone(), key.clone(), off.clone(), count.clone());
                    std::thread::spawn(move || {
                        // Winsock inherits the listener's nonblocking mode. The worker
                        // uses blocking reads with timeouts so fragmented requests can finish.
                        if stream.set_nonblocking(false).is_ok() {
                            let _ = handle(&mut stream, &key, &tx, &off);
                            linger(&mut stream);
                        }
                        count.fetch_sub(1, Ordering::Release);
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                Err(_) => break,
            }
        }
    });
    Ok(Runtime {
        rx,
        stop,
        pending: None,
        session: String::new(),
        client: String::new(),
        trusted: String::new(),
        key: String::new(),
        preview: None,
        measurement: None,
        controls: vec![],
        serial: 0,
        await_paint: false,
        last: Instant::now(),
        rate_start: Instant::now(),
        rate_count: 0,
        connection: None,
        mix_lens: None,
    })
}
/// Ends a connection after its response. A refusal answers before reading the request's body, and closing a socket
/// with input left unread resets the connection (Linux, macOS): the client can lose the response it was reading. So
/// the response is said to be all, and what the client still sends is read and dropped until it closes, for half a
/// second at most.
fn linger(s: &mut TcpStream) {
    let _ = s.shutdown(std::net::Shutdown::Write);
    let _ = s.set_read_timeout(Some(Duration::from_millis(100)));
    let start = Instant::now();
    let mut sink = [0u8; 4096];
    while start.elapsed() < Duration::from_millis(500) {
        match s.read(&mut sink) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
    }
}

fn write_http(s: &mut TcpStream, r: Response) -> std::io::Result<()> {
    let body = if r.status == 202 {
        String::new()
    } else {
        r.body.to_string()
    };
    let session = r
        .session
        .map(|v| format!("Mcp-Session-Id: {v}\r\n"))
        .unwrap_or_default();
    let response = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n{}\r\n{}",
        r.status,
        if r.status < 400 { "OK" } else { "Error" },
        body.len(),
        session,
        body,
    );
    if (400..500).contains(&r.status) && s.set_nonblocking(true).is_ok() {
        // Header checks can reject a request before reading its body. Discard
        // already queued bytes so closing the socket can deliver the rejection.
        let _ = std::io::copy(&mut (&mut *s).take(LIMIT as u64), &mut std::io::sink());
        s.set_nonblocking(false)?;
        s.set_write_timeout(Some(Duration::from_secs(2)))?;
    }
    s.write_all(response.as_bytes())?;
    if r.status >= 400 {
        let _ = s.shutdown(Shutdown::Write);
    }
    Ok(())
}
fn denied(status: u16) -> Response {
    Response {
        status,
        body: json!({"error":"AI connection refused or unavailable"}),
        session: None,
    }
}
fn secure_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |v, (a, b)| v | (a ^ b)) == 0
}
fn handle(
    s: &mut TcpStream,
    key: &str,
    tx: &SyncSender<Request>,
    stop: &AtomicBool,
) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    s.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut bytes = Vec::new();
    let end = loop {
        let mut b = [0; 1];
        if s.read(&mut b)? == 0 {
            return Ok(());
        }
        bytes.push(b[0]);
        if bytes.ends_with(b"\r\n\r\n") {
            break bytes.len();
        }
        if bytes.len() > 8192 {
            return write_http(s, denied(413));
        }
    };
    let head = match std::str::from_utf8(&bytes[..end]) {
        Ok(h) => h,
        Err(_) => return write_http(s, denied(400)),
    };
    let mut lines = head.split("\r\n");
    let request = lines.next().unwrap_or("");
    let mut headers = std::collections::HashMap::new();
    for l in lines.filter(|l| !l.is_empty()) {
        let Some((k, v)) = l.split_once(':') else {
            return write_http(s, denied(400));
        };
        if headers
            .insert(k.trim().to_ascii_lowercase(), v.trim().to_string())
            .is_some()
        {
            return write_http(s, denied(400));
        }
    }
    let host = headers.get("host").map(String::as_str).unwrap_or("");
    let port = s.local_addr()?.port();
    if stop.load(Ordering::Acquire)
        || headers.contains_key("origin")
        || !(host == format!("127.0.0.1:{port}") || host == format!("localhost:{port}"))
    {
        return write_http(s, denied(403));
    }
    if !secure_eq(
        headers
            .get("authorization")
            .map(String::as_str)
            .unwrap_or(""),
        &format!("Bearer {key}"),
    ) {
        return write_http(s, denied(401));
    }
    if request != "POST /mcp HTTP/1.1" {
        return write_http(s, denied(405));
    }
    if headers.contains_key("transfer-encoding")
        || !headers
            .get("content-type")
            .is_some_and(|s| s.starts_with("application/json"))
    {
        return write_http(s, denied(400));
    }
    if headers
        .get("mcp-protocol-version")
        .is_some_and(|v| !matches!(v.as_str(), "2025-06-18" | "2025-03-26" | "2024-11-05"))
    {
        return write_http(s, denied(400));
    }
    let len = match headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
    {
        Some(n) if n <= LIMIT => n,
        _ => return write_http(s, denied(413)),
    };
    let mut body = vec![0; len];
    s.read_exact(&mut body)?;
    let rpc: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => return write_http(s, denied(400)),
    };
    if rpc.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        || !rpc.get("method").is_some_and(Value::is_string)
    {
        return write_http(s, denied(400));
    }
    let id = rpc.get("id").cloned().unwrap_or(Value::Null);
    let notification = rpc.get("id").is_none();
    let (reply, rx) = mpsc::sync_channel(1);
    let req = Request {
        rpc,
        session: headers.get("mcp-session-id").cloned().unwrap_or_default(),
        reply,
        deadline: Instant::now() + Duration::from_secs(60),
    };
    if tx.try_send(req).is_err() {
        return write_http(s, denied(503));
    }
    let start = Instant::now();
    loop {
        if stop.load(Ordering::Acquire) {
            return write_http(s, denied(403));
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(mut r) => {
                if notification && r.status == 200 {
                    r.status = 202;
                }
                return write_http(s, r);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return write_http(s, denied(503)),
            Err(_) => {}
        }
        if start.elapsed() > Duration::from_secs(61) {
            return write_http(
                s,
                Response::error(
                    id,
                    -32000,
                    "Approval or command timed out. Reconnect from your assistant.",
                ),
            );
        }
    }
}
pub fn open(app: &mut App) {
    if !app.state.dialogs.iter().any(|m| matches!(m.body, Body::Ai)) {
        app.show_form(Body::Ai);
    }
}
pub fn enable(app: &mut App) {
    if app.ai_runtime.is_some() {
        disable(app);
        return;
    }
    let result = (|| -> Result<Runtime, String> {
        let root = root()?;
        std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let remembered = std::fs::read_to_string(root.join("remembered.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok());
        let trusted = remembered
            .as_ref()
            .and_then(|v| v["client"].as_str())
            .unwrap_or("")
            .to_string();
        let key = match remembered
            .as_ref()
            .and_then(|v| v["key"].as_str())
            .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            Some(s) => s.to_string(),
            None => random()?,
        };
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
        let address = format!(
            "http://{}/mcp",
            listener.local_addr().map_err(|e| e.to_string())?
        );
        let path = root.join("connection.json");
        let mut runtime = serve(listener, key.clone())?;
        runtime.key = key.clone();
        runtime.trusted = trusted;
        private_write(&path, json!({"url":address,"key":key}).to_string())
            .map_err(|e| e.to_string())?;
        runtime.connection = Some(path);
        app.state.ai.address = address;
        Ok(runtime)
    })();
    match result {
        Ok(r) => {
            app.ai_runtime = Some(r);
            app.state.ai.enabled = true;
            app.state.ai.status =
                "Ready for an assistant. Save the setup file, then connect from your AI app."
                    .into();
        }
        Err(e) => app.state.ai.status = format!("Could not enable AI: {e}"),
    };
    app.invalidate();
}
pub fn disable(app: &mut App) {
    revoke_mix_lens_ticket(app);
    app.state.ai.remember = false;
    app.ai_runtime = None;
    app.state.ai.enabled = false;
    app.state.ai.activity = None;
    app.state.ai.client.clear();
    app.state.ai.pending.clear();
    app.state.ai.address.clear();
    app.state.ai.status = "AI control is off. All connections have been revoked.".into();
    app.invalidate();
}
pub fn forget(app: &mut App) {
    disable(app);
    if let Ok(r) = root() {
        let _ = std::fs::remove_file(r.join("remembered.json"));
    }
    app.state.ai.status = "Assistant forgotten. New connections will need your approval.".into();
}
fn setup_config(exe: &std::path::Path, connection: &std::path::Path) -> Value {
    json!({"mcpServers":{"aquila":{"command":exe,"args":["--ai-mcp",connection]}}})
}

pub fn setup(app: &mut App) {
    let result = (|| -> Result<PathBuf, String> {
        if app.ai_runtime.is_none() {
            return Err("Enable AI control first.".into());
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let desktop = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .map(PathBuf::from)
            .ok_or("Home folder unavailable")?
            .join("Desktop");
        let dir = desktop.join("AQUILA AI Setup");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(if exe.to_string_lossy().contains("development") {
            "Development MCP.json"
        } else {
            "Personal MCP.json"
        });
        let config = setup_config(&exe, &root()?.join("connection.json"));
        std::fs::write(&path, serde_json::to_string_pretty(&config).unwrap())
            .map_err(|e| e.to_string())?;
        std::fs::write(
            dir.join("Read me.txt"),
            include_str!("../assets/ai-setup.txt"),
        )
        .map_err(|e| e.to_string())?;
        Ok(path)
    })();
    app.state.ai.status = match result {
        Ok(p) => format!("Setup saved: {}", p.display()),
        Err(e) => e,
    };
    app.invalidate();
}
fn initialize(req: Request, r: &mut Runtime) -> Option<MixLensTicket> {
    let sid = match random() {
        Ok(s) => s,
        Err(e) => {
            let _ = req
                .reply
                .send(Response::error(req.rpc["id"].clone(), -32603, &e));
            return None;
        }
    };
    r.preview = None;
    r.measurement = None;
    r.session = sid.clone();
    r.client = req.rpc["params"]["clientInfo"]["name"]
        .as_str()
        .unwrap_or("Assistant")
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    r.last = Instant::now();
    r.controls.clear();
    let mut reply = Response::result(
        req.rpc["id"].clone(),
        json!({"protocolVersion":VERSION,"capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"AQUILA","version":"1.0"},"instructions":"Control the current AQUILA project through semantic tools. Fetch state before editing. UI control IDs expire after a command. Preserve user work, use existing dialogs for file actions. Plugin access is limited to host-exposed parameters. AI approval and permissions always require the human."}),
    );
    reply.session = Some(sid);
    let _ = req.reply.send(reply);
    r.mix_lens.take()
}
pub fn approve(app: &mut App, allow: bool) {
    let Some(r) = app.ai_runtime.as_mut() else {
        return;
    };
    let Some(req) = r.pending.take() else { return };
    app.state.ai.pending.clear();
    if !allow || req.deadline < Instant::now() {
        let _ = req.reply.send(Response::error(
            req.rpc["id"].clone(),
            -32001,
            "Connection not approved",
        ));
        app.state.ai.status = "Connection declined.".into();
        app.invalidate();
        return;
    }
    let mix_lens = initialize(req, r);
    app.state.ai.client = r.client.clone();
    app.state.ai.status = "Assistant connected. You can turn AI control off at any time.".into();
    if app.state.ai.remember {
        r.trusted = r.client.clone();
        if let Ok(root) = root() {
            if private_write(
                &root.join("remembered.json"),
                json!({"client":r.trusted,"key":r.key}).to_string(),
            )
            .is_err()
            {
                app.state.ai.status =
                    "Connected for this session; could not remember the assistant.".into();
            }
        }
    }
    if let Some(ticket) = mix_lens {
        crate::mix_lens::revoke_mcp(app, ticket.job);
    }
    if matches!(app.state.dialogs.last().map(|m| &m.body), Some(Body::Ai)) {
        app.state.dialogs.pop();
        app.modal_changed();
    }
    app.invalidate();
}
fn revoke_mix_lens_ticket(app: &mut App) {
    if let Some(ticket) = app.ai_runtime.as_mut().and_then(|r| r.mix_lens.take()) {
        crate::mix_lens::revoke_mcp(app, ticket.job);
    }
}

fn expire_mix_lens_ticket(app: &mut App) {
    if app.ai_runtime.as_ref()
        .and_then(|r| r.mix_lens.as_ref())
        .is_some_and(|ticket| ticket.expires <= Instant::now())
    {
        revoke_mix_lens_ticket(app);
    }
}

fn mix_lens_session(app: &App) -> Result<(), String> {
    if app.ai_runtime.as_ref().is_some_and(|r| !r.session.is_empty()) {
        Ok(())
    } else {
        Err("Mix Lens requires an approved assistant session.".into())
    }
}

pub(crate) fn start_mix_lens(
    app: &mut App,
    source: u16,
    target: u16,
    span: (u64, u64),
) -> Result<u64, String> {
    mix_lens_session(app)?;
    expire_mix_lens_ticket(app);
    let job = crate::mix_lens::start_mcp(app, source, target, span)?;
    let previous = app.ai_runtime.as_mut().unwrap().mix_lens.replace(MixLensTicket {
        job,
        expires: Instant::now() + MIX_LENS_TTL,
    });
    if let Some(ticket) = previous {
        crate::mix_lens::revoke_mcp(app, ticket.job);
    }
    Ok(job)
}

pub(crate) fn check_mix_lens_ticket(app: &mut App, job: u64) -> Result<(), String> {
    mix_lens_session(app)?;
    expire_mix_lens_ticket(app);
    if app.ai_runtime.as_ref()
        .and_then(|r| r.mix_lens.as_ref())
        .is_some_and(|ticket| ticket.job == job)
    {
        Ok(())
    } else {
        Err("Mix Lens request is unknown or expired. Start a new analysis.".into())
    }
}

pub fn tick(app: &mut App) {
    let repaint_orb = app.state.ai.orb_active();
    if app.state.ai.orb_frame(Instant::now()).is_none() {
        app.state.ai.activity = None;
        if repaint_orb {
            // The previous frame may still contain orb pixels when a scroll is queued.
            app.invalidate();
        }
    }
    if app.ai_runtime.is_none() {
        return;
    }
    if app
        .ai_runtime
        .as_ref()
        .and_then(|r| r.pending.as_ref())
        .is_some_and(|r| r.deadline < Instant::now())
    {
        approve(app, false);
    }
    if app
        .ai_runtime
        .as_ref()
        .is_some_and(|r| !r.session.is_empty() && r.last.elapsed() > Duration::from_secs(900))
    {
        let r = app.ai_runtime.as_mut().unwrap();
        r.session.clear();
        r.controls.clear();
        revoke_mix_lens_ticket(app);
        app.state.ai.client.clear();
        app.state.ai.status =
            "Assistant session expired after 15 minutes without requests. Reconnect to continue."
                .into();
        app.invalidate();
    }
    expire_mix_lens_ticket(app);
    for _ in 0..4 {
        let req = match app.ai_runtime.as_ref().unwrap().rx.try_recv() {
            Ok(r) => r,
            Err(_) => break,
        };
        if req.deadline < Instant::now() {
            continue;
        }
        let id = req.rpc["id"].clone();
        let method = req.rpc["method"].as_str().unwrap_or("");
        if method == "initialize" {
            let name = req.rpc["params"]["clientInfo"]["name"]
                .as_str()
                .unwrap_or("")
                .chars()
                .filter(|c| !c.is_control())
                .take(80)
                .collect::<String>();
            let r = app.ai_runtime.as_mut().unwrap();
            if name.is_empty() {
                let _ = req
                    .reply
                    .send(Response::error(id, -32602, "clientInfo.name is required"));
                continue;
            }
            if r.pending.is_some() {
                let _ = req.reply.send(Response::error(
                    id,
                    -32000,
                    "Another connection is awaiting approval",
                ));
                continue;
            }
            if name == r.trusted {
                let mix_lens = initialize(req, r);
                app.state.ai.client = r.client.clone();
                if let Some(ticket) = mix_lens {
                    crate::mix_lens::revoke_mcp(app, ticket.job);
                }
                app.state.ai.status = "Remembered assistant reconnected.".into();
                app.invalidate();
            } else {
                app.state.ai.pending = name;
                r.pending = Some(req);
                open(app);
                app.invalidate();
            }
            continue;
        }
        let r = app.ai_runtime.as_mut().unwrap();
        if r.session.is_empty() || !secure_eq(&req.session, &r.session) {
            let _ = req.reply.send(denied(404));
            continue;
        }
        r.last = Instant::now();
        let result = match method {
            "notifications/initialized" | "notifications/cancelled" => {
                Response::result(id, json!({}))
            }
            "ping" => Response::result(id, json!({})),
            "tools/list" => Response::result(id, json!({"tools":crate::ai_commands::tools()})),
            "tools/call" => {
                if r.rate_start.elapsed() > Duration::from_secs(1) {
                    r.rate_start = Instant::now();
                    r.rate_count = 0;
                }
                r.rate_count += 1;
                if r.rate_count > 20 {
                    let _ = req.reply.send(Response::error(
                        id,
                        -32000,
                        "Too many commands; retry after one second",
                    ));
                    continue;
                }

                let name = req.rpc["params"]["name"].as_str().unwrap_or("");
                let args = &req.rpc["params"]["arguments"];
                let output = crate::ai_commands::call(app, name, args);
                app.state.ai.calls += 1;
                app.state.ai.mark_command(Instant::now());
                let (is_error, text) = match output {
                    Ok(v) => (false, v.to_string()),
                    Err(e) => (true, e),
                };
                Response::result(
                    id,
                    json!({"isError":is_error,"content":[{"type":"text","text":text}]}),
                )
            }
            _ => Response::error(id, -32601, "Unknown MCP method"),
        };
        let _ = req.reply.send(result);
    }
    if repaint_orb || app.state.ai.orb_active() {
        app.damage_rect(crate::views::dialog::mcp_orb_bounds(&app.state));
    }
}
/// MCP stdio adapter: starts no DAW, audio device or model. Credentials stay in the user's local profile.
pub fn bridge(args: &[String]) -> i32 {
    let Some(path) = args.first() else {
        eprintln!("Missing AQUILA connection file");
        return 2;
    };
    let input = std::io::stdin();
    let mut output = std::io::stdout();
    let mut session = String::new();
    let mut input = input.lock();
    loop {
        let mut line = String::new();
        match (&mut input).take((LIMIT + 1) as u64).read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
        if line.len() > LIMIT {
            return 2;
        }
        let rpc: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let id = rpc.get("id").cloned();
        let result = (|| -> Result<Option<Value>, String> {
            let text = std::fs::read_to_string(path)
                .map_err(|_| "Open AQUILA and enable AI control first.".to_string())?;
            let config: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            let url = config["url"].as_str().ok_or("Missing endpoint")?;
            if !url
                .strip_prefix("http://127.0.0.1:")
                .and_then(|s| s.strip_suffix("/mcp"))
                .and_then(|s| s.parse::<u16>().ok())
                .is_some_and(|p| p > 0)
            {
                return Err("Only a local AQUILA endpoint is allowed".into());
            }
            let mut request = ureq::AgentBuilder::new()
                .redirects(0)
                .timeout(Duration::from_secs(65))
                .build()
                .post(url)
                .set("Content-Type", "application/json")
                .set("Accept", "application/json, text/event-stream")
                .set(
                    "Authorization",
                    &format!(
                        "Bearer {}",
                        config["key"].as_str().ok_or("Missing connection key")?
                    ),
                )
                .set("MCP-Protocol-Version", VERSION);
            if !session.is_empty() {
                request = request.set("Mcp-Session-Id", &session);
            }
            let response=request.send_string(&line).map_err(|_|"AQUILA is off, disconnected, or needs approval. Open AI in AQUILA, then reconnect.".to_string())?;
            if let Some(s) = response.header("Mcp-Session-Id") {
                session = s.into();
            }
            if response.status() == 202 {
                return Ok(None);
            }
            let text = response.into_string().map_err(|e| e.to_string())?;
            let value = serde_json::from_str::<Value>(&text).map_err(|e| e.to_string())?;
            Ok(Some(value))
        })();
        let answer = match result {
            Ok(v) => v,
            Err(e) => id
                .as_ref()
                .map(|id| json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":e}})),
        };
        if id.is_some() {
            if let Some(answer) = answer {
                if writeln!(output, "{answer}")
                    .and_then(|_| output.flush())
                    .is_err()
                {
                    break;
                }
            }
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_commands::call;
    fn app() -> App {
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        a.state.dialogs.clear();
        a.state.pattern = 1;
        a
    }
    fn runtime(a: &mut App) -> (String, String) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/mcp", listener.local_addr().unwrap());
        let key = random().unwrap();
        a.ai_runtime = Some(serve(listener, key.clone()).unwrap());
        a.state.ai.enabled = true;
        (url, key)
    }
    fn request(
        url: String,
        key: String,
        session: String,
        rpc: Value,
        origin: bool,
    ) -> std::thread::JoinHandle<(u16, Value, String)> {
        std::thread::spawn(move || {
            let mut r = ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(5))
                .build()
                .post(&url)
                .set("Content-Type", "application/json")
                .set("Authorization", &format!("Bearer {key}"))
                .set("Mcp-Session-Id", &session);
            if origin {
                r = r.set("Origin", "https://example.com");
            }
            let response = match r.send_string(&rpc.to_string()) {
                Ok(r) => r,
                Err(ureq::Error::Status(_, r)) => r,
                Err(e) => panic!("{e} (sending {rpc}, origin {origin})"),
            };
            let status = response.status();
            let sid = response.header("Mcp-Session-Id").unwrap_or("").to_string();
            let text = response.into_string().unwrap();
            (
                status,
                serde_json::from_str(&text).unwrap_or(Value::Null),
                sid,
            )
        })
    }
    fn wait(a: &mut App, h: std::thread::JoinHandle<(u16, Value, String)>) -> (u16, Value, String) {
        let start = Instant::now();
        while !h.is_finished() {
            assert!(start.elapsed() < Duration::from_secs(6));
            tick(a);
            std::thread::sleep(Duration::from_millis(5));
        }
        h.join().unwrap()
    }
    fn init() -> Value {
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":VERSION,"clientInfo":{"name":"Test assistant","version":"1"}}})
    }
    #[test]
    fn ai_control_fragmented_initialize_waits_for_body() {
        let mut a = app();
        let (url, key) = runtime(&mut a);
        let address = url
            .strip_prefix("http://")
            .unwrap()
            .strip_suffix("/mcp")
            .unwrap();
        let mut stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let body = init().to_string();
        write!(
            stream,
            "POST /mcp HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {key}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            body.len(),
        )
        .unwrap();
        let receiver = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(65));
            stream.write_all(body.as_bytes()).unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).unwrap();
            response
        });
        let deadline = Instant::now() + Duration::from_secs(3);
        while a.state.ai.pending.is_empty() {
            tick(&mut a);
            assert!(!receiver.is_finished(), "connection closed before approval");
            assert!(Instant::now() < deadline, "approval request never arrived");
            std::thread::sleep(Duration::from_millis(5));
        }
        approve(&mut a, true);
        let response = receiver.join().unwrap();
        let (headers, body) = response.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("HTTP/1.1 200 OK\r\n"));
        let session = headers
            .lines()
            .find_map(|line| line.strip_prefix("Mcp-Session-Id: "))
            .unwrap();
        let response: Value = serde_json::from_str(body).unwrap();
        assert_eq!(response["result"]["protocolVersion"], VERSION);
        let h = request(
            url.clone(),
            key.clone(),
            session.into(),
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            false,
        );
        assert_eq!(wait(&mut a, h).0, 202);
        let h = request(
            url,
            key,
            session.into(),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
            false,
        );
        assert_eq!(
            wait(&mut a, h).1["result"]["tools"].as_array().unwrap().len(),
            crate::ai_commands::tools().len()
        );
    }
    #[test]
    fn ai_control_auth_approval_commands_and_revocation() {
        let mut a = app();
        assert!(a.ai_runtime.is_none());
        assert!(!a.state.ai.enabled);
        assert!(call(&mut a, "lemon_state", &json!({})).is_err());
        let (url, key) = runtime(&mut a);
        let h = request(url.clone(), "wrong".into(), "".into(), init(), false);
        assert_eq!(wait(&mut a, h).0, 401);
        let h = request(url.clone(), key.clone(), "".into(), init(), true);
        assert_eq!(wait(&mut a, h).0, 403);
        let h = request(url.clone(), key.clone(), "".into(), init(), false);
        let start = Instant::now();
        while a.state.ai.pending.is_empty() {
            tick(&mut a);
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(a.ai_runtime.as_ref().unwrap().session.is_empty());
        assert!(!h.is_finished());
        assert!(call(&mut a, "lemon_text", &json!({"key":"enter"})).is_err());
        approve(&mut a, false);
        assert!(wait(&mut a, h).1.get("error").is_some());
        a.state.dialogs.clear();
        let h = request(url.clone(), key.clone(), "".into(), init(), false);
        let start = Instant::now();
        while a.state.ai.pending.is_empty() {
            tick(&mut a);
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(5));
        }
        approve(&mut a, true);
        let (status, result, sid) = wait(&mut a, h);
        assert_eq!(status, 200);
        assert_eq!(result["result"]["protocolVersion"], VERSION);
        assert_eq!(sid.len(), 64);
        assert!(!a.modal_open());
        let rpc = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"lemon_transport","arguments":{"op":"tempo","value":123}}});
        let h = request(url.clone(), key.clone(), "wrong".into(), rpc.clone(), false);
        assert_eq!(wait(&mut a, h).0, 404);
        assert_ne!(a.state.tempo, 123.);
        assert!(a.state.ai.activity.is_none());
        let h = request(url.clone(), key.clone(), sid.clone(), rpc, false);
        let r = wait(&mut a, h);
        assert_eq!(r.1["result"]["isError"], false);
        assert_eq!(a.state.tempo, 123.);
        let first_command = a.state.ai.activity.as_ref().unwrap().last_command;
        let fade = a.state.ai.orb_frame(first_command + ORB_LINGER - ORB_FADE / 2).unwrap();
        assert!((fade.1 - 0.5).abs() < 0.001);
        assert!(a.state.ai.orb_frame(first_command + ORB_LINGER + ORB_FADE).is_none());
        let h = request(
            url.clone(),
            key.clone(),
            sid.clone(),
            json!({"jsonrpc":"2.0","id":3,"method":"tools/list"}),
            false,
        );
        assert_eq!(
            wait(&mut a, h).1["result"]["tools"]
                .as_array()
                .unwrap()
                .len(),
            crate::ai_commands::tools().len()
        );
        assert_eq!(a.state.ai.activity.as_ref().unwrap().last_command, first_command);
        open(&mut a);
        assert!(call(
            &mut a,
            "lemon_transport",
            &json!({"op":"tempo","value":140})
        )
        .is_err());
        assert_eq!(a.state.tempo, 123.);
        let stop = a.ai_runtime.as_ref().unwrap().stop.clone();
        disable(&mut a);
        assert!(stop.load(Ordering::Acquire));
        assert!(a.state.ai.activity.is_none());
        assert!(a.ai_runtime.is_none());
        assert!(call(
            &mut a,
            "lemon_transport",
            &json!({"op":"tempo","value":140})
        )
        .is_err());
        assert_eq!(a.state.tempo, 123.);
    }
    #[test]
    fn ai_control_mix_lens_ticket_requires_current_session_and_expires() {
        let mut a = app();
        runtime(&mut a);
        let args = json!({"op":"status","request_id":"2"});
        assert!(call(&mut a, "lemon_mix_lens", &args).is_err());
        let r = a.ai_runtime.as_mut().unwrap();
        r.session = "approved".into();
        r.mix_lens = Some(MixLensTicket {
            job: 2,
            expires: Instant::now() - Duration::from_secs(1),
        });
        assert!(call(&mut a, "lemon_mix_lens", &args).is_err());
        assert!(a.ai_runtime.as_ref().unwrap().mix_lens.is_none());
        a.ai_runtime.as_mut().unwrap().mix_lens = Some(MixLensTicket {
            job: 2,
            expires: Instant::now() + MIX_LENS_TTL,
        });
        a.ai_runtime.as_mut().unwrap().last = Instant::now() - Duration::from_secs(901);
        tick(&mut a);
        let r = a.ai_runtime.as_mut().unwrap();
        assert!(r.session.is_empty());
        assert!(r.mix_lens.is_none());

        r.session = "first-session".into();
        r.mix_lens = Some(MixLensTicket {
            job: 2,
            expires: Instant::now() + MIX_LENS_TTL,
        });
        let (reply, received) = mpsc::sync_channel(1);
        let old_ticket = initialize(Request {
            rpc: init(),
            session: String::new(),
            reply,
            deadline: Instant::now() + Duration::from_secs(1),
        }, r);
        assert_eq!(old_ticket.unwrap().job, 2);
        assert_eq!(received.try_recv().unwrap().session.as_deref(), Some(r.session.as_str()));
        assert_ne!(r.session, "first-session");
        assert!(check_mix_lens_ticket(&mut a, 2).is_err());
    }

    fn mix_lens_fixture() -> (App, tempfile::TempDir) {
        use os_engine::Sample;
        use os_model::{Arrangement, ChannelKind, ChannelSound, Clip, ClipSource};
        let mut a = app();
        let directory = tempfile::tempdir().unwrap();
        let mut project = crate::app::test_project();
        project.tempo = Some(120.0);
        let samples: Vec<f32> = (0..48_000)
            .map(|frame| (frame as f32 * std::f32::consts::TAU * 80.0 / 48_000.0).sin() * 0.25)
            .collect();
        let sample = Sample { rate: 48_000, right: samples.clone(), left: samples };
        let path = directory.path().join("kick-bass.wav");
        std::fs::write(&path, crate::export::pcm16_stereo(&sample).unwrap()).unwrap();
        for channel in &mut project.channels[..2] {
            channel.kind = ChannelKind::AudioClip;
            channel.sound.sampler_flags = Some(ChannelSound::AUDIO_CLIP_FLAGS);
            channel.sample_path = Some(path.to_string_lossy().into_owned());
            channel.volume = 1.0;
        }
        project.arrangements = vec![Arrangement {
            clips: vec![
                Clip::new(0, 192, 0, ClipSource::Channel(0)),
                Clip::new(0, 192, 1, ClipSource::Channel(1)),
            ],
            ..Default::default()
        }];
        a.state.tempo = 120.0;
        a.state.session.project = crate::locked::Locked::new(project);
        a.plugins.effects = crate::plugins::builtin_effects();
        (a, directory)
    }

    #[test]
    fn mixer_mix_lens_applies_one_step_and_reopens() {
        use crate::{dialog::DHit, history, mix_lens::Hit, mixer::{self, MCmd}};
        let (mut a, _samples) = mix_lens_fixture();
        a.state.session.project.playlist_loop = Some((0, 192));
        a.state.selected_mixer = 1;
        let original = a.state.project.clone();
        mixer::run(&mut a, MCmd::MixLens);
        let start = Instant::now();
        while a.mix_lens.busy() {
            crate::mix_lens::tick(&mut a);
            assert!(start.elapsed() < Duration::from_secs(15));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(a.state.project, original);
        a.act(crate::app::Action::Dlg(DHit::MixLens(Hit::Apply)));
        assert!(!a.modal_open(), "{:?}", a.state.message);
        assert!(a.state.project.mixer[1].send_levels.contains(&(2, 0.0)));
        assert_eq!(crate::project_plugins::slot_ports(&a.state.project, 2, 0), (0, 1));
        let saved = os_flp::project::create(&a.state.project).unwrap();
        let saved = os_flp::FlpFile::parse(&saved.to_bytes().unwrap()).unwrap();
        let restored = os_flp::project::load(&saved).unwrap();
        assert_eq!(crate::project_plugins::slot_ports(&restored, 2, 0), (0, 1));
        assert!(crate::project_plugins::slot_title(restored.mixer[2].slots[0].as_ref().unwrap()).contains("Spectral Duck"));
        assert!(history::undo(&mut a.state).is_some());
        assert_eq!(a.state.project, original);
        assert!(history::redo(&mut a.state).is_some());
        assert_eq!(crate::project_plugins::slot_ports(&a.state.project, 2, 0), (0, 1));
    }

    #[test]
    fn mixer_mix_lens_cancel_keeps_the_project_and_releases_the_renderer() {
        use crate::{dialog::DHit, mixer::{self, MCmd}};
        let (mut a, _samples) = mix_lens_fixture();
        a.state.session.project.playlist_loop = Some((0, 192));
        a.state.selected_mixer = 1;
        let original = a.state.project.clone();
        mixer::run(&mut a, MCmd::MixLens);
        assert!(a.mix_lens.busy());
        a.act(crate::app::Action::Dlg(DHit::Close));
        let start = Instant::now();
        while a.mix_lens.busy() {
            crate::mix_lens::tick(&mut a);
            assert!(start.elapsed() < Duration::from_secs(15));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!a.modal_open());
        assert_eq!(a.state.project, original);
    }

    #[test]
    fn ai_control_mix_lens_starts_polls_presents_and_rejects_stale_proposal() {
        let (mut a, _samples) = mix_lens_fixture();
        let (url, key) = runtime(&mut a);
        a.ai_runtime.as_mut().unwrap().trusted = "Test assistant".into();
        let h = request(url.clone(), key.clone(), String::new(), init(), false);
        let (_, _, session) = wait(&mut a, h);
        assert!(!session.is_empty());

        let rpc = json!({
            "jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"lemon_mix_lens","arguments":{
                "op":"analyze","source_track":1,"target_track":2,"start_tick":0,"end_tick":192
            }}
        });
        let h = request(url.clone(), key.clone(), "invalid".into(), rpc.clone(), false);
        assert_eq!(wait(&mut a, h).0, 404);
        let h = request(url, key, session, rpc, false);
        let (_, response, _) = wait(&mut a, h);
        assert_eq!(response["result"]["isError"], false, "{response}");
        let started: Value = serde_json::from_str(
            response["result"]["content"][0]["text"].as_str().unwrap(),
        ).unwrap();
        assert_eq!(started["status"], "running");
        let status = json!({"op":"status","request_id":started["request_id"]});
        let present = json!({"op":"present","request_id":started["request_id"]});
        let start = Instant::now();
        let ready = loop {
            crate::mix_lens::tick(&mut a);
            let result = call(&mut a, "lemon_mix_lens", &status).unwrap();
            if result["status"] != "running" {
                break result;
            }
            assert!(start.elapsed() < Duration::from_secs(15));
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(ready["status"], "ready", "{ready}");
        assert!(ready.get("audio").is_none());
        assert!(ready.get("path").is_none());
        assert_eq!(call(&mut a, "lemon_mix_lens", &present).unwrap()["status"], "presented");
        assert!(matches!(a.state.dialogs.last().map(|d| &d.body), Some(Body::MixLens(_))));
        assert!(call(&mut a, "lemon_text", &json!({"key":"enter"})).is_err());
        a.state.session.project.mixer[1].routes.clear();
        let stale = call(&mut a, "lemon_mix_lens", &status);
        assert!(stale.is_err() || stale.unwrap()["status"] == "stale");
        assert!(call(&mut a, "lemon_mix_lens", &present).is_err());
        disable(&mut a);
        assert!(call(&mut a, "lemon_mix_lens", &status).is_err());
    }

    #[test]
    fn ai_control_edit_undo_validation_and_roundtrip() {
        let mut a = app();
        runtime(&mut a);
        let before = a.state.project.clone();
        call(
            &mut a,
            "lemon_notes",
            &json!({"op":"add","row":0,"position":96,"length":48,"key":60,"velocity":100}),
        )
        .unwrap();
        assert_eq!(a.state.project.pattern(1).unwrap().notes.len(), 1);
        assert!(call(
            &mut a,
            "lemon_notes",
            &json!({"op":"add","row":0,"position":96,"length":0,"key":60,"velocity":100})
        )
        .is_err());
        call(&mut a, "lemon_history", &json!({"op":"undo"})).unwrap();
        assert_eq!(a.state.project, before);
        call(&mut a, "lemon_history", &json!({"op":"redo"})).unwrap();
        assert_eq!(a.state.project.pattern(1).unwrap().notes[0].key, 60);
        call(&mut a,"lemon_clips",&json!({"op":"add","source_kind":"pattern","source":1,"track":2,"position":0,"length":192})).unwrap();
        call(
            &mut a,
            "lemon_clips",
            &json!({"op":"move","index":0,"track":3,"position":96}),
        )
        .unwrap();
        assert_eq!(crate::playlist::clips(&a.state)[0].track, 3);
        a.state.mixer.sel.push(2);
        call(
            &mut a,
            "lemon_mixer",
            &json!({"op":"sidechain","track":1,"destination":3}),
        )
        .unwrap();
        assert!(a.state.project.mixer[1].routes.contains(&3));
        assert!(!a.state.project.mixer[2].routes.contains(&3));
        call(
            &mut a,
            "lemon_mixer",
            &json!({"op":"volume","track":1,"value":0.6}),
        )
        .unwrap();
        assert_eq!(a.state.project.mixer[1].volume, Some(0.6));
        assert!(call(
            &mut a,
            "lemon_mixer",
            &json!({"op":"volume","track":1,"value":2.})
        )
        .is_err());
        let bytes = os_flp::project::create(&a.state.project)
            .unwrap()
            .to_bytes()
            .unwrap();
        let loaded = os_flp::project::load(&os_flp::FlpFile::parse(&bytes).unwrap()).unwrap();
        assert_eq!(loaded.pattern(1).unwrap().notes[0].key, 60);
        assert_eq!(loaded.arrangement().unwrap().clips[0].track, 3);
        assert!((loaded.mixer[1].volume.unwrap() - 0.6).abs() < 0.001);
        disable(&mut a);
    }
    #[test]
    fn ai_control_expired_requests_and_rate_limit() {
        let mut a = app();
        runtime(&mut a);
        let (tx, rx) = mpsc::sync_channel(8);
        a.ai_runtime.as_mut().unwrap().rx = rx;
        a.ai_runtime.as_mut().unwrap().session = "session".into();
        let request = |deadline| {
            let (reply, rx) = mpsc::sync_channel(1);
            (
                Request {
                    rpc: json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"lemon_transport","arguments":{"op":"tempo","value":99}}}),
                    session: "session".into(),
                    reply,
                    deadline,
                },
                rx,
            )
        };
        let (req, _) = request(Instant::now() - Duration::from_secs(1));
        tx.send(req).unwrap();
        tick(&mut a);
        assert_ne!(a.state.tempo, 99.);
        a.ai_runtime.as_mut().unwrap().rate_count = 20;
        let (req, rx) = request(Instant::now() + Duration::from_secs(10));
        tx.send(req).unwrap();
        tick(&mut a);
        assert!(rx.recv().unwrap().body.get("error").is_some());
        assert_ne!(a.state.tempo, 99.);
        let (req, _) = request(Instant::now() + Duration::from_secs(10));
        tx.send(req).unwrap();
        disable(&mut a);
        tick(&mut a);
        assert_ne!(a.state.tempo, 99.);
    }
    #[test]
    fn ai_control_studio_batch_curve_and_flow() {
        let mut a = app();
        runtime(&mut a);
        let batch = "lemon_edit_batch";
        let old = a.state.project.clone();
        let edits = json!([{"kind":"volume","track":1,"value":0.5},{"kind":"create","track":2,"start_tick":0,"end_tick":384,"points":[{"beat":0,"value":0.2},{"beat":1,"value":0.8,"mode":"Hold"}]}]);
        let preview = call(&mut a, batch, &json!({"op":"preview","edits":edits})).unwrap();
        assert_eq!(a.state.project, old);
        let apply = json!({"op":"apply","token":preview["token"]});
        let applied = call(&mut a, batch, &apply).unwrap();
        assert!(call(&mut a, batch, &apply).is_err());
        let channel = applied["created_channels"][0].as_u64().unwrap() as u16;
        let after = a.state.project.clone();
        crate::history::undo(&mut a.state);
        assert_eq!(a.state.project, old);
        crate::history::redo(&mut a.state);
        assert_eq!(a.state.project, after);
        let preview=call(&mut a,batch,&json!({"op":"preview","edits":[{"kind":"curve","channel":channel,"start_beat":1,"end_beat":1,"points":[{"beat":1,"value":0.4,"mode":"Smooth","tension":0.25}]}]})).unwrap();
        call(
            &mut a,
            batch,
            &json!({"op":"apply","token":preview["token"]}),
        )
        .unwrap();
        let curve = a
            .state
            .project
            .automations
            .iter()
            .find(|v| v.channel == channel)
            .unwrap();
        assert_eq!(curve.points[0].value, 0.2);
        assert_eq!(curve.points[1].mode, os_model::AutoMode::Smooth);
        let flow = call(&mut a, "lemon_signal_flow", &json!({"track":1})).unwrap();
        assert_eq!(flow["nodes"][0]["fader"], 0.5);
        assert!(
            call(
                &mut a,
                "lemon_measure",
                &json!({"op":"start","tracks":[1],"start_tick":12,"end_tick":3})
            )
            .is_err()
        );
        let preview = call(&mut a, batch, &json!({"op":"preview","edits":edits})).unwrap();
        a.state.project.mixer[1].volume = Some(0.7);
        assert!(
            call(
                &mut a,
                batch,
                &json!({"op":"apply","token":preview["token"]})
            )
            .is_err()
        );
    }
    /// Integration host for exercising the installed stdio adapter using a synthetic project.
    #[test]
    #[ignore = "needs an isolated profile, a generated tone, a third-party VST3 and an MCP client"]
    fn ai_control_external_client_fixture() {
        use crate::plugin_db::{Cache, Found, Mode, sweep};
        let folder = PathBuf::from(std::env::var_os("ML_MCP_QA_DIR").unwrap());
        let path = PathBuf::from(std::env::var_os("ML_MCP_QA_PLUGIN").unwrap());
        let mut a = app();
        a.state.project.channels[0].kind = os_model::ChannelKind::AudioClip;
        a.state.project.channels[0].sample_path =
            Some(folder.join("tone.wav").to_string_lossy().into_owned());
        a.state.project.channels[0].sound.sampler_flags =
            Some(os_model::ChannelSound::AUDIO_CLIP_FLAGS);
        a.state.project.arrangements.push(os_model::Arrangement {
            clips: vec![os_model::Clip::new(
                0,
                384,
                0,
                os_model::ClipSource::Channel(0),
            )],
            ..Default::default()
        });
        let cache = sweep(
            &[Found {
                path: path.clone(),
                format: os_host::Format::Vst3,
            }],
            &Cache::default(),
            Mode::All,
            false,
            1,
            &crate::plugin_scan::scan_here,
            &|_, _, _| {},
        );
        let profile = os_paths::user_dir().unwrap();
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::write(
            profile.join("plugin_cache.json"),
            serde_json::to_vec(&cache).unwrap(),
        )
        .unwrap();
        a.plugins.merge(&cache);
        let i = a
            .plugins
            .available
            .iter()
            .position(|v| v.desc.path == path)
            .unwrap();
        let name = a.plugins.available[i].desc.name.clone();
        let row = crate::app::add_plugin_channel(&mut a.state.project, &name);
        a.plugins.create(row, i).unwrap();
        a.state.hosted_rows.push(row);
        let project = a.state.project.clone();
        crate::workspace_visibility::toggle("visible_mcp-studio-tools");
        assert!(crate::ai_commands::tools().iter().all(|tool| tool["name"] != "lemon_edit_batch"));
        assert!(call(&mut a, "lemon_signal_flow", &json!({"track":1})).is_err());
        crate::workspace_visibility::toggle("visible_mcp-studio-tools");
        assert_eq!(a.state.project, project);
        a.params_tick();
        a.sync_live();
        enable(&mut a);
        let deadline = Instant::now() + Duration::from_secs(120);
        while !folder.join("finish").exists() {
            assert!(Instant::now() < deadline, "External test client timed out");
            tick(&mut a);
            if a.state.ai.pending == "ML Studio integration check" {
                approve(&mut a, true);
            }
            crate::mix_assistant::tick(&mut a);
            std::thread::sleep(Duration::from_millis(4));
        }
        a.save_to(folder.join("verified.lmn"));
        disable(&mut a);
    }

    #[test]
    fn ai_control_toolbar_dialog_and_command_discovery() {
        let mut a = app();
        let mut canvas = os_ui::Canvas::new(1280, 720, 1.).unwrap();
        a.paint(&mut canvas, None);
        assert!(a.hits.iter().any(|h| h.action == Action::Ai));
        assert!(a.ai_runtime.is_none());
        open(&mut a);
        a.paint(&mut canvas, None);
        assert!(a
            .hits
            .iter()
            .any(|h| h.action == Action::Dlg(crate::dialog::DHit::AiEnable)));
        if let Ok(p) = std::env::var("LEMON_AI_SHOT") {
            canvas.pixmap.save_png(std::path::Path::new(&p)).unwrap();
        }
        runtime(&mut a);
        let controls = call(&mut a, "lemon_controls", &json!({})).unwrap();
        assert!(!controls.to_string().contains("AiEnable"));
        assert!(call(&mut a, "lemon_text", &json!({"key":"escape"})).is_err());
        a.state.dialogs.clear();
        call(&mut a, "lemon_menu", &json!({"kind":"main","index":0})).unwrap();
        a.paint(&mut canvas, None);
        let controls = call(&mut a, "lemon_controls", &json!({})).unwrap();
        assert!(
            controls["controls"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["label"].as_str().unwrap().contains("Save")),
            "{controls}"
        );
        call(
            &mut a,
            "lemon_transport",
            &json!({"op":"tempo","value":110}),
        )
        .unwrap();
        assert!(call(
            &mut a,
            "lemon_action",
            &json!({"id":controls["controls"][0]["id"]})
        )
        .is_err());
        disable(&mut a);
    }

    #[test]
    fn mcp_setup_uses_aquila_branding_and_keeps_adapter_flag() {
        let setup = include_str!("../assets/ai-setup.txt");
        assert!(setup.contains("AQUILA AI CONTROL"));
        assert!(!setup.to_ascii_lowercase().contains("ml studio"));
        let config = setup_config(std::path::Path::new("aquila"), std::path::Path::new("connection.json"));
        assert!(config["mcpServers"].get("aquila").is_some());
        assert!(config["mcpServers"].get("ml-studio").is_none());
        assert_eq!(config["mcpServers"]["aquila"]["args"][0], "--ai-mcp");
        assert_eq!(config["mcpServers"]["aquila"]["args"][1], "connection.json");
    }
}
