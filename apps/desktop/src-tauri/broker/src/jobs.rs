//! Background jobs (SOP p. 8): bounded, tracked work that runs while the
//! user does other things and reports its first meaningful change. A job
//! never takes the foreground input lease, so it can't click, type or take
//! focus. Output is kept in memory only (last lines), never logged.

use crate::cancel::CancelToken;
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

pub struct Job {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub cancel: CancelToken,
    pub started: Instant,
    pub state: Mutex<String>,
    pub last_signal: Mutex<Option<String>>,
    pub output: Mutex<VecDeque<String>>,
    pub child: Mutex<Option<Child>>,
    pub pid: Mutex<Option<u32>>,
    pub url: Mutex<Option<String>>,
    pub ready: AtomicBool,
}

impl Job {
    pub fn new(id: String, kind: &str, title: String, cancel: CancelToken) -> Self {
        Job {
            id,
            kind: kind.into(),
            title,
            cancel,
            started: Instant::now(),
            state: Mutex::new("running".into()),
            last_signal: Mutex::new(None),
            output: Mutex::new(VecDeque::new()),
            child: Mutex::new(None),
            pid: Mutex::new(None),
            url: Mutex::new(None),
            ready: AtomicBool::new(false),
        }
    }

    pub fn running(&self) -> bool {
        *self.state.lock() == "running"
    }

    pub fn push_line(&self, line: &str) {
        let mut o = self.output.lock();
        o.push_back(line.chars().take(300).collect());
        while o.len() > 60 {
            o.pop_front();
        }
    }

    pub fn last_line(&self) -> Option<String> {
        self.output.lock().iter().rev().find(|l| !l.trim().is_empty()).cloned()
    }

    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }

    pub fn set_ready(&self) -> bool {
        !self.ready.swap(true, Ordering::SeqCst)
    }
}

/// A local development address printed by a project script.
pub fn local_url(line: &str) -> Option<String> {
    static RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(https?://(?:localhost|127\.0\.0\.1|\[::1\]|0\.0\.0\.0):\d{2,5}[^\s]*)").unwrap());
    RE.captures(line).map(|c| c[1].replace("0.0.0.0", "localhost").trim_end_matches(['.', ',', ')']).to_string())
}

/// Does something accept TCP connections at the URL's host:port?
pub fn responds(url: &str) -> bool {
    let Some(rest) = url.split("://").nth(1) else { return false };
    let hostport = rest.split('/').next().unwrap_or("");
    let addr = hostport.replace("localhost", "127.0.0.1");
    use std::net::ToSocketAddrs;
    let Ok(mut it) = addr.to_socket_addrs() else { return false };
    it.next().map(|a| std::net::TcpStream::connect_timeout(&a, std::time::Duration::from_millis(400)).is_ok()).unwrap_or(false)
}

/// npm's launcher found on PATH (shown in the trusted review before use).
pub fn find_npm() -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join("npm.cmd")).find(|p| p.is_file())
}

/// Script names a project's package.json declares.
pub fn package_scripts(folder: &std::path::Path) -> Result<Vec<String>, String> {
    let raw = std::fs::read_to_string(folder.join("package.json")).map_err(|_| "this project has no package.json".to_string())?;
    let v: serde_json::Value = serde_json::from_str(&raw).map_err(|_| "package.json is not valid JSON".to_string())?;
    Ok(v.get("scripts").and_then(|s| s.as_object()).map(|m| m.keys().cloned().collect()).unwrap_or_default())
}

pub fn valid_script_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_from_output() {
        assert_eq!(local_url("  Local:   http://localhost:5173/").as_deref(), Some("http://localhost:5173/"));
        assert_eq!(local_url("listening on http://0.0.0.0:3000.").as_deref(), Some("http://localhost:3000"));
        assert_eq!(local_url("see https://example.com:443"), None);
    }

    #[test]
    fn script_names() {
        assert!(valid_script_name("dev"));
        assert!(valid_script_name("build:prod"));
        assert!(!valid_script_name("dev && del"));
        assert!(!valid_script_name("a b"));
    }

    #[test]
    fn responds_to_listener() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        assert!(responds(&format!("http://localhost:{port}/")));
        drop(l);
        assert!(!responds(&format!("http://localhost:{port}/")));
    }
}
