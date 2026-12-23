//! Opt-in installation statistics. Only the interactive application starts the worker.
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

use crate::prefs::{self, Check};

pub const ENABLED: Check = Check {
    key: "usage_reporting_opt_in",
    label: "Share usage statistics",
    default: false,
};
pub const VISIBILITY: &str = "visible_usage-reporting";
const ENDPOINT: &str = "https://michaellanemusic.de/ml-studio/components/usage/check-in.php";
const INTERVAL: Duration = Duration::from_secs(120);
static WORKER: OnceLock<thread::Thread> = OnceLock::new();

pub fn preference_changed() {
    if let Some(worker) = WORKER.get() {
        worker.unpark();
    } else if prefs::check(&ENABLED) {
        WORKER.get_or_init(|| thread::spawn(run).thread().clone());
    }
}

fn run() {
    let agent = ureq::AgentBuilder::new().redirects(0).timeout(Duration::from_secs(7)).build();
    loop {
        if prefs::check(&ENABLED) {
            if let Some(dir) = os_paths::user_dir() {
                let _ = report(&dir, &agent, ENDPOINT, || prefs::check(&ENABLED));
            }
            thread::park_timeout(INTERVAL);
        } else {
            thread::park();
        }
    }
}

fn stored_id(path: &Path) -> io::Result<String> {
    let id = fs::read_to_string(path)?;
    if id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        Ok(id)
    } else {
        Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid usage ID"))
    }
}

fn identity(dir: &Path) -> io::Result<String> {
    let path = dir.join("usage-reporting.id");
    match stored_id(&path) {
        Ok(id) => return Ok(id),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    fs::create_dir_all(dir)?;
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|_| io::Error::other("Random ID unavailable"))?;
    let id: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(id.as_bytes())?;
    match file.persist_noclobber(&path) {
        Ok(_) => Ok(id),
        Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => stored_id(&path),
        Err(e) => Err(e.error),
    }
}

fn report(dir: &Path, agent: &ureq::Agent, endpoint: &str, enabled: impl Fn() -> bool) -> Result<(), Box<dyn std::error::Error>> {
    if !enabled() { return Ok(()); }
    let id = identity(dir)?;
    let platform = match std::env::consts::OS {
        "windows" => "windows-x64",
        "linux" => "linux-x64",
        "macos" if cfg!(target_arch = "aarch64") => "mac-arm64",
        "macos" => "mac-x86_64",
        _ => return Ok(()),
    };
    let data = serde_json::json!({"id": id, "platform": platform, "build": crate::updates::VERSION});
    if enabled() {
        agent.post(endpoint).set("Content-Type", "application/json").send_string(&data.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::{BufRead, BufReader, Read}, net::TcpListener};
    #[test]
    fn usage_consent_identity_and_transmitted_fields() {
        assert!(!ENABLED.default);
        let temp = tempfile::tempdir().unwrap();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", server.local_addr().unwrap());
        let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(3)).build();
        report(temp.path(), &agent, &endpoint, || false).unwrap();
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
        let receiver = thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            let mut reader = BufReader::new(&socket);
            let mut length = 0;
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 0 && !line.trim().is_empty() {
                if let Some(n) = line.to_lowercase().strip_prefix("content-length:") { length = n.trim().parse().unwrap(); }
                line.clear();
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            socket.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n").unwrap();
            serde_json::from_slice::<serde_json::Value>(&body).unwrap()
        });
        report(temp.path(), &agent, &endpoint, || true).unwrap();
        let payload = receiver.join().unwrap();
        assert_eq!(payload.as_object().unwrap().len(), 3);
        assert_eq!(payload["id"], identity(temp.path()).unwrap());
        assert_eq!(payload["build"], crate::updates::VERSION);
        assert!(payload["platform"].as_str().is_some_and(|s| !s.is_empty()));
        assert!(report(temp.path(), &agent, &endpoint, || false).is_ok());
    }
}
