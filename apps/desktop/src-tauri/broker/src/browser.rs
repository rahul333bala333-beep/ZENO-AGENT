//! Client for ZENO's automation browser worker (`zeno_assistant.browser`,
//! Playwright on the installed Microsoft Edge with a dedicated profile).
//! Started on first use, one JSON line per request, bounded waits, and no
//! inherited handles. Policy (site grants, reviews) is applied by the
//! broker before a request is sent; the worker enforces the allowed sites
//! again on every page navigation.

use parking_lot::Mutex;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

/// The broker's view: send one request, get its answer.
pub type BrowserFn = Arc<dyn Fn(Value) -> Result<Value, String> + Send + Sync>;

struct Proc {
    child: Child,
    stdin: ChildStdin,
    rx: mpsc::Receiver<String>,
}

pub struct Worker {
    program: PathBuf,
    args: Vec<String>,
    cwd: PathBuf,
    profile: PathBuf,
    proc: Mutex<Option<Proc>>,
    next: Mutex<u64>,
}

impl Worker {
    /// `args` run the module, e.g. `["-m", "zeno_assistant.browser"]`.
    pub fn new(program: PathBuf, args: Vec<String>, cwd: PathBuf, profile: PathBuf) -> Arc<Self> {
        Arc::new(Worker { program, args, cwd, profile, proc: Mutex::new(None), next: Mutex::new(1) })
    }

    fn spawn(&self) -> Result<Proc, String> {
        let mut cmd = Command::new(&self.program);
        cmd.args(&self.args).arg(&self.profile).current_dir(&self.cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        cmd.env("PYTHONUTF8", "1");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW (the browser itself is visible)
        }
        let mut child = cmd.spawn().map_err(|e| format!("the browser helper didn't start: {e}"))?;
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Proc { child, stdin, rx })
    }

    /// One request; the worker is (re)started when needed.
    pub fn call(&self, mut req: Value, timeout: Duration) -> Result<Value, String> {
        let id = {
            let mut n = self.next.lock();
            *n += 1;
            *n
        };
        req["id"] = json!(id);
        let mut g = self.proc.lock();
        let alive = g.as_mut().map(|p| p.child.try_wait().ok().flatten().is_none()).unwrap_or(false);
        if !alive {
            *g = Some(self.spawn()?);
        }
        let p = g.as_mut().unwrap();
        let line = serde_json::to_string(&req).map_err(|e| e.to_string())? + "\n";
        if p.stdin.write_all(line.as_bytes()).and_then(|_| p.stdin.flush()).is_err() {
            *g = None;
            return Err("the browser helper stopped; try again".into());
        }
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            match p.rx.recv_timeout(left) {
                Ok(l) => {
                    let v: Value = serde_json::from_str(&l).unwrap_or(Value::Null);
                    if v["id"] == json!(id) {
                        return Ok(v);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => return Err("the browser didn't answer in time".into()),
                Err(_) => {
                    *g = None;
                    return Err("the browser helper stopped".into());
                }
            }
        }
    }

    pub fn running(&self) -> bool {
        self.proc.lock().as_mut().map(|p| p.child.try_wait().ok().flatten().is_none()).unwrap_or(false)
    }

    pub fn quit(&self) {
        if let Some(mut p) = self.proc.lock().take() {
            let _ = p.stdin.write_all(b"{\"op\":\"quit\",\"id\":0}\n");
            let _ = p.stdin.flush();
            std::thread::sleep(Duration::from_millis(300));
            let _ = p.child.kill();
        }
    }

    /// As the broker hook.
    pub fn as_fn(self: &Arc<Self>) -> BrowserFn {
        let me = self.clone();
        Arc::new(move |req: Value| {
            let t = if req["op"] == "download" { 90 } else { 40 };
            me.call(req, Duration::from_secs(t))
        })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.quit();
    }
}
