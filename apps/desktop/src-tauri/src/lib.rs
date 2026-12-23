//! ZENO desktop shell. Authorisation, cancellation, scheduling and execution
//! live in the broker crate; this layer wires it to the UI, the tray, the
//! global stop shortcut and the speech sidecar.

mod credentials;
mod setup;
mod marks_overlay;
mod overlay;
mod sidecar;

use base64::Engine;
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use sidecar::{Sidecar, SpeechStatus};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use zeno_broker::broker::{Outcome, StopReport};
use zeno_broker::contracts::{ControlWord, Source};
use zeno_broker::policy::Grant;
use zeno_broker::store::{RecoveryReport, StepRow, TaskRow};
use zeno_broker::{adapters, parser, registry, Broker, BrokerConfig, BrokerEvent};

pub const DEFAULT_STOP_SHORTCUT: &str = "Ctrl+Alt+Q";
/// ~20 s of 16 kHz mono 16-bit WAV as base64 (fits the 1 MiB pipe line).
const MAX_AUDIO_B64: usize = 1_000_000;

struct ShortcutInfo {
    accel: String,
    parsed: Option<Shortcut>,
    registered: bool,
    error: Option<String>,
}

/// A transcription started early (at the first pause in speech). If the user
/// does not continue speaking, the final command reuses it.
struct Prefetch {
    mode: String,
    result: Mutex<Option<Result<sidecar::Transcript, String>>>,
    done: std::sync::Condvar,
    lock: std::sync::Mutex<bool>,
}

struct AppState {
    broker: Arc<Broker>,
    prefetch: Mutex<HashMap<String, Arc<Prefetch>>>,
    sidecar: Mutex<Arc<Sidecar>>,
    shortcut: Mutex<ShortcutInfo>,
    db_path: PathBuf,
    /// The local model server, if ZENO started it (ends with ZENO).
    models: Arc<zeno_broker::local_model::Server>,
    /// Set while a model is being set up; clearing it cancels the download.
    model_setup: Arc<std::sync::atomic::AtomicBool>,
}

#[derive(Serialize)]
struct AppStatus {
    automation_enabled: bool,
    stop_shortcut: String,
    stop_shortcut_registered: bool,
    stop_shortcut_error: Option<String>,
    paused: bool,
    speech: SpeechStatus,
    tts_available: bool,
    dictation: bool,
    recovery: RecoveryReport,
    parser_version: &'static str,
    registry_version: &'static str,
    db_path: String,
}

#[derive(Serialize)]
struct VoiceResult {
    transcript: String,
    detected_language: String,
    language_probability: f64,
    /// Hands-free only: the segment started with the wake word.
    woke: Option<bool>,
    /// Why nothing ran for this segment (no wake word, own voice, silence).
    ignored: Option<String>,
    outcome: Option<Outcome>,
    timings: sidecar::Transcript,
}

#[derive(Serialize, Clone)]
struct Heard {
    text: String,
    mode: String,
    decode_ms: u64,
    round_trip_ms: u64,
}

/// Rough check that a transcribed segment is ZENO's own spoken reply picked
/// up by the microphone (no acoustic echo cancellation for system TTS).
fn is_own_voice(transcript: &str, speaking: &str) -> bool {
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).map(|w| w.to_lowercase()).collect()
    };
    let t = words(transcript);
    if t.len() < 2 {
        return false;
    }
    let sp: std::collections::HashSet<String> = words(speaking).into_iter().collect();
    let hits = t.iter().filter(|w| sp.contains(*w)).count();
    hits as f64 / t.len() as f64 >= 0.7
}

fn source_of(s: &str) -> Source {
    if s == "voice" {
        Source::Voice
    } else {
        Source::Typed
    }
}

#[tauri::command]
async fn submit_command(state: State<'_, AppState>, text: String, source: String) -> Result<Outcome, String> {
    if text.chars().count() > parser::MAX_INPUT_CHARS {
        return Err("command too long".into());
    }
    let b = state.broker.clone();
    let src = source_of(&source);
    tauri::async_runtime::spawn_blocking(move || b.handle(&text, src)).await.map_err(|e| e.to_string())
}

/// One utterance from the microphone, in memory (never written to disk).
///
/// `mode`:
/// * `command`  push-to-talk, a follow-up window or after "Hey Zeno": the
///   whole segment is the command.
/// * `wake`     hands-free, armed: the segment must start with the wake word,
///   except a bare reserved stop/quiet while ZENO speaks or works
///   (`allow_bare_controls`).
/// * `dictation` literal text mode.
///
/// `speaking` is the reply ZENO is currently saying, used to ignore its own
/// voice picked up by the microphone.
#[tauri::command]
async fn voice_command(
    app: AppHandle,
    state: State<'_, AppState>,
    wav_base64: String,
    language: String,
    mode: Option<String>,
    speaking: Option<String>,
    allow_bare_controls: Option<bool>,
    prefetch_id: Option<String>,
) -> Result<VoiceResult, String> {
    if wav_base64.len() > MAX_AUDIO_B64 {
        return Err("utterance too long (over ~20 s)".into());
    }
    let head = base64::engine::general_purpose::STANDARD
        .decode(wav_base64.get(..16).unwrap_or("").as_bytes())
        .map_err(|_| "bad audio".to_string())?;
    if head.len() < 4 || &head[0..4] != b"RIFF" {
        return Err("audio must be a WAV clip".into());
    }
    let lang = match language.as_str() {
        "en" | "ta" => language.clone(),
        _ => "auto".to_string(),
    };
    let mode = mode.unwrap_or_else(|| "command".into());
    let decode_mode = match mode.as_str() {
        "wake" => "wake",
        "dictation" => "dictation",
        _ => "command",
    }
    .to_string();
    let sc = state.sidecar.lock().clone();
    let b = state.broker.clone();
    let hotwords = vocabulary(&b);
    let pre = prefetch_id.and_then(|id| state.prefetch.lock().remove(&id)).filter(|p| p.mode == decode_mode);
    state.prefetch.lock().clear();
    tauri::async_runtime::spawn_blocking(move || {
        let tr = match pre {
            Some(p) => {
                // Reuse the early transcription of the same utterance.
                let mut g = p.lock.lock().unwrap();
                while !*g {
                    g = p.done.wait(g).unwrap();
                }
                drop(g);
                p.result.lock().take().unwrap_or_else(|| Err("prefetch lost".into()))?
            }
            None => sc.transcribe_b64(&wav_base64, &lang, &decode_mode, Some(&hotwords))?,
        };
        drop(wav_base64); // raw audio dropped right after use
        let text = tr.text.trim().to_string();
        let mut res = VoiceResult {
            transcript: text.clone(),
            detected_language: tr.detected_language.clone(),
            language_probability: tr.language_probability,
            woke: None,
            ignored: None,
            outcome: None,
            timings: tr.clone(),
        };
        if text.is_empty() {
            res.ignored = Some("silence".into());
            return Ok(res);
        }
        // Whisper invents text for noise, breath and clicks; the engine's
        // quality gate marks it, and it never runs as a command.
        if let Some(why) = tr.rejected.as_deref() {
            res.ignored = Some(why.to_string());
            return Ok(res);
        }
        if let Some(sp) = speaking.as_deref() {
            if is_own_voice(&text, sp) && parser::split_wake(&text).is_none() {
                res.ignored = Some("own voice".into());
                return Ok(res);
            }
        }
        let _ = app.emit("zeno://heard", Heard { text: text.clone(), mode: mode.clone(), decode_ms: tr.decode_ms, round_trip_ms: tr.round_trip_ms });
        if b.dictation_active() && mode != "wake" {
            res.outcome = Some(b.dictate(&text, Source::Voice));
            return Ok(res);
        }
        let command = if mode == "wake" {
            match parser::split_wake(&text) {
                Some(rest) => {
                    res.woke = Some(true);
                    if rest.is_empty() {
                        return Ok(res); // "Hey Zeno" alone: the UI starts listening
                    }
                    if b.dictation_active() {
                        res.outcome = Some(b.dictate(&text, Source::Voice));
                        return Ok(res);
                    }
                    rest
                }
                None => {
                    res.woke = Some(false);
                    let bare = parser::parse(&text, Source::Voice);
                    let is_ctrl = matches!(
                        bare.control,
                        Some(ControlWord::Stop | ControlWord::StopEverything | ControlWord::Quiet | ControlWord::Pause)
                    );
                    if allow_bare_controls.unwrap_or(false) && is_ctrl {
                        text.clone()
                    } else {
                        res.ignored = Some("no wake word".into());
                        return Ok(res);
                    }
                }
            }
        } else {
            text.clone()
        };
        res.outcome = Some(b.handle(&command, Source::Voice));
        Ok(res)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Speech started: keep the GPU clocked up until the utterance arrives.
#[tauri::command]
fn voice_keep_warm(state: State<'_, AppState>) {
    let sc = state.sidecar.lock().clone();
    std::thread::spawn(move || sc.keep_warm(20_000));
}

/// The owner is about to talk or type: bring the local conversation model
/// into memory now (at most every 5 minutes; it leaves again after 15 idle).
#[tauri::command]
fn warm_conversation(state: State<'_, AppState>) {
    static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let prefs: std::collections::HashMap<String, String> = state.broker.preferences().into_iter().collect();
    if prefs.get("ai_provider").map(String::as_str) != Some("ollama") {
        return;
    }
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|t| t.elapsed().as_secs() < 300) {
        return;
    }
    *last = Some(std::time::Instant::now());
    let model = prefs.get("ai_model").filter(|m| !m.is_empty()).cloned().unwrap_or_else(|| zeno_broker::reasoning::default_model("ollama").to_string());
    let endpoint = prefs.get("ai_endpoint").cloned();
    std::thread::spawn(move || zeno_broker::llm::warm(endpoint.as_deref(), &model));
}

/// First pause in speech: start transcribing the audio so far. Returns an id
/// that `voice_command` can reuse if the user does not continue speaking.
#[tauri::command]
fn voice_prefetch(state: State<'_, AppState>, wav_base64: String, language: String, mode: String) -> Result<String, String> {
    if wav_base64.len() > MAX_AUDIO_B64 {
        return Err("utterance too long".into());
    }
    let decode_mode = match mode.as_str() {
        "wake" => "wake",
        "dictation" => "dictation",
        _ => "command",
    }
    .to_string();
    let lang = match language.as_str() {
        "en" | "ta" => language.clone(),
        _ => "auto".to_string(),
    };
    let id = {
        use rand::RngCore;
        let mut r = [0u8; 8];
        rand::rng().fill_bytes(&mut r);
        format!("pf_{}", hex::encode(r))
    };
    let p = Arc::new(Prefetch {
        mode: decode_mode.clone(),
        result: Mutex::new(None),
        done: std::sync::Condvar::new(),
        lock: std::sync::Mutex::new(false),
    });
    {
        let mut m = state.prefetch.lock();
        m.clear(); // only the latest utterance can be reused
        m.insert(id.clone(), p.clone());
    }
    let sc = state.sidecar.lock().clone();
    let hotwords = vocabulary(&state.broker);
    std::thread::spawn(move || {
        let r = sc.transcribe_b64(&wav_base64, &lang, &decode_mode, Some(&hotwords));
        *p.result.lock() = Some(r);
        *p.lock.lock().unwrap() = true;
        p.done.notify_all();
    });
    Ok(id)
}

/// Proper names Whisper should prefer: the user's vocabulary preference.
fn vocabulary(b: &Arc<Broker>) -> String {
    let prefs = b.preferences();
    let mut words: Vec<String> = prefs.iter().find(|(k, _)| k == "vocabulary").map(|(_, v)| v.replace(',', " ")).into_iter().collect();
    // Project names from Settings > Projects are proper names too.
    if let Some((_, json)) = prefs.iter().find(|(k, _)| k == "project_aliases") {
        if let Ok(serde_json::Value::Object(m)) = serde_json::from_str::<serde_json::Value>(json) {
            words.extend(m.keys().cloned());
        }
    }
    words.join(" ").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(180).collect()
}

/// Trusted review answer. Accepted only from ZENO's main window: the overlay,
/// voice, model output and screen content can't approve anything.
#[tauri::command]
fn resolve_review(window: tauri::Window, state: State<'_, AppState>, review_id: String, approve: bool) -> Result<(), String> {
    if window.label() != "main" {
        return Err("reviews can only be answered in ZENO's main window".into());
    }
    state.broker.resolve_review(&review_id, approve)
}

#[tauri::command]
fn list_routines(state: State<'_, AppState>) -> Value {
    json!(state.broker.list_routines())
}

/// Trusted UI only (Automations view).
#[tauri::command]
fn delete_routine(window: tauri::Window, state: State<'_, AppState>, name: String) -> Result<bool, String> {
    if window.label() != "main" {
        return Err("only from the main window".into());
    }
    state.broker.delete_routine(&name)
}

#[tauri::command]
fn set_routine_active(window: tauri::Window, state: State<'_, AppState>, name: String, active: bool) -> Result<bool, String> {
    if window.label() != "main" {
        return Err("only from the main window".into());
    }
    state.broker.set_routine_active(&name, active)
}

#[tauri::command]
fn list_jobs(state: State<'_, AppState>) -> Value {
    json!(state.broker.list_jobs())
}

#[tauri::command]
fn file_results(state: State<'_, AppState>) -> Value {
    json!(state.broker.file_results())
}

#[tauri::command]
fn catalog(state: State<'_, AppState>) -> Value {
    json!({"apps": state.broker.app_catalog(), "connectors": Broker::CONNECTORS})
}

/// Re-list the Start-menu apps of this PC (about half a second).
#[tauri::command]
async fn refresh_apps(state: State<'_, AppState>) -> Result<usize, String> {
    let b = state.broker.clone();
    tauri::async_runtime::spawn_blocking(move || b.refresh_apps()).await.map_err(|e| e.to_string())
}

#[tauri::command]
fn everyday_plan(state: State<'_, AppState>) -> Value {
    serde_json::to_value(state.broker.everyday_plan()).unwrap_or(Value::Null)
}

#[tauri::command]
fn list_plugins(state: State<'_, AppState>) -> Value {
    json!(state.broker.list_plugins())
}

#[tauri::command]
fn reload_plugins(state: State<'_, AppState>) -> usize {
    state.broker.reload_plugins()
}

#[tauri::command]
fn set_plugin_enabled(window: tauri::Window, state: State<'_, AppState>, id: String, on: bool) -> Result<(), String> {
    if window.label() != "main" {
        return Err("only the main window can change plugins".into());
    }
    state.broker.set_plugin_enabled(&id, on)
}

/// Open the plugins folder in File Explorer (created if missing).
#[tauri::command]
fn open_plugins_folder(state: State<'_, AppState>) -> Result<String, String> {
    let dir = state.db_path.parent().map(|d| d.join("plugins")).ok_or("no data folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let explorer = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("explorer.exe");
    std::process::Command::new(explorer).arg(&dir).spawn().map_err(|e| e.to_string())?;
    Ok(dir.to_string_lossy().to_string())
}

#[tauri::command]
fn list_schedules(state: State<'_, AppState>) -> Value {
    json!(state.broker.schedules())
}

/// Permissions and settings change only from ZENO's main window, never from
/// the overlay or the marks layer.
fn main_only(window: &tauri::Window) -> Result<(), String> {
    if window.label() == "main" {
        Ok(())
    } else {
        Err("only ZENO's main window can change this".into())
    }
}

/// The owner's choice in Permissions or the setup wizard.
#[tauri::command]
fn set_everyday_controls(window: tauri::Window, state: State<'_, AppState>, on: bool, digest: Option<String>, place: Option<String>) -> Result<Value, String> {
    main_only(&window)?;
    let r = if on {
        // Turning it on names the exact list the owner was shown.
        state.broker.confirm_everyday_controls(digest.as_deref().unwrap_or(""), place.as_deref().unwrap_or("permissions"))
    } else {
        state.broker.set_everyday_controls(false)
    };
    r.map(|r| serde_json::to_value(r).unwrap_or(Value::Null))
}

#[tauri::command]
fn show_main_window(app: AppHandle) {
    show_main(&app);
}

/// Show or hide the compact overlay without taking focus from the app in front.
#[tauri::command]
fn overlay_visible(app: AppHandle, show: bool) {
    overlay::set_visible(&app, show);
}

/// Drag the overlay (blocks until the mouse is released); its place is saved per display.
#[tauri::command]
fn overlay_drag(app: AppHandle) -> Option<(String, i32, i32)> {
    overlay::drag(&app)
}

/// Smaller or larger floating panel (its own buttons).
#[tauri::command]
fn overlay_size(app: AppHandle, mode: String) {
    overlay::set_size(&app, &mode);
}

#[tauri::command]
fn overlay_reset_position(app: AppHandle) {
    overlay::reset_position(&app);
}

/// The overlay's mic button: the main window owns the microphone.
#[tauri::command]
fn overlay_mic(app: AppHandle) {
    let _ = app.emit_to("main", "zeno://overlay-mic", ());
}

#[tauri::command]
fn end_dictation(state: State<'_, AppState>) -> Outcome {
    state.broker.end_dictation()
}

/// Typed text while dictation is on is literal (keyboard literal mode).
#[tauri::command]
async fn dictate_typed(state: State<'_, AppState>, text: String) -> Result<Outcome, String> {
    if text.chars().count() > parser::MAX_INPUT_CHARS {
        return Err("text too long".into());
    }
    let b = state.broker.clone();
    tauri::async_runtime::spawn_blocking(move || b.dictate(&text, Source::Typed)).await.map_err(|e| e.to_string())
}

#[tauri::command]
fn stop_all(state: State<'_, AppState>) -> StopReport {
    let r = state.broker.stop_all();
    state.sidecar.lock().cancel_all();
    r
}

#[tauri::command]
fn pause(state: State<'_, AppState>) {
    state.broker.pause();
}

#[tauri::command]
fn resume(state: State<'_, AppState>) {
    state.broker.resume();
}

#[tauri::command]
fn get_status(state: State<'_, AppState>) -> AppStatus {
    let sc = state.shortcut.lock();
    AppStatus {
        automation_enabled: state.broker.automation_enabled(),
        stop_shortcut: sc.accel.clone(),
        stop_shortcut_registered: sc.registered,
        stop_shortcut_error: sc.error.clone(),
        paused: state.broker.is_paused(),
        speech: state.sidecar.lock().status(),
        tts_available: false,
        dictation: state.broker.dictation_active(),
        recovery: state.broker.recovery_report(),
        parser_version: parser::PARSER_VERSION,
        registry_version: registry::REGISTRY_VERSION,
        db_path: state.db_path.to_string_lossy().to_string(),
    }
}

#[tauri::command]
fn db_health(state: State<'_, AppState>) -> Value {
    state.broker.db_health()
}

#[tauri::command]
fn db_backup_now(state: State<'_, AppState>) -> Result<Value, String> {
    state.broker.db_backup_now().map(|b| serde_json::to_value(b).unwrap_or(Value::Null))
}

#[tauri::command]
fn list_tasks(state: State<'_, AppState>, limit: Option<usize>) -> Vec<TaskRow> {
    state.broker.list_tasks(limit.unwrap_or(100).min(500))
}

#[tauri::command]
fn task_steps(state: State<'_, AppState>, task_id: String) -> Vec<StepRow> {
    state.broker.task_steps(&task_id)
}

#[tauri::command]
fn clear_history(state: State<'_, AppState>) -> Result<usize, String> {
    state.broker.clear_history()
}

#[tauri::command]
fn list_grants(state: State<'_, AppState>) -> Vec<Grant> {
    state.broker.grants()
}

/// Called only by the Permissions view (trusted local UI). Agent tools never
/// operate ZENO's own window, so they cannot reach this control.
#[tauri::command]
fn set_grant(window: tauri::Window, state: State<'_, AppState>, scope_kind: String, scope_value: String, allow: bool) -> Result<(), String> {
    main_only(&window)?;
    state.broker.set_grant(&scope_kind, &scope_value, allow)
}

#[tauri::command]
fn list_tools(state: State<'_, AppState>) -> Value {
    json!(state.broker.registry().list().collect::<Vec<_>>())
}

#[tauri::command]
fn get_preferences(state: State<'_, AppState>) -> Value {
    let m: serde_json::Map<String, Value> =
        state.broker.preferences().into_iter().map(|(k, v)| (k, Value::String(v))).collect();
    Value::Object(m)
}

#[tauri::command]
fn set_preference(window: tauri::Window, state: State<'_, AppState>, key: String, value: String) -> Result<(), String> {
    main_only(&window)?;
    state.broker.set_preference(&key, &value)
}

/// "What do you remember?" export: preferences and grants only.
#[tauri::command]
fn export_memory(state: State<'_, AppState>) -> Value {
    json!({
        "exported_at": zeno_broker::ids::now_rfc3339(),
        "preferences": get_preferences(state.clone()),
        "grants": state.broker.grants(),
        "routines": state.broker.list_routines(),
        "reminders": state.broker.reminders(false),
        "alerts": state.broker.alerts(),
        "note": "Task history keeps redacted summaries for 7 days. Raw audio, typed text, screenshots and credentials are never stored. API keys live in Windows Credential Manager and are never exported."
    })
}

// ---------------- notification center, alerts, reminders ----------------

#[tauri::command]
fn list_notifications(state: State<'_, AppState>, limit: Option<usize>) -> Value {
    json!(state.broker.notifications(limit.unwrap_or(100).min(500)))
}

#[tauri::command]
fn mark_notifications_read(state: State<'_, AppState>) -> usize {
    state.broker.mark_notifications_read()
}

#[tauri::command]
fn clear_notifications(state: State<'_, AppState>) -> usize {
    state.broker.clear_notifications()
}

#[tauri::command]
fn get_alerts(state: State<'_, AppState>) -> Value {
    json!(state.broker.alerts())
}

/// Alert rules only notify; they never act. Changed only from ZENO's own UI.
#[tauri::command]
fn set_alerts(state: State<'_, AppState>, config: zeno_broker::proactive::AlertConfig) -> Result<Value, String> {
    state.broker.set_alert_config(&config).map(|c| json!(c))
}

#[tauri::command]
fn list_reminders(state: State<'_, AppState>, pending_only: Option<bool>) -> Value {
    json!(state.broker.reminders(pending_only.unwrap_or(false)))
}

#[tauri::command]
fn create_reminder(state: State<'_, AppState>, text: String, due: String) -> Result<Value, String> {
    state.broker.create_reminder_at(&text, &due).map(|r| json!(r))
}

#[tauri::command]
fn cancel_reminder(state: State<'_, AppState>, id: String) -> bool {
    state.broker.cancel_reminder(&id)
}

// ---------------- system / devices (read-only, real telemetry) ----------------

#[tauri::command]
async fn device_status(state: State<'_, AppState>) -> Result<Value, String> {
    let b = state.broker.clone();
    tauri::async_runtime::spawn_blocking(move || b.device_status().map(|d| json!(d))).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn system_snapshot(state: State<'_, AppState>, sample_ms: Option<u64>) -> Result<Value, String> {
    let b = state.broker.clone();
    let ms = sample_ms.unwrap_or(1000);
    tauri::async_runtime::spawn_blocking(move || b.system_snapshot(ms).map(|s| json!(s))).await.map_err(|e| e.to_string())?
}

// ---------------- speech engine lifecycle and first-run setup ----------------

/// (Re)start the speech sidecar in the background and publish its status.
fn start_sidecar(handle: AppHandle) {
    std::thread::spawn(move || {
        let resource_dir = handle.path().resource_dir().ok();
        let audio_dir = handle.path().app_local_data_dir().map(|d| d.join("tmp")).unwrap_or_else(|_| std::env::temp_dir());
        let sc = match sidecar::locate(resource_dir.as_deref()) {
            Some((prog, args, cwd)) => Sidecar::start(&prog, &args, &cwd, &audio_dir),
            None => Sidecar::unavailable("The local speech engine isn't set up yet. Open Settings > Setup and click \"Set up voice\". Typed commands work without it."),
        };
        let st = handle.state::<AppState>();
        let old = std::mem::replace(&mut *st.sidecar.lock(), sc.clone());
        old.shutdown();
        let _ = handle.emit("zeno://speech", sc.status());
        // The model loads and decodes once in the background; the status
        // then names the device (GPU or CPU).
        sc.wait_warm();
        let _ = handle.emit("zeno://speech", sc.status());
    });
}

#[tauri::command]
async fn setup_info(app: AppHandle) -> Result<setup::SetupInfo, String> {
    let rd = app.path().resource_dir().ok();
    let v = app.package_info().version.to_string();
    tauri::async_runtime::spawn_blocking(move || setup::info(rd.as_deref(), &v)).await.map_err(|e| e.to_string())
}

/// Install the speech engine (user clicked "Set up voice"; downloads).
#[tauri::command]
async fn provision_assistant(window: tauri::Window, app: AppHandle, gpu: bool, download_model: bool, model: Option<String>, install_python: Option<bool>) -> Result<(), String> {
    if window.label() != "main" {
        return Err("setup can only be started from ZENO's main window".into());
    }
    let rd = app.path().resource_dir().ok();
    let h = app.clone();
    let r = tauri::async_runtime::spawn_blocking(move || {
        setup::provision(rd.as_deref(), gpu, download_model, model.as_deref().unwrap_or("small"), install_python.unwrap_or(false), |line| {
            let _ = h.emit("zeno://setup", json!({"line": line}));
        })
    })
    .await
    .map_err(|e| e.to_string())?;
    if r.is_ok() {
        start_sidecar(app.clone());
    }
    let _ = app.emit("zeno://setup", json!({"done": true, "ok": r.is_ok(), "error": r.as_ref().err()}));
    r
}

#[tauri::command]
fn restart_assistant(app: AppHandle) {
    start_sidecar(app);
}

#[tauri::command]
fn set_autostart(window: tauri::Window, on: bool) -> Result<bool, String> {
    if window.label() != "main" {
        return Err("only from ZENO's main window".into());
    }
    setup::set_autostart(on)?;
    Ok(setup::autostart_enabled())
}

// ---------------- AI provider (optional) ----------------

/// Which cloud providers have a key saved (never the key itself).
#[tauri::command]
fn ai_status(state: State<'_, AppState>) -> Value {
    let keys: serde_json::Map<String, Value> = ["claude", "openai", "gemini", "email_imap", "calendar_ics"].iter().map(|p| (p.to_string(), Value::Bool(credentials::has(p)))).collect();
    json!({
        "providers": zeno_broker::reasoning::PROVIDERS.iter().map(|(id, name, cloud)| json!({"id": id, "name": name, "cloud": cloud, "default_model": zeno_broker::reasoning::default_model(id)})).collect::<Vec<_>>(),
        "keys": keys,
        "sidecar": state.sidecar.lock().status().available,
    })
}

fn endpoint_of(b: &Broker) -> Option<String> {
    b.preferences().into_iter().find(|(k, _)| k == "ai_endpoint").map(|(_, v)| v)
}

/// The local conversation model: what is there and what would fit this PC.
#[tauri::command]
async fn local_model_status(state: State<'_, AppState>) -> Result<Value, String> {
    let b = state.broker.clone();
    let busy = state.model_setup.load(std::sync::atomic::Ordering::SeqCst);
    tauri::async_runtime::spawn_blocking(move || {
        let st = zeno_broker::local_model::status(endpoint_of(&b).as_deref());
        let rec = zeno_broker::hardware::recommend(&zeno_broker::hardware::detect(), true).conversation_model;
        let gb = rec.as_deref().and_then(zeno_broker::local_model::model_size_gb);
        json!({"installed": st.installed, "running": st.running, "models": st.models, "recommended": rec, "recommended_gb": gb, "busy": busy})
    })
    .await
    .map_err(|e| e.to_string())
}

/// Set up the local model server and a model (the owner clicked; downloads
/// are shown with their size and can be stopped and resumed).
#[tauri::command]
fn setup_local_model(window: tauri::Window, app: AppHandle, state: State<'_, AppState>, model: String) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    main_only(&window)?;
    if !zeno_broker::local_model::valid_model(&model) {
        return Err("that isn't a model name".into());
    }
    if state.model_setup.swap(true, Ordering::SeqCst) {
        return Err("a model is already being set up".into());
    }
    let (b, server, flag) = (state.broker.clone(), state.models.clone(), state.model_setup.clone());
    std::thread::spawn(move || {
        let mut shown = std::time::Instant::now() - std::time::Duration::from_secs(1);
        let mut on = |line: &str, pct: Option<u8>| {
            if shown.elapsed().as_millis() > 300 {
                shown = std::time::Instant::now();
                let _ = app.emit("zeno://model", json!({"line": line, "percent": pct}));
            }
            flag.load(Ordering::SeqCst)
        };
        let ep = endpoint_of(&b);
        let r = (|| {
            if !zeno_broker::local_model::running(ep.as_deref()) {
                zeno_broker::local_model::install_server(&mut on)?;
            }
            server.ensure(ep.as_deref())?;
            zeno_broker::local_model::pull(ep.as_deref(), &model, &mut on)?;
            b.set_preference("ai_provider", "ollama")?;
            b.set_preference("ai_model", &model)
        })();
        flag.store(false, Ordering::SeqCst);
        let _ = app.emit("zeno://model", json!({"done": true, "ok": r.is_ok(), "error": r.err(), "model": model}));
    });
    Ok(())
}

#[tauri::command]
fn cancel_local_model(state: State<'_, AppState>) {
    state.model_setup.store(false, std::sync::atomic::Ordering::SeqCst);
}

/// ZENO's own Tamil voice: one short clip, made on this PC, in memory.
#[tauri::command]
async fn speak_clip(state: State<'_, AppState>, text: String, speed: Option<f64>) -> Result<String, String> {
    if text.trim().is_empty() || text.chars().count() > 400 {
        return Err("nothing to say, or too long for one clip".into());
    }
    let sc = state.sidecar.lock().clone();
    let msg = json!({"type": "speak", "text": text, "speed": speed.unwrap_or(1.0).clamp(0.6, 2.0)});
    tauri::async_runtime::spawn_blocking(move || {
        let v = sc.request(msg, std::time::Duration::from_secs(20))?;
        v["audio_b64"].as_str().map(String::from).ok_or_else(|| "no speech".to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn voice_status(state: State<'_, AppState>) -> Value {
    state.sidecar.lock().status().tts
}

/// Download the Tamil voice into this user's folder (the owner clicked).
#[tauri::command]
async fn setup_tamil_voice(window: tauri::Window, app: AppHandle) -> Result<(), String> {
    main_only(&window)?;
    let rd = app.path().resource_dir().ok();
    let h = app.clone();
    let r = tauri::async_runtime::spawn_blocking(move || {
        setup::tamil_voice(rd.as_deref(), |line| {
            let _ = h.emit("zeno://setup", json!({"line": line}));
        })
    })
    .await
    .map_err(|e| e.to_string())?;
    if r.is_ok() {
        start_sidecar(app.clone());
    }
    r
}

/// This PC's hardware, what ZENO recommends for it, and which optional
/// capabilities are available right now.
#[tauri::command]
async fn system_profile(state: State<'_, AppState>) -> Result<Value, String> {
    let b = state.broker.clone();
    let speech = state.sidecar.lock().status();
    tauri::async_runtime::spawn_blocking(move || {
        let h = zeno_broker::hardware::detect();
        let lang = b.preferences().into_iter().find(|(k, _)| k == "language" || k == "reply_language").map(|(_, v)| v).unwrap_or_default();
        let tamil = lang == "ta" || lang == "tanglish";
        let r = zeno_broker::hardware::recommend(&h, tamil);
        let mut caps = b.capabilities();
        caps.insert(0, json!({"id": "speech", "name": "Speech engine", "ok": speech.available, "detail": speech.device.clone().or(speech.reason.clone()).unwrap_or_default()}));
        json!({"hardware": h, "recommendation": r, "capabilities": caps})
    })
    .await
    .map_err(|e| e.to_string())
}

/// Is Ollama running on this PC, and with which models?
#[tauri::command]
async fn ollama_status(state: State<'_, AppState>) -> Result<Value, String> {
    let ep = state.broker.preferences().into_iter().find(|(k, _)| k == "ai_endpoint").map(|(_, v)| v);
    tauri::async_runtime::spawn_blocking(move || match zeno_broker::llm::ollama_models(ep.as_deref()) {
        Ok(models) => json!({"running": true, "models": models}),
        Err(e) => json!({"running": false, "models": [], "error": e}),
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_ai_key(window: tauri::Window, provider: String, key: String) -> Result<(), String> {
    if window.label() != "main" {
        return Err("keys can only be entered in ZENO's main window".into());
    }
    credentials::save(&provider, &key)
}

#[tauri::command]
fn delete_ai_key(window: tauri::Window, provider: String) -> Result<bool, String> {
    if window.label() != "main" {
        return Err("keys can only be removed in ZENO's main window".into());
    }
    Ok(credentials::remove(&provider))
}

/// Model planner: one request through the private sidecar pipe. The key is
/// read for this call only and travels on the pipe, never to disk or logs.
#[allow(dead_code)]
fn sidecar_planner(handle: AppHandle) -> zeno_broker::reasoning::PlannerFn {
    Arc::new(move |req: &zeno_broker::reasoning::PlanRequest| {
        let st = handle.state::<AppState>();
        let sc = st.sidecar.lock().clone();
        let cloud = zeno_broker::reasoning::is_cloud(&req.provider);
        let credential = if cloud { credentials::load(&req.provider) } else { None };
        if cloud && credential.is_none() {
            return Err(format!("no API key is saved for {} (Settings > AI provider)", zeno_broker::reasoning::provider_name(&req.provider)));
        }
        let msg = json!({
            "type": "plan",
            "text": req.text,
            "planner": {"provider": req.provider, "model": req.model, "endpoint": req.endpoint, "credential": credential, "examples": req.examples}
        });
        let v = sc.request(msg, std::time::Duration::from_secs(25))?;
        match v["type"].as_str() {
            Some("plan_result") => {
                let i = &v["intent"];
                Ok(zeno_broker::reasoning::PlanReply {
                    command: i["command"].as_str().map(String::from),
                    clarification: i["clarification"].as_str().map(String::from),
                    confidence: i["confidence"].as_f64().unwrap_or(0.0) as f32,
                })
            }
            Some("error") => Err(v["error"].as_str().unwrap_or("the model planner failed").to_string()),
            _ => Err("unexpected answer from the planner".into()),
        }
    })
}

// ---------------- routine editor ----------------

#[tauri::command]
fn preview_routine(state: State<'_, AppState>, lines: Vec<String>) -> Value {
    state.broker.preview_routine(&lines)
}

#[tauri::command]
fn save_routine_editor(window: tauri::Window, state: State<'_, AppState>, name: String, lines: Vec<String>) -> Result<i64, String> {
    // Only ZENO's own main window may save (overlays and other webviews can't).
    if window.label() != "main" {
        return Err("routines can only be saved from ZENO's main window".into());
    }
    state.broker.save_routine_from_editor(&name, &lines)
}

#[tauri::command]
fn routine_versions(state: State<'_, AppState>, name: String) -> Value {
    json!(state.broker.routine_versions(&name))
}

#[tauri::command]
fn rollback_routine(window: tauri::Window, state: State<'_, AppState>, name: String, version: i64) -> Result<i64, String> {
    if window.label() != "main" {
        return Err("routines can only be changed from ZENO's main window".into());
    }
    state.broker.rollback_routine(&name, version)
}

// ---------------- memory management ----------------

#[tauri::command]
fn forget_preference(state: State<'_, AppState>, key: String) -> Result<bool, String> {
    state.broker.forget_preference(&key)
}

#[tauri::command]
fn clear_memory(state: State<'_, AppState>) -> Result<usize, String> {
    state.broker.clear_memory()
}

#[tauri::command]
fn set_stop_shortcut(app: AppHandle, state: State<'_, AppState>, accel: String) -> Result<(), String> {
    let new: Shortcut = accel.parse().map_err(|_| format!("'{accel}' is not a valid shortcut"))?;
    let gs = app.global_shortcut();
    let mut sc = state.shortcut.lock();
    if let Some(old) = sc.parsed {
        let _ = gs.unregister(old);
    }
    match gs.register(new) {
        Ok(()) => {
            sc.accel = accel.clone();
            sc.parsed = Some(new);
            sc.registered = true;
            sc.error = None;
            drop(sc);
            let _ = state.broker.set_preference("stop_shortcut", &accel);
            state.broker.set_automation_enabled(true, None);
            Ok(())
        }
        Err(e) => {
            // Try to restore the previous one; if that fails too, automation stays off.
            let restored = sc.parsed.map(|old| gs.register(old).is_ok()).unwrap_or(false);
            if !restored {
                sc.registered = false;
                sc.error = Some(e.to_string());
                drop(sc);
                state.broker.set_automation_enabled(false, Some(format!("stop shortcut could not be registered: {e}")));
            }
            Err(format!("could not register {accel}: {e}"))
        }
    }
}

fn register_stop(app: &AppHandle, broker: &Arc<Broker>, accel: &str) -> ShortcutInfo {
    let parsed: Option<Shortcut> = accel.parse().ok();
    let Some(sc) = parsed else {
        broker.set_automation_enabled(false, Some(format!("invalid stop shortcut '{accel}'")));
        return ShortcutInfo { accel: accel.into(), parsed: None, registered: false, error: Some("invalid shortcut".into()) };
    };
    match app.global_shortcut().register(sc) {
        Ok(()) => ShortcutInfo { accel: accel.into(), parsed: Some(sc), registered: true, error: None },
        Err(e) => {
            broker.set_automation_enabled(false, Some(format!("stop shortcut {accel} could not be registered: {e}")));
            ShortcutInfo { accel: accel.into(), parsed: Some(sc), registered: false, error: Some(e.to_string()) }
        }
    }
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show ZENO", true, None::<&str>)?;
    let stop = MenuItem::with_id(app, "stop", "Stop everything", true, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pause", "Pause", true, None::<&str>)?;
    let resume = MenuItem::with_id(app, "resume", "Resume", true, None::<&str>)?;
    let perms = MenuItem::with_id(app, "permissions", "Permissions and privacy", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit ZENO", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&show, &sep, &stop, &pause, &resume, &sep2, &perms, &quit])?;
    let mut tb = TrayIconBuilder::with_id("zeno-tray").tooltip("ZENO").menu(&menu).show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        tb = tb.icon(icon.clone());
    }
    tb.on_menu_event(|app, ev| {
        let st = app.state::<AppState>();
        match ev.id.as_ref() {
            "show" => show_main(app),
            "stop" => {
                st.broker.stop_all();
                st.sidecar.lock().cancel_all();
            }
            "pause" => st.broker.pause(),
            "resume" => st.broker.resume(),
            "permissions" => {
                show_main(app);
                let _ = app.emit("zeno://navigate", "permissions");
            }
            "quit" => {
                st.broker.stop_all();
                st.sidecar.lock().shutdown();
                st.models.stop();
                app.exit(0);
            }
            _ => {}
        }
    })
    .on_tray_icon_event(|tray, ev| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
            show_main(tray.app_handle());
        }
    })
    .build(app)?;
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let st = app.state::<AppState>();
                    let is_stop = st.shortcut.lock().parsed.map(|s| s.id() == shortcut.id()).unwrap_or(false);
                    if is_stop {
                        st.broker.stop_all();
                        st.sidecar.lock().cancel_all();
                    }
                })
                .build(),
        )
        .setup(|app| {
            let handle = app.handle().clone();
            // ZENO_DATA_DIR: run against another data folder (tests, portable use).
            let data_dir = std::env::var_os("ZENO_DATA_DIR").map(std::path::PathBuf::from).unwrap_or_else(|| app.path().app_local_data_dir().expect("app data dir"));
            std::fs::create_dir_all(&data_dir).ok();
            let tmp_dir = data_dir.join("tmp");
            std::fs::create_dir_all(&tmp_dir).ok();
            // Drop any stale audio clips from a previous crash.
            if let Ok(rd) = std::fs::read_dir(&tmp_dir) {
                for e in rd.flatten() {
                    let _ = std::fs::remove_file(e.path());
                }
            }
            let db_path = data_dir.join("zeno.db");
            let emit_handle = handle.clone();
            let sink: zeno_broker::EventSink = Arc::new(move |e: BrokerEvent| {
                let _ = emit_handle.emit("zeno://event", &e);
                match &e {
                    // Proactive notices also go to Windows notifications; they
                    // never take focus.
                    BrokerEvent::Notify { title, body, .. } => {
                        use tauri_plugin_notification::NotificationExt;
                        let _ = emit_handle.notification().builder().title(title).body(body).show();
                    }
                    // A review needs the user: flash ZENO in the taskbar and
                    // show the overlay (no focus change).
                    // Numbers / grid: move the click-through layer over the window.
                    BrokerEvent::Marks { window, hwnd, .. } => marks_overlay::place(&emit_handle, window.as_ref(), *hwnd),
                    BrokerEvent::Review { .. } => {
                        if let Some(w) = emit_handle.get_webview_window("main") {
                            let _ = w.request_user_attention(Some(tauri::UserAttentionType::Critical));
                        }
                        overlay::set_visible(&emit_handle, true);
                    }
                    _ => {}
                }
            });
            let (np, win) = adapters::platform_adapters();
            let broker = match Broker::new_with_desktop(BrokerConfig { db_path: Some(db_path.clone()) }, np, win, adapters::platform_desktop(), adapters::current_session_id(), sink) {
                Ok(b) => b,
                Err(e) => {
                    // Never just vanish: say what stopped ZENO and where the data is.
                    let text = format!("ZENO couldn't open its saved data, so it didn't start. Nothing was changed.\n\n{e}\n\nFile: {}\n\nIf another copy of ZENO is running, close it and try again.", db_path.display());
                    unsafe {
                        use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
                        MessageBoxW(None, &windows::core::HSTRING::from(text), windows::core::w!("ZENO"), MB_OK | MB_ICONERROR);
                    }
                    std::process::exit(1);
                }
            };

            let accel = broker
                .preferences()
                .into_iter()
                .find(|(k, _)| k == "stop_shortcut")
                .map(|(_, v)| v)
                .unwrap_or_else(|| DEFAULT_STOP_SHORTCUT.to_string());
            let shortcut = register_stop(&handle, &broker, &accel);
            // Conversation model (Ollama on this PC, or a cloud provider the
            // user chose): streamed, text only. Cloud keys come from Windows
            // Credential Manager per call. The same client plans requests the
            // parser doesn't know (suggestions are parsed and checked like speech).
            let models: Arc<zeno_broker::local_model::Server> = Arc::default();
            let direct = zeno_broker::llm::chat_fn(Arc::new(|p: &str| credentials::load(p)));
            let m2 = models.clone();
            let chat: zeno_broker::dialogue::ChatFn = Arc::new(move |req, on| {
                if req.provider == "ollama" {
                    m2.ensure(req.endpoint.as_deref())?;
                }
                direct(req, on)
            });
            broker.set_planner(Some(zeno_broker::reasoning::planner_from_chat(chat.clone())));
            broker.set_chat(Some(chat));
            // Connector secrets (calendar address, mail app password) live in
            // Windows Credential Manager and are read per use.
            broker.set_secrets(Some(Arc::new(|name: &str| credentials::load(name))));

            app.manage(AppState {
                broker: broker.clone(),
                prefetch: Mutex::new(HashMap::new()),
                sidecar: Mutex::new(Sidecar::unavailable("starting the local speech engine…")),
                shortcut: Mutex::new(shortcut),
                db_path,
                models: models.clone(),
                model_setup: Arc::default(),
            });
            // A chosen local model is ready before the first question.
            if broker.preferences().iter().any(|(k, v)| k == "ai_provider" && v == "ollama") {
                let (b, m) = (broker.clone(), models.clone());
                std::thread::spawn(move || {
                    let _ = m.ensure(endpoint_of(&b).as_deref());
                });
            }

            // ZENO's automation browser: Playwright from the assistant engine,
            // driving the installed Edge with its own profile (started on first use).
            if let Some((program, args, cwd)) = sidecar::locate(handle.path().resource_dir().ok().as_deref()) {
                if args.iter().any(|a| a == "zeno_assistant") {
                    let args: Vec<String> = args.into_iter().map(|a| if a == "zeno_assistant" { "zeno_assistant.browser".into() } else { a }).collect();
                    let w = zeno_broker::browser::Worker::new(program, args, cwd, data_dir.join("browser-profile"));
                    broker.set_browser(Some(w.as_fn()));
                }
            }
            // Start the speech sidecar off the UI thread; typed commands work meanwhile.
            start_sidecar(handle.clone());
            // Re-list this PC's Start-menu apps in the background (the cached
            // list from last time is already loaded).
            {
                let b = broker.clone();
                std::thread::spawn(move || {
                    b.refresh_apps();
                });
            }
            // Launched at sign-in: stay in the tray until the user opens ZENO.
            if std::env::args().any(|a| a == "--minimized") {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }

            build_tray(&handle)?;
            overlay::create(&handle);
            marks_overlay::create(&handle);
            marks_overlay::watch_foreground(&handle);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // Closing the window keeps ZENO (and the tray Stop) available.
                if window.label() == "main" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            submit_command,
            voice_command,
            stop_all,
            pause,
            resume,
            get_status,
            list_tasks,
            task_steps,
            clear_history,
            list_grants,
            set_grant,
            list_tools,
            get_preferences,
            set_preference,
            export_memory,
            set_stop_shortcut,
            end_dictation,
            dictate_typed,
            voice_keep_warm,
            warm_conversation,
            voice_prefetch,
            resolve_review,
            list_routines,
            delete_routine,
            set_routine_active,
            list_jobs,
            file_results,
            catalog,
            overlay_visible,
            show_main_window,
            list_notifications,
            mark_notifications_read,
            clear_notifications,
            get_alerts,
            set_alerts,
            list_reminders,
            create_reminder,
            cancel_reminder,
            device_status,
            system_snapshot,
            forget_preference,
            clear_memory,
            preview_routine,
            save_routine_editor,
            routine_versions,
            rollback_routine,
            ai_status,
            set_ai_key,
            delete_ai_key,
            setup_info,
            provision_assistant,
            restart_assistant,
            set_autostart,
            db_health,
            db_backup_now,
            overlay_drag,
            overlay_reset_position,
            overlay_size,
            overlay_mic,
            refresh_apps,
            everyday_plan,
            set_everyday_controls,
            list_plugins,
            reload_plugins,
            set_plugin_enabled,
            open_plugins_folder,
            list_schedules,
            ollama_status,
            local_model_status,
            setup_local_model,
            cancel_local_model,
            speak_clip,
            voice_status,
            setup_tamil_voice,
            system_profile
        ])
        .run(tauri::generate_context!())
        .expect("error while running ZENO");
}
