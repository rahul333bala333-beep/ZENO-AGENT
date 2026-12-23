//! Local conversation model on this PC: finds or sets up Ollama, starts its
//! server on the loopback address when it's needed, and pulls a model.
//!
//! Ollama's full Windows package is ~1.3 GB, almost all of it CUDA
//! libraries. The official ZIP is read with HTTP range requests, so only the
//! server, the CPU backends and the Vulkan backend (which drives NVIDIA, AMD
//! and Intel graphics) are downloaded: ~35 MB. The program must carry
//! Ollama's own valid Authenticode signature or it is removed again.
//! Nothing is downloaded without the owner's click in ZENO's window.

use serde::Serialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const OLLAMA_VERSION: &str = "0.40.25";

fn zip_url() -> String {
    format!("https://github.com/ollama/ollama/releases/download/v{OLLAMA_VERSION}/ollama-windows-amd64.zip")
}

/// Progress: a line to show and how far along (0..=100) if known.
pub type OnProgress<'a> = &'a mut dyn FnMut(&str, Option<u8>) -> bool;

/// ZENO's own copy: %LOCALAPPDATA%\ZENO\ollama.
pub fn own_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("ZENO").join("ollama"))
}

/// An Ollama on this PC: the user's own installation first, then ZENO's.
pub fn find_exe() -> Option<PathBuf> {
    let mut c = Vec::new();
    if let Some(p) = std::env::var_os("ZENO_OLLAMA_EXE") {
        c.push(PathBuf::from(p));
    }
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        c.push(PathBuf::from(l).join("Programs\\Ollama\\ollama.exe"));
    }
    c.extend(own_dir().map(|d| d.join("ollama.exe")));
    c.into_iter().find(|p| p.is_file())
}

/// A remote file read with range requests, in blocks.
pub struct RangeReader {
    agent: ureq::Agent,
    url: String,
    len: u64,
    pos: u64,
    block: Vec<u8>,
    block_at: u64,
    pub block_size: u64,
    pub fetched: u64,
}

impl RangeReader {
    pub fn open(url: &str) -> Result<Self, String> {
        let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(15)).timeout_read(Duration::from_secs(60)).build();
        let r = agent.get(url).set("Range", "bytes=0-0").call().map_err(|e| format!("can't reach the download ({e})"))?;
        let len = r.header("Content-Range").and_then(|h| h.rsplit('/').next()).and_then(|n| n.parse().ok()).ok_or("the server doesn't support partial downloads")?;
        Ok(RangeReader { agent, url: r.get_url().to_string(), len, pos: 0, block: vec![], block_at: 0, block_size: 64 * 1024, fetched: 0 })
    }

    fn fill(&mut self) -> std::io::Result<()> {
        let end = (self.pos + self.block_size).min(self.len) - 1;
        let mut last = String::new();
        for attempt in 0..5u64 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_secs(attempt * 2));
            }
            match self.agent.get(&self.url).set("Range", &format!("bytes={}-{end}", self.pos)).call() {
                Ok(r) if r.status() == 206 => {
                    let mut b = Vec::with_capacity((end - self.pos + 1) as usize);
                    match r.into_reader().take(self.block_size).read_to_end(&mut b) {
                        Ok(_) if b.len() as u64 == end - self.pos + 1 => {
                            self.fetched += b.len() as u64;
                            self.block = b;
                            self.block_at = self.pos;
                            return Ok(());
                        }
                        Ok(_) => last = "the connection ended early".into(),
                        Err(e) => last = e.to_string(),
                    }
                }
                Ok(r) => last = format!("unexpected answer {}", r.status()),
                Err(e) => last = e.to_string(),
            }
        }
        Err(std::io::Error::other(format!("download interrupted: {last}")))
    }
}

impl Read for RangeReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.len || out.is_empty() {
            return Ok(0);
        }
        if self.pos < self.block_at || self.pos >= self.block_at + self.block.len() as u64 {
            self.fill()?;
        }
        let from = &self.block[(self.pos - self.block_at) as usize..];
        let n = from.len().min(out.len());
        out[..n].copy_from_slice(&from[..n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for RangeReader {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let p = match to {
            SeekFrom::Start(n) => n as i64,
            SeekFrom::End(n) => self.len as i64 + n,
            SeekFrom::Current(n) => self.pos as i64 + n,
        };
        self.pos = u64::try_from(p).map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
        Ok(self.pos)
    }
}

/// The files of the package this PC needs.
fn needed(name: &str) -> bool {
    name == "ollama.exe" || name.strip_prefix("lib/ollama/").is_some_and(|r| !r.is_empty() && (!r.contains('/') || r.starts_with("vulkan/")))
}

/// Unpack the needed files of a (remote) package into `dest`. Files already
/// there with the right size are kept, so running it again resumes.
pub fn unpack<R: Read + Seek>(src: R, dest: &Path, want: fn(&str) -> bool, tune: fn(&mut R), on: OnProgress) -> Result<usize, String> {
    let mut z = zip::ZipArchive::new(src).map_err(|e| format!("the package can't be read ({e})"))?;
    let mut list = Vec::new();
    for i in 0..z.len() {
        let f = z.by_index_raw(i).map_err(|e| e.to_string())?;
        if !f.is_dir() && want(f.name()) {
            // Never outside `dest`, whatever the archive says.
            let rel = f.enclosed_name().ok_or("the package has an unsafe path")?;
            list.push((i, rel, f.size(), f.compressed_size()));
        }
    }
    let total: u64 = list.iter().map(|x| x.3).sum::<u64>().max(1);
    let mut r = z.into_inner();
    tune(&mut r);
    let mut z = zip::ZipArchive::new(r).map_err(|e| e.to_string())?;
    let mut done = 0u64;
    for (i, rel, size, packed) in &list {
        let to = dest.join(rel);
        if !std::fs::metadata(&to).is_ok_and(|m| m.len() == *size) {
            if let Some(d) = to.parent() {
                std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
            }
            let tmp = to.with_extension("part");
            let mut f = z.by_index(*i).map_err(|e| e.to_string())?;
            let mut o = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; 256 * 1024];
            let mut read = 0u64;
            loop {
                // The zip reader checks the CRC at the end of each file.
                let n = f.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                o.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                read += n as u64;
                let part = *packed as f64 * read as f64 / (*size).max(1) as f64;
                if !on("Downloading the model server", Some(((done as f64 + part) * 100.0 / total as f64).min(99.0) as u8)) {
                    return Err("stopped".into());
                }
            }
            drop(o);
            std::fs::rename(&tmp, &to).map_err(|e| e.to_string())?;
        }
        done += packed;
    }
    Ok(list.len())
}

/// Valid signature by Ollama Inc.?
#[cfg(windows)]
fn signed_by_ollama(exe: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    // The path travels in the environment, never inside the script text.
    let out = std::process::Command::new(PathBuf::from(root).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", "$s=Get-AuthenticodeSignature -LiteralPath $env:ZENO_CHECK; \"$($s.Status)|$($s.SignerCertificate.Subject)\""])
        .env("ZENO_CHECK", exe)
        .env_remove("PSModulePath")
        .stdin(std::process::Stdio::null())
        .creation_flags(0x0800_0000)
        .output();
    out.is_ok_and(|o| {
        let t = String::from_utf8_lossy(&o.stdout).to_string();
        t.starts_with("Valid|") && t.contains("O=Ollama Inc.")
    })
}
#[cfg(not(windows))]
fn signed_by_ollama(_: &Path) -> bool {
    false
}

/// Download Ollama's server into ZENO's folder (or keep the one there is).
pub fn install_server(on: OnProgress) -> Result<PathBuf, String> {
    if let Some(p) = find_exe() {
        return Ok(p);
    }
    let dir = own_dir().ok_or("no user data folder")?;
    on("Reading the package list", None);
    let r = RangeReader::open(&zip_url())?;
    unpack(r, &dir, needed, |r| r.block_size = 2 * 1024 * 1024, on)?;
    let exe = dir.join("ollama.exe");
    on("Checking the signature", None);
    if !signed_by_ollama(&exe) {
        let _ = std::fs::remove_file(&exe);
        return Err("the downloaded program isn't signed by Ollama, so I removed it".into());
    }
    Ok(exe)
}

/// Is a server answering on the loopback address?
pub fn running(endpoint: Option<&str>) -> bool {
    crate::llm::ollama_models(endpoint).is_ok()
}

/// A server ZENO started; it ends with ZENO. One the user runs is left alone.
#[derive(Default)]
pub struct Server(parking_lot::Mutex<Option<std::process::Child>>);

impl Server {
    /// Start the server if none answers (waits until it does).
    pub fn ensure(&self, endpoint: Option<&str>) -> Result<(), String> {
        if running(endpoint) {
            return Ok(());
        }
        let mut g = self.0.lock();
        if g.as_mut().is_some_and(|c| c.try_wait().ok().flatten().is_none()) {
            return self.wait(endpoint);
        }
        let exe = find_exe().ok_or("the local model server isn't set up (Settings › Conversation model)")?;
        let ep = crate::llm::local_endpoint(endpoint)?;
        let mut c = std::process::Command::new(&exe);
        c.arg("serve").current_dir(exe.parent().unwrap_or(Path::new("."))).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        // Loopback only, no cloud models, one small context: made for a laptop.
        c.env("OLLAMA_HOST", ep.trim_start_matches("http://")).env("OLLAMA_NO_CLOUD", "1").env("OLLAMA_VULKAN", "1").env("OLLAMA_NUM_PARALLEL", "1").env("OLLAMA_MAX_LOADED_MODELS", "1").env("OLLAMA_CONTEXT_LENGTH", "4096");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        *g = Some(c.spawn().map_err(|e| format!("the model server didn't start ({e})"))?);
        drop(g);
        self.wait(endpoint)
    }

    fn wait(&self, endpoint: Option<&str>) -> Result<(), String> {
        for _ in 0..80 {
            if running(endpoint) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        Err("the model server doesn't answer".into())
    }

    pub fn stop(&self) {
        if let Some(mut c) = self.0.lock().take() {
            // The server's model runner is its child: end the whole tree.
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
                let _ = std::process::Command::new(PathBuf::from(root).join("System32\\taskkill.exe")).args(["/T", "/F", "/PID", &c.id().to_string()]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).creation_flags(0x0800_0000).status();
            }
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn valid_model(name: &str) -> bool {
    !name.is_empty() && name.len() <= 100 && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '.' | '-' | '_' | '/'))
}

/// Download a model through the server (it resumes and checks the digests).
pub fn pull(endpoint: Option<&str>, model: &str, on: OnProgress) -> Result<(), String> {
    if !valid_model(model) {
        return Err("that isn't a model name".into());
    }
    let ep = crate::llm::local_endpoint(endpoint)?;
    let a = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(4)).timeout_read(Duration::from_secs(300)).build();
    let r = a.post(&format!("{ep}/api/pull")).send_json(json!({"model": model, "stream": true})).map_err(|e| format!("can't start the model download ({e})"))?;
    let mut ok = false;
    for line in BufReader::new(r.into_reader()).lines() {
        let v: Value = serde_json::from_str(&line.map_err(|e| format!("the download was interrupted ({e}); start it again to resume"))?).unwrap_or_default();
        if let Some(e) = v["error"].as_str() {
            return Err(e.chars().take(200).collect());
        }
        ok |= v["status"] == "success";
        let pct = match (v["completed"].as_u64(), v["total"].as_u64()) {
            (Some(c), Some(t)) if t > 0 => Some((c * 100 / t).min(100) as u8),
            _ => None,
        };
        let text = match (v["completed"].as_u64(), v["total"].as_u64()) {
            (Some(c), Some(t)) => format!("Downloading {model}: {:.1} of {:.1} GB", c as f64 / 1e9, t as f64 / 1e9),
            _ => format!("{model}: {}", v["status"].as_str().unwrap_or("working")),
        };
        if !on(&text, pct) {
            return Err("stopped; start it again to resume".into());
        }
    }
    if ok { Ok(()) } else { Err("the model download didn't finish; start it again to resume".into()) }
}

/// Gemma 3 4B (instruction-tuned, 4 bit) without its image part, which a 4 GB
/// graphics card has no room for. Google's weights under the Gemma terms.
pub const TAMIL_MODEL: &str = "hf.co/MaziyarPanahi/gemma-3-4b-it-GGUF:Q4_K_M";

/// Download size of a model in the public library, for the consent text.
pub fn model_size_gb(model: &str) -> Option<f64> {
    if model == TAMIL_MODEL {
        return Some(2.49);
    }
    let (name, tag) = model.split_once(':').unwrap_or((model, "latest"));
    if !valid_model(model) || name.contains('/') {
        return None;
    }
    let v: Value = ureq::AgentBuilder::new().timeout(Duration::from_secs(6)).build().get(&format!("https://registry.ollama.ai/v2/library/{name}/manifests/{tag}")).call().ok()?.into_json().ok()?;
    Some(v["layers"].as_array()?.iter().filter_map(|l| l["size"].as_f64()).sum::<f64>() / 1e9)
}

#[derive(Debug, Clone, Serialize)]
pub struct LocalStatus {
    pub installed: bool,
    pub running: bool,
    pub models: Vec<String>,
    pub path: Option<String>,
}

pub fn status(endpoint: Option<&str>) -> LocalStatus {
    let m = crate::llm::ollama_models(endpoint);
    let exe = find_exe();
    LocalStatus { installed: exe.is_some() || m.is_ok(), running: m.is_ok(), models: m.unwrap_or_default(), path: exe.map(|p| p.display().to_string()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::net::TcpListener;

    fn package() -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default();
        for (n, len) in [("ollama.exe", 300_000usize), ("lib/ollama/ggml-cpu-x64.dll", 90_000), ("lib/ollama/vulkan/ggml-vulkan.dll", 5000), ("lib/ollama/cuda_v13/ggml-cuda.dll", 900_000)] {
            w.start_file(n, o).unwrap();
            let body: Vec<u8> = (0..len).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
            w.write_all(&body).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    /// Serves `body` with range support; returns the address and bytes sent.
    fn serve(body: Vec<u8>) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/p.zip", l.local_addr().unwrap());
        let sent = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let s2 = sent.clone();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let (body, sent) = (body.clone(), s2.clone());
                std::thread::spawn(move || {
                    let mut rd = BufReader::new(s.try_clone().unwrap());
                    let mut s = s;
                    loop {
                        let mut range = None;
                        loop {
                            let mut line = String::new();
                            if rd.read_line(&mut line).unwrap_or(0) == 0 {
                                return;
                            }
                            if let Some(r) = line.to_lowercase().strip_prefix("range: bytes=") {
                                let (a, b) = r.trim().split_once('-').unwrap();
                                range = Some((a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap()));
                            }
                            if line == "\r\n" {
                                break;
                            }
                        }
                        let (a, b) = range.unwrap();
                        let b = b.min(body.len() - 1);
                        sent.fetch_add(b - a + 1, std::sync::atomic::Ordering::SeqCst);
                        write!(s, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{}\r\nContent-Length: {}\r\n\r\n", body.len(), b - a + 1).unwrap();
                        s.write_all(&body[a..=b]).unwrap();
                    }
                });
            }
        });
        (url, sent)
    }

    #[test]
    fn only_the_needed_files_are_downloaded_and_a_second_run_resumes() {
        let d = tempfile::tempdir().unwrap();
        let (url, sent) = serve(package());
        let mut last = 0;
        let n = unpack(RangeReader::open(&url).unwrap(), d.path(), needed, |r| r.block_size = 100_000, &mut |_, p| {
            last = p.unwrap_or(last);
            true
        })
        .unwrap();
        assert_eq!(n, 3);
        assert_eq!(std::fs::metadata(d.path().join("ollama.exe")).unwrap().len(), 300_000);
        assert!(d.path().join("lib/ollama/vulkan/ggml-vulkan.dll").exists() && !d.path().join("lib/ollama/cuda_v13").exists());
        assert!(last > 50);
        assert!(sent.load(std::sync::atomic::Ordering::SeqCst) < 900_000, "the big CUDA part stays on the server");
        let before = sent.load(std::sync::atomic::Ordering::SeqCst);
        unpack(RangeReader::open(&url).unwrap(), d.path(), needed, |_| {}, &mut |_, _| panic!("nothing left to download")).unwrap();
        assert!(sent.load(std::sync::atomic::Ordering::SeqCst) - before < 300_000);
    }

    #[test]
    fn unsigned_programs_and_odd_names_are_refused() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("ollama.exe");
        std::fs::write(&p, "not a program").unwrap();
        assert!(!signed_by_ollama(&p));
        assert!(valid_model("qwen2.5:3b") && valid_model("hf.co/a/b:Q4") && !valid_model("a b") && !valid_model("x;y"));
        assert!(pull(Some("http://evil.example:1"), "qwen2.5:3b", &mut |_, _| true).is_err());
    }
}
