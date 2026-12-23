//! Private child-process pipe to the Python assistant sidecar
//! (workers/assistant): local Faster-Whisper transcription and optional
//! schema-constrained planning. One JSON object per line, request IDs,
//! 1 MiB line limit, per-request timeouts. Replies for requests that are no
//! longer pending (cancelled / timed out) are ignored.

use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

pub const MAX_LINE: usize = 1024 * 1024;

#[derive(Debug, Clone, Serialize, Default)]
pub struct SpeechStatus {
    pub available: bool,
    pub engine: Option<String>,
    pub reason: Option<String>,
    pub languages: Vec<String>,
    /// "pending" until the model is loaded and has decoded once, then "ready".
    pub warm_up: Option<String>,
    /// e.g. "cuda/float16" or "cpu/int8".
    pub device: Option<String>,
    pub warm_ms: Option<u64>,
    /// Why a present GPU was not used (missing CUDA libraries, ...).
    pub gpu_fallback: Option<String>,
    /// {"tamil_voice": bool, "reason": …}
    pub tts: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct Transcript {
    pub text: String,
    pub detected_language: String,
    pub language_probability: f64,
    /// Engine decode time only.
    pub decode_ms: u64,
    /// Time the request waited behind other work in the sidecar.
    pub queued_ms: u64,
    /// Round trip seen by the broker (pipe + queue + decode).
    pub round_trip_ms: u64,
    pub audio_ms: u64,
    pub device: String,
    /// Whisper's no-speech probability (highest over the segments).
    pub no_speech_prob: f64,
    /// Lowest average token log-probability over the segments.
    pub avg_logprob: f64,
    /// Set by the engine's quality gate ("no speech", "unclear"): the text
    /// is not trusted and must never run as a command.
    pub rejected: Option<String>,
}

#[derive(Default)]
pub struct Sidecar {
    child: Mutex<Option<Child>>,
    stdin: Mutex<Option<ChildStdin>>,
    pending: Arc<Mutex<HashMap<String, mpsc::Sender<Value>>>>,
    status: Mutex<SpeechStatus>,
}

fn request_id() -> String {
    use rand::RngCore;
    let mut b = [0u8; 16];
    rand::rng().fill_bytes(&mut b);
    format!("req_{}", hex::encode(b))
}

/// The private environment the first-run wizard provisions for installed
/// builds: %LOCALAPPDATA%\ZENO\assistant\.venv (the package is installed
/// into it, so it runs isolated with `-I`).
pub fn provisioned_python() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    Some(base.join("ZENO").join("engine").join(".venv").join("Scripts").join("python.exe"))
}

/// How the provisioned Python runs the engine: the code shipped with *this*
/// version of the app when it is there, so an upgrade also upgrades the engine
/// (setup only provides Python, libraries and models). `-B`: write nothing
/// into the program folder. Else the copy setup installed.
fn engine_args(resource_dir: Option<&Path>) -> Vec<String> {
    const RUN: &str = "import runpy,sys; m=sys.argv.pop(1); sys.path.insert(0,sys.argv.pop(1)); runpy.run_module(m,run_name='__main__',alter_sys=True)";
    match resource_dir.map(|r| r.join("assistant")).filter(|d| d.join("zeno_assistant").join("__main__.py").exists()) {
        Some(d) => {
            let d = d.display().to_string();
            vec!["-I".into(), "-B".into(), "-c".into(), RUN.into(), "zeno_assistant".into(), d.strip_prefix(r"\\?\").unwrap_or(&d).to_string()]
        }
        None => vec!["-I".into(), "-m".into(), "zeno_assistant".into()],
    }
}

/// Locate the sidecar. Order: ZENO_ASSISTANT_PYTHON env var, the
/// provisioned environment of an installed build, the developer venv in
/// the repository (only exists on a development PC), a packaged
/// `zeno-assistant.exe` next to the app.
pub fn locate(resource_dir: Option<&Path>) -> Option<(PathBuf, Vec<String>, PathBuf)> {
    let worker_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../workers/assistant");
    if let Some(py) = std::env::var_os("ZENO_ASSISTANT_PYTHON") {
        return Some((PathBuf::from(py), vec!["-I".into(), "-m".into(), "zeno_assistant".into()], worker_dir));
    }
    if let Some(py) = provisioned_python().filter(|p| p.exists()) {
        let cwd = py.parent().and_then(|p| p.parent()).and_then(|p| p.parent()).map(Path::to_path_buf).unwrap_or_else(std::env::temp_dir);
        return Some((py, engine_args(resource_dir), cwd));
    }
    let venv = worker_dir.join(".venv").join("Scripts").join("python.exe");
    if venv.exists() {
        return Some((venv, vec!["-m".into(), "zeno_assistant".into()], worker_dir));
    }
    if let Some(rd) = resource_dir {
        let exe = rd.join("zeno-assistant").join("zeno-assistant.exe");
        if exe.exists() {
            let cwd = exe.parent().unwrap().to_path_buf();
            return Some((exe, vec![], cwd));
        }
    }
    None
}

impl Sidecar {
    pub fn unavailable(reason: &str) -> Arc<Self> {
        let s = Sidecar::default();
        *s.status.lock() = SpeechStatus { available: false, reason: Some(reason.into()), ..Default::default() };
        Arc::new(s)
    }

    pub fn status(&self) -> SpeechStatus {
        self.status.lock().clone()
    }

    pub fn start(program: &Path, args: &[String], cwd: &Path, audio_dir: &Path) -> Arc<Self> {
        let mut cmd = Command::new(program);
        cmd.args(args).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        // Keep the model offline unless the user provisions it explicitly, and
        // confine audio reads to the broker's private clip directory.
        cmd.env("HF_HUB_OFFLINE", "1").env("PYTHONUTF8", "1").env("ZENO_AUDIO_DIR", audio_dir);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => return Self::unavailable(&format!("could not start the speech engine: {e}")),
        };
        let stdout = child.stdout.take().expect("piped stdout");
        let stdin = child.stdin.take().expect("piped stdin");
        let s = Arc::new(Sidecar {
            child: Mutex::new(Some(child)),
            stdin: Mutex::new(Some(stdin)),
            pending: Arc::new(Mutex::new(HashMap::new())),
            status: Mutex::new(SpeechStatus::default()),
        });
        let pending = s.pending.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = Vec::new();
                let n = match (&mut reader).take(MAX_LINE as u64 + 1).read_until(b'\n', &mut line) {
                    Ok(n) => n,
                    Err(_) => break,
                };
                if n == 0 {
                    break;
                }
                if line.len() > MAX_LINE {
                    // Oversized message: drop it and resynchronise on the next newline.
                    let mut sink = Vec::new();
                    let _ = reader.read_until(b'\n', &mut sink);
                    continue;
                }
                let Ok(v) = serde_json::from_slice::<Value>(&line) else { continue };
                if v.get("v").and_then(|x| x.as_i64()) != Some(1) {
                    continue;
                }
                let Some(id) = v.get("request_id").and_then(|x| x.as_str()) else { continue };
                if let Some(tx) = pending.lock().remove(id) {
                    let _ = tx.send(v);
                } // else: late reply for a cancelled/timed-out request -> ignored
            }
        });
        // Handshake.
        match s.request(json!({"type": "hello"}), Duration::from_secs(30)) {
            Ok(v) if v["type"] == "hello_ok" => {
                let caps = &v["capabilities"];
                let available = caps["speech"].as_bool().unwrap_or(false);
                *s.status.lock() = SpeechStatus {
                    available,
                    engine: caps["engine"].as_str().map(String::from),
                    reason: caps["reason"].as_str().map(String::from),
                    languages: caps["languages"]
                        .as_array()
                        .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                        .unwrap_or_default(),
                    warm_up: caps["warm_up"].as_str().map(String::from),
                    device: caps["device"].as_str().map(String::from),
                    tts: caps["tts"].clone(),
                    ..Default::default()
                };
            }
            Ok(v) => {
                *s.status.lock() = SpeechStatus { reason: Some(format!("unexpected handshake: {}", v["type"])), ..Default::default() }
            }
            Err(e) => *s.status.lock() = SpeechStatus { reason: Some(format!("speech engine did not answer: {e}")), ..Default::default() },
        }
        s
    }

    pub fn request(&self, mut msg: Value, timeout: Duration) -> Result<Value, String> {
        let id = request_id();
        msg["v"] = json!(1);
        msg["request_id"] = json!(id.clone());
        let line = serde_json::to_string(&msg).map_err(|e| e.to_string())?;
        if line.len() > MAX_LINE {
            return Err("request too large".into());
        }
        let (tx, rx) = mpsc::channel();
        self.pending.lock().insert(id.clone(), tx);
        {
            let mut g = self.stdin.lock();
            let Some(stdin) = g.as_mut() else {
                self.pending.lock().remove(&id);
                return Err("speech engine not running".into());
            };
            if stdin.write_all(line.as_bytes()).and_then(|_| stdin.write_all(b"\n")).and_then(|_| stdin.flush()).is_err() {
                self.pending.lock().remove(&id);
                return Err("speech engine pipe closed".into());
            }
        }
        match rx.recv_timeout(timeout) {
            Ok(v) => {
                if v["type"] == "error" {
                    Err(v["error"].as_str().unwrap_or("error").to_string())
                } else {
                    Ok(v)
                }
            }
            Err(_) => {
                self.pending.lock().remove(&id);
                let _ = self.cancel(&id);
                Err("timed out".into())
            }
        }
    }

    fn cancel(&self, id: &str) -> Result<(), String> {
        let line = serde_json::to_string(&json!({"v":1,"request_id": id, "type":"cancel"})).unwrap();
        let mut g = self.stdin.lock();
        if let Some(stdin) = g.as_mut() {
            let _ = stdin.write_all(line.as_bytes());
            let _ = stdin.write_all(b"\n");
            let _ = stdin.flush();
        }
        Ok(())
    }

    /// Drop every pending request (Stop): their late replies will be ignored.
    pub fn cancel_all(&self) {
        let ids: Vec<String> = self.pending.lock().drain().map(|(k, _)| k).collect();
        for id in ids {
            let _ = self.cancel(&id);
        }
    }

    /// Block until the model is loaded and warmed up (the sidecar queues this
    /// behind its warm-up), then record the device in the status.
    pub fn wait_warm(&self) {
        if !self.status().available {
            return;
        }
        if let Ok(v) = self.request(json!({"type":"warm"}), Duration::from_secs(180)) {
            let caps = &v["capabilities"];
            let mut st = self.status.lock();
            st.warm_up = caps["warm_up"].as_str().map(String::from);
            st.device = caps["device"].as_str().map(String::from);
            st.warm_ms = caps["warm_ms"].as_u64();
            st.gpu_fallback = caps["fallback"].as_str().map(String::from);
        }
    }

    /// Keep the GPU clocked up while the user speaks (no-op on CPU).
    pub fn keep_warm(&self, ms: u64) {
        if self.status().available {
            let _ = self.request(json!({"type":"warm","timeout_ms": ms.clamp(100, 20000)}), Duration::from_secs(2));
        }
    }

    /// Transcribe an in-memory WAV clip. The audio never touches the disk:
    /// it goes base64-encoded over the private pipe.
    pub fn transcribe_b64(&self, wav_b64: &str, language: &str, mode: &str, hotwords: Option<&str>) -> Result<Transcript, String> {
        if !self.status().available {
            return Err(self.status().reason.unwrap_or_else(|| "speech engine unavailable".into()));
        }
        let mut msg = json!({"type":"transcribe","audio_b64": wav_b64, "language": language, "mode": mode,
                              "numbers": "words", "timeout_ms": 20000});
        if let Some(h) = hotwords.filter(|h| !h.trim().is_empty()) {
            msg["hotwords"] = json!(h.chars().take(200).collect::<String>());
        }
        let t0 = std::time::Instant::now();
        let v = self.request(msg, Duration::from_secs(25))?;
        let tm = &v["timings"];
        Ok(Transcript {
            text: v["text"].as_str().unwrap_or("").to_string(),
            detected_language: v["detected_language"].as_str().unwrap_or("unknown").to_string(),
            language_probability: v["language_probability"].as_f64().unwrap_or(0.0),
            decode_ms: tm["decode_ms"].as_u64().unwrap_or(0),
            queued_ms: tm["queued_ms"].as_u64().unwrap_or(0),
            round_trip_ms: t0.elapsed().as_millis() as u64,
            audio_ms: tm["audio_ms"].as_u64().unwrap_or(0),
            device: tm["device"].as_str().unwrap_or("").to_string(),
            no_speech_prob: tm["no_speech_prob"].as_f64().unwrap_or(0.0),
            avg_logprob: tm["avg_logprob"].as_f64().unwrap_or(0.0),
            rejected: tm["rejected"].as_str().map(str::to_string),
        })
    }

    pub fn shutdown(&self) {
        let _ = self.request(json!({"type":"shutdown"}), Duration::from_millis(500));
        if let Some(mut c) = self.child.lock().take() {
            let _ = c.kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_upgrade_runs_the_engine_shipped_with_the_app() {
        let d = std::env::temp_dir().join(format!("zeno engine ü {}", std::process::id()));
        let pkg = d.join("assistant").join("zeno_assistant");
        std::fs::create_dir_all(&pkg).unwrap();
        assert_eq!(engine_args(Some(&d)), ["-I", "-m", "zeno_assistant"], "nothing shipped: the installed copy");
        std::fs::write(pkg.join("__init__.py"), "").unwrap();
        std::fs::write(pkg.join("__main__.py"), "import sys; print('shipped', sys.argv[1:], sys.flags.isolated)").unwrap();
        std::fs::write(pkg.join("browser.py"), "import sys; print('browser', sys.argv[1:])").unwrap();
        let args = engine_args(Some(&d));
        // The browser worker swaps the module name and adds its own arguments.
        let swapped: Vec<String> = args.iter().map(|a| if a == "zeno_assistant" { "zeno_assistant.browser".into() } else { a.clone() }).collect();
        let run = |a: &[String]| std::process::Command::new("python").args(a).arg("extra").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
        if let Ok(out) = run(&args) {
            if !out.is_empty() {
                assert_eq!(out, "shipped ['extra'] 1");
                assert_eq!(run(&swapped).unwrap(), "browser ['extra']");
                assert!(!pkg.join("__pycache__").exists(), "nothing is written beside the program");
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
