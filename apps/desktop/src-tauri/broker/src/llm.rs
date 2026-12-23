//! Native, streaming chat clients for the conversation layer: Ollama on
//! this PC (default, offline), and optional cloud providers the user chose
//! and consented to (Claude, OpenAI, Gemini; keys from Windows Credential
//! Manager, sent only in request headers, never in URLs or logs).
//!
//! A chat reply is text only. It never names tools or performs actions;
//! anything the user wants done goes through the command parser, grants,
//! reviews and evidence like any spoken command.

use crate::dialogue::{ChatFn, ChatRequest, Turn};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::sync::Arc;
use std::time::Duration;

pub const OLLAMA_DEFAULT: &str = "http://127.0.0.1:11434";
const CONNECT: Duration = Duration::from_secs(4);
const READ: Duration = Duration::from_secs(90);

/// Looks up the API key for a cloud provider (None = not saved).
pub type KeyFn = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(CONNECT).timeout_read(READ).build()
}

/// Only loopback endpoints are accepted for "local" Ollama.
pub fn local_endpoint(e: Option<&str>) -> Result<String, String> {
    let e = e.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(OLLAMA_DEFAULT).trim_end_matches('/').to_string();
    let host = e.trim_start_matches("http://").split(['/', ':']).next().unwrap_or("");
    if !e.starts_with("http://") || !matches!(host, "127.0.0.1" | "localhost" | "[::1]") {
        return Err("the Ollama address must be on this PC (http://127.0.0.1:11434)".into());
    }
    Ok(e)
}

fn system_and_rest(msgs: &[Turn]) -> (String, Vec<&Turn>) {
    let sys = msgs.iter().filter(|t| t.role == "system").map(|t| t.text.as_str()).collect::<Vec<_>>().join("\n\n");
    (sys, msgs.iter().filter(|t| t.role != "system").collect())
}

fn http_err(e: ureq::Error, who: &str) -> String {
    match e {
        ureq::Error::Status(code, r) => {
            let body = r.into_string().unwrap_or_default();
            let msg = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| v["error"]["message"].as_str().or(v["error"].as_str()).map(String::from))
                .unwrap_or_else(|| body.chars().take(120).collect());
            format!("{who} answered {code}: {msg}")
        }
        ureq::Error::Transport(t) => format!("can't reach {who} ({})", t.kind()),
    }
}

/// Feed text pieces to `on`; stop (Err) when it returns false.
fn emit(out: &mut String, piece: &str, on: &mut dyn FnMut(&str) -> bool) -> Result<(), String> {
    if piece.is_empty() {
        return Ok(());
    }
    out.push_str(piece);
    if on(piece) {
        Ok(())
    } else {
        Err("stopped".into())
    }
}

/// Server-sent events: call `f` with each `data:` payload.
fn sse(r: ureq::Response, mut f: impl FnMut(&str) -> Result<bool, String>) -> Result<(), String> {
    let rd = BufReader::new(r.into_reader());
    for line in rd.lines() {
        let line = line.map_err(|e| e.to_string())?;
        if let Some(d) = line.strip_prefix("data:") {
            let d = d.trim();
            if d == "[DONE]" {
                break;
            }
            if !f(d)? {
                break;
            }
        }
    }
    Ok(())
}

/// Marks an error that means "not now, the PC is short of memory".
pub const NO_ROOM: &str = "not enough free memory";

/// Memory Windows can still hand out (GB), page file included.
#[cfg(windows)]
pub fn free_commit_gb() -> Option<f64> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
    Some(m.ullAvailPageFile as f64 / 1e9)
}
#[cfg(not(windows))]
pub fn free_commit_gb() -> Option<f64> {
    None
}

/// The model itself (2.8 GB measured for a 2.5 GB file) and 2.5 GB in reserve
/// for the speech engine, ZENO's window and the apps in use. Measured on the
/// 5.4 GB development PC: with 5.6 GB free Gemma 3 4B answered in 0.3 s and
/// left 2.8 GB; a run that left 0.6 GB froze everything.
pub fn needed_gb(model_gb: f64) -> f64 {
    1.15 * model_gb + 2.5
}

pub fn has_room(model_gb: f64, free_gb: f64) -> bool {
    free_gb >= needed_gb(model_gb)
}

/// Refuse to load a model the PC has no memory for. A model that is already
/// loaded is fine; when something can't be read, the server decides.
fn check_room(ep: &str, model: &str) -> Result<(), String> {
    let a = ureq::AgentBuilder::new().timeout_connect(Duration::from_millis(800)).timeout_read(Duration::from_secs(3)).build();
    let get = |path: &str| -> Option<Value> { a.get(&format!("{ep}{path}")).call().ok()?.into_json().ok() };
    let entry = |v: &Value| v["models"].as_array().and_then(|l| l.iter().find(|m| m["name"].as_str().is_some_and(|n| n == model || n == format!("{model}:latest"))).cloned());
    // A model being loaded already uses memory but isn't listed yet: a yes
    // holds while it loads.
    static YES: std::sync::Mutex<Option<(String, std::time::Instant)>> = std::sync::Mutex::new(None);
    let mut yes = YES.lock().unwrap_or_else(|e| e.into_inner());
    if yes.as_ref().is_some_and(|(m, t)| m == model && t.elapsed() < Duration::from_secs(90)) || get("/api/ps").as_ref().and_then(entry).is_some() {
        return Ok(());
    }
    let size = get("/api/tags").as_ref().and_then(entry).and_then(|m| m["size"].as_f64()).map(|b| b / 1e9);
    match (size, free_commit_gb()) {
        (Some(s), Some(f)) if !has_room(s, f) => Err(format!("{NO_ROOM}: the model needs about {:.1} GB free, there is {f:.1} GB", needed_gb(s))),
        _ => {
            *yes = Some((model.to_string(), std::time::Instant::now()));
            Ok(())
        }
    }
}

/// Load the local model into memory before it is asked something.
pub fn warm(endpoint: Option<&str>, model: &str) -> Result<(), String> {
    let ep = local_endpoint(endpoint)?;
    check_room(&ep, model)?;
    agent().post(&format!("{ep}/api/generate")).send_json(json!({"model": model, "keep_alive": "15m"})).map_err(|e| http_err(e, "Ollama"))?;
    Ok(())
}

/// One streamed chat. `base` overrides the provider address (tests).
pub fn stream(req: &ChatRequest, key: Option<&str>, base: Option<&str>, on: &mut dyn FnMut(&str) -> bool) -> Result<String, String> {
    let mut out = String::new();
    let a = agent();
    match req.provider.as_str() {
        "ollama" => {
            let ep = match base {
                Some(b) => b.trim_end_matches('/').to_string(),
                None => local_endpoint(req.endpoint.as_deref())?,
            };
            if base.is_none() {
                check_room(&ep, &req.model)?;
            }
            // Short of memory: don't keep the model around after the answer.
            let keep = if free_commit_gb().is_some_and(|f| f < 2.0) { "20s" } else { "15m" };
            let msgs: Vec<Value> = req.messages.iter().map(|t| json!({"role": t.role, "content": t.text})).collect();
            let r = a
                .post(&format!("{ep}/api/chat"))
                .send_json(json!({"model": req.model, "messages": msgs, "stream": true, "think": false, "keep_alive": keep, "options": {"temperature": 0.3, "num_predict": 700,
                    // Tamil words repeat letter tokens: with 1.1 Gemma 3 cut names short and got basic facts wrong.
                    "repeat_penalty": 1.0}}))
                .map_err(|e| http_err(e, "Ollama"))?;
            for line in BufReader::new(r.into_reader()).lines() {
                let line = line.map_err(|e| e.to_string())?;
                if line.trim().is_empty() {
                    continue;
                }
                let v: Value = serde_json::from_str(&line).map_err(|e| format!("Ollama sent something unexpected ({e})"))?;
                if let Some(err) = v["error"].as_str() {
                    return Err(format!("Ollama: {err}"));
                }
                emit(&mut out, v["message"]["content"].as_str().unwrap_or(""), on)?;
                if v["done"].as_bool() == Some(true) {
                    break;
                }
            }
        }
        "claude" => {
            let key = key.ok_or("no API key is saved for Claude (Settings › AI provider)")?;
            let (sys, rest) = system_and_rest(&req.messages);
            let msgs: Vec<Value> = rest.iter().map(|t| json!({"role": if t.role == "assistant" { "assistant" } else { "user" }, "content": t.text})).collect();
            let url = format!("{}/v1/messages", base.unwrap_or("https://api.anthropic.com"));
            let r = a
                .post(&url)
                .set("x-api-key", key)
                .set("anthropic-version", "2023-06-01")
                .send_json(json!({"model": req.model, "max_tokens": 1024, "system": sys, "messages": msgs, "stream": true}))
                .map_err(|e| http_err(e, "Claude"))?;
            sse(r, |d| {
                let v: Value = serde_json::from_str(d).unwrap_or(Value::Null);
                match v["type"].as_str() {
                    Some("content_block_delta") => {
                        emit(&mut out, v["delta"]["text"].as_str().unwrap_or(""), on)?;
                        Ok(true)
                    }
                    Some("message_stop") => Ok(false),
                    Some("error") => Err(format!("Claude: {}", v["error"]["message"].as_str().unwrap_or("error"))),
                    _ => Ok(true),
                }
            })?;
        }
        "openai" => {
            let key = key.ok_or("no API key is saved for OpenAI (Settings › AI provider)")?;
            let msgs: Vec<Value> = req.messages.iter().map(|t| json!({"role": t.role, "content": t.text})).collect();
            let url = format!("{}/v1/chat/completions", base.unwrap_or("https://api.openai.com"));
            let r = a.post(&url).set("Authorization", &format!("Bearer {key}")).send_json(json!({"model": req.model, "messages": msgs, "stream": true})).map_err(|e| http_err(e, "OpenAI"))?;
            sse(r, |d| {
                let v: Value = serde_json::from_str(d).unwrap_or(Value::Null);
                emit(&mut out, v["choices"][0]["delta"]["content"].as_str().unwrap_or(""), on)?;
                Ok(true)
            })?;
        }
        "gemini" => {
            let key = key.ok_or("no API key is saved for Gemini (Settings › AI provider)")?;
            let (sys, rest) = system_and_rest(&req.messages);
            let contents: Vec<Value> = rest.iter().map(|t| json!({"role": if t.role == "assistant" { "model" } else { "user" }, "parts": [{"text": t.text}]})).collect();
            let url = format!("{}/v1beta/models/{}:streamGenerateContent?alt=sse", base.unwrap_or("https://generativelanguage.googleapis.com"), req.model);
            let r = a
                .post(&url)
                .set("x-goog-api-key", key)
                .send_json(json!({"contents": contents, "systemInstruction": {"parts": [{"text": sys}]}}))
                .map_err(|e| http_err(e, "Gemini"))?;
            sse(r, |d| {
                let v: Value = serde_json::from_str(d).unwrap_or(Value::Null);
                emit(&mut out, v["candidates"][0]["content"]["parts"][0]["text"].as_str().unwrap_or(""), on)?;
                Ok(true)
            })?;
        }
        p => return Err(format!("unknown provider \"{p}\"")),
    }
    Ok(out)
}

/// The conversation model hook for the broker.
pub fn chat_fn(keys: KeyFn) -> ChatFn {
    Arc::new(move |req: &ChatRequest, on: &mut dyn FnMut(&str) -> bool| {
        let key = if crate::reasoning::is_cloud(&req.provider) { keys(&req.provider) } else { None };
        stream(req, key.as_deref(), None, on)
    })
}

/// Is Ollama running here, and which models does it have?
pub fn ollama_models(endpoint: Option<&str>) -> Result<Vec<String>, String> {
    let ep = local_endpoint(endpoint)?;
    let a = ureq::AgentBuilder::new().timeout_connect(Duration::from_millis(800)).timeout_read(Duration::from_secs(3)).build();
    let v: Value = a.get(&format!("{ep}/api/tags")).call().map_err(|e| http_err(e, "Ollama"))?.into_json().map_err(|e| e.to_string())?;
    Ok(v["models"].as_array().map(|ms| ms.iter().filter_map(|m| m["name"].as_str().map(String::from)).collect()).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_is_loaded_only_with_room_to_spare() {
        // Measured on the 5.4 GB PC with a 2.49 GB model.
        assert!(has_room(2.49, 5.6) && !has_room(2.49, 5.0));
        assert!(has_room(1.93, 5.0) && !has_room(1.93, 4.0));
        #[cfg(windows)]
        assert!(free_commit_gb().unwrap() > 0.1);
    }

    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A one-request HTTP server answering `body` with `ctype`; returns its
    /// base URL and a handle yielding the raw request it received.
    fn serve(ctype: &'static str, body: String) -> (String, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut buf = vec![0u8; 65536];
            let mut req = Vec::new();
            loop {
                let n = s.read(&mut buf).unwrap();
                req.extend_from_slice(&buf[..n]);
                let t = String::from_utf8_lossy(&req).to_string();
                if let Some(i) = t.find("\r\n\r\n") {
                    let len = t.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                    if req.len() >= i + 4 + len {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            s.write_all(resp.as_bytes()).unwrap();
            String::from_utf8_lossy(&req).to_string()
        });
        (base, h)
    }

    fn req(provider: &str) -> ChatRequest {
        ChatRequest {
            provider: provider.into(),
            model: "m".into(),
            endpoint: None,
            messages: vec![Turn { role: "system".into(), text: "be brief".into() }, Turn { role: "user".into(), text: "hi".into() }],
        }
    }

    #[test]
    fn ollama_streams_ndjson() {
        let body = "{\"message\":{\"content\":\"Vanakkam! \"},\"done\":false}\n{\"message\":{\"content\":\"Naan ready.\"},\"done\":false}\n{\"done\":true}\n".to_string();
        let (base, h) = serve("application/x-ndjson", body);
        let mut pieces = vec![];
        let t = stream(&req("ollama"), None, Some(&base), &mut |p| {
            pieces.push(p.to_string());
            true
        })
        .unwrap();
        assert_eq!(t, "Vanakkam! Naan ready.");
        assert_eq!(pieces.len(), 2);
        let raw = h.join().unwrap();
        assert!(raw.contains("POST /api/chat") && raw.contains("\"stream\":true"));
    }

    #[test]
    fn claude_and_openai_stream_sse_with_keys_in_headers_only() {
        let body = "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello\"}}\n\ndata: {\"type\":\"message_stop\"}\n\n".to_string();
        let (base, h) = serve("text/event-stream", body);
        let t = stream(&req("claude"), Some("sk-test"), Some(&base), &mut |_| true).unwrap();
        assert_eq!(t, "Hello");
        let raw = h.join().unwrap();
        assert!(raw.to_lowercase().contains("x-api-key: sk-test"));
        assert!(raw.contains("\"system\":\"be brief\""), "system prompt goes in the system field");
        assert!(!raw.lines().next().unwrap().contains("sk-test"), "never in the URL");

        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\" there\"}}]}\n\ndata: [DONE]\n\n".to_string();
        let (base, h) = serve("text/event-stream", body);
        let t = stream(&req("openai"), Some("sk-o"), Some(&base), &mut |_| true).unwrap();
        assert_eq!(t, "Hi there");
        assert!(h.join().unwrap().contains("Bearer sk-o"));
    }

    #[test]
    fn gemini_streams_and_stop_cancels() {
        let body = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"One. \"}]}}]}\n\ndata: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Two.\"}]}}]}\n\n".to_string();
        let (base, h) = serve("text/event-stream", body);
        let r = stream(&req("gemini"), Some("g-key"), Some(&base), &mut |_| false);
        assert_eq!(r.unwrap_err(), "stopped", "on_chunk false stops the stream");
        let raw = h.join().unwrap();
        assert!(raw.to_lowercase().contains("x-goog-api-key: g-key"));
        assert!(!raw.lines().next().unwrap().contains("g-key"));
    }

    #[test]
    fn missing_keys_and_remote_ollama_are_refused() {
        assert!(stream(&req("claude"), None, None, &mut |_| true).unwrap_err().contains("no API key"));
        assert!(local_endpoint(Some("http://evil.example:11434")).is_err());
        assert!(local_endpoint(Some("https://127.0.0.1:11434")).is_err());
        assert_eq!(local_endpoint(None).unwrap(), OLLAMA_DEFAULT);
        assert!(local_endpoint(Some("http://localhost:11434/")).is_ok());
        // Nothing listens on this port: a clear, short error.
        let e = stream(&ChatRequest { endpoint: Some("http://127.0.0.1:9".into()), ..req("ollama") }, None, None, &mut |_| true).unwrap_err();
        assert!(e.contains("can't reach Ollama"), "{e}");
    }
}
