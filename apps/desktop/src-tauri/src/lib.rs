//! ZENO desktop shell. Authorisation, cancellation, scheduling and execution
//! live in the broker crate; this layer wires it to the UI, the tray, the
//! global stop shortcut and the speech sidecar.

mod sidecar;

use base64::Engine;
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use sidecar::{Sidecar, SpeechStatus};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use zeno_broker::broker::{Outcome, StopReport};
use zeno_broker::contracts::Source;
use zeno_broker::policy::Grant;
use zeno_broker::store::{RecoveryReport, StepRow, TaskRow};
use zeno_broker::{adapters, parser, registry, Broker, BrokerConfig, BrokerEvent};

pub const DEFAULT_STOP_SHORTCUT: &str = "Ctrl+Alt+Q";
const MAX_AUDIO_BYTES: usize = 10 * 1024 * 1024;

struct ShortcutInfo {
    accel: String,
    parsed: Option<Shortcut>,
    registered: bool,
    error: Option<String>,
}

struct AppState {
    broker: Arc<Broker>,
    sidecar: Mutex<Arc<Sidecar>>,
    shortcut: Mutex<ShortcutInfo>,
    db_path: PathBuf,
    tmp_dir: PathBuf,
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
    outcome: Option<Outcome>,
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

#[tauri::command]
async fn voice_command(state: State<'_, AppState>, wav_base64: String, language: String) -> Result<VoiceResult, String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(wav_base64.as_bytes()).map_err(|_| "bad audio".to_string())?;
    if bytes.len() > MAX_AUDIO_BYTES || bytes.len() < 44 || &bytes[0..4] != b"RIFF" {
        return Err("audio must be a WAV clip under 10 MB".into());
    }
    let lang = match language.as_str() {
        "en" | "ta" => language.clone(),
        _ => "auto".to_string(),
    };
    let sc = state.sidecar.lock().clone();
    let b = state.broker.clone();
    let tmp = state.tmp_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        use rand::RngCore;
        let mut r = [0u8; 8];
        rand::rng().fill_bytes(&mut r);
        let path = tmp.join(format!("utt-{}.wav", hex::encode(r)));
        std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
        let res = sc.transcribe(&path, &lang);
        // Raw audio is dropped immediately after use.
        let _ = std::fs::remove_file(&path);
        let (text, detected, prob) = res?;
        let text = text.trim().to_string();
        if text.is_empty() {
            return Ok(VoiceResult { transcript: text, detected_language: detected, language_probability: prob, outcome: None });
        }
        let outcome = b.handle(&text, Source::Voice);
        Ok(VoiceResult { transcript: text, detected_language: detected, language_probability: prob, outcome: Some(outcome) })
    })
    .await
    .map_err(|e| e.to_string())?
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
        recovery: state.broker.recovery_report(),
        parser_version: parser::PARSER_VERSION,
        registry_version: registry::REGISTRY_VERSION,
        db_path: state.db_path.to_string_lossy().to_string(),
    }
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
fn set_grant(state: State<'_, AppState>, scope_kind: String, scope_value: String, allow: bool) -> Result<(), String> {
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
fn set_preference(state: State<'_, AppState>, key: String, value: String) -> Result<(), String> {
    state.broker.set_preference(&key, &value)
}

/// "What do you remember?" export: preferences and grants only.
#[tauri::command]
fn export_memory(state: State<'_, AppState>) -> Value {
    json!({
        "preferences": get_preferences(state.clone()),
        "grants": state.broker.grants(),
        "note": "Task history keeps redacted summaries for 7 days. Raw audio, typed text, screenshots and credentials are never stored."
    })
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
            let data_dir = app.path().app_local_data_dir().expect("app data dir");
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
            });
            let (np, win) = adapters::platform_adapters();
            let broker = Broker::new(BrokerConfig { db_path: Some(db_path.clone()) }, np, win, adapters::current_session_id(), sink)
                .map_err(|e| format!("broker: {e}"))?;

            let accel = broker
                .preferences()
                .into_iter()
                .find(|(k, _)| k == "stop_shortcut")
                .map(|(_, v)| v)
                .unwrap_or_else(|| DEFAULT_STOP_SHORTCUT.to_string());
            let shortcut = register_stop(&handle, &broker, &accel);

            app.manage(AppState {
                broker: broker.clone(),
                sidecar: Mutex::new(Sidecar::unavailable("starting the local speech engine…")),
                shortcut: Mutex::new(shortcut),
                db_path,
                tmp_dir,
            });

            // Start the speech sidecar off the UI thread; typed commands work meanwhile.
            let resource_dir = app.path().resource_dir().ok();
            let h2 = handle.clone();
            let audio_dir = data_dir.join("tmp");
            std::thread::spawn(move || {
                let sc = match sidecar::locate(resource_dir.as_deref()) {
                    Some((prog, args, cwd)) => Sidecar::start(&prog, &args, &cwd, &audio_dir),
                    None => Sidecar::unavailable(
                        "Local speech engine not installed. Run scripts\\setup-assistant.ps1 (Python 3.11+, faster-whisper). Typed commands work without it.",
                    ),
                };
                let st = h2.state::<AppState>();
                *st.sidecar.lock() = sc;
                let _ = h2.emit("zeno://speech", st.sidecar.lock().status());
            });

            build_tray(&handle)?;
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
            set_stop_shortcut
        ])
        .run(tauri::generate_context!())
        .expect("error while running ZENO");
}
