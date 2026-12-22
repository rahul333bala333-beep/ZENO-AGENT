//! Desktop control beyond Notepad: approved apps, windows, keyboard, UI
//! controls, scrolling, screen reading, audio, media, brightness and system
//! diagnostics. Portable types and the adapter trait live here; the real
//! Windows implementation is `windows_desktop.rs`. Test doubles exist only in
//! test code and never qualify an adapter.

use super::{AdapterError, Identity, Rect};
use crate::cancel::CancelToken;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// How ZENO recognises an approved app's top-level windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Matcher {
    /// Process image file name (case-insensitive), e.g. "msedge.exe".
    Exe(&'static str),
    /// Window class plus a title fragment (Store apps hosted in
    /// ApplicationFrameHost, File Explorer).
    ClassTitle(&'static str, &'static str),
    /// Window class only.
    Class(&'static str),
}

#[derive(Debug, Clone)]
pub struct AppSpec {
    /// Grant scope value, e.g. "calculator".
    pub id: &'static str,
    pub name: &'static str,
    /// Spoken names (lower case), English and Tanglish spellings.
    pub aliases: &'static [&'static str],
    /// Fixed executable candidates (never a PATH lookup or a shell string).
    pub exe: fn() -> Vec<PathBuf>,
    pub matcher: Matcher,
    /// The app is a web browser (URLs may be opened in it for granted sites).
    pub browser: bool,
    /// The app accepts a folder argument (editors, File Explorer).
    pub opens_folders: bool,
}

fn env_path(var: &str, rest: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(|v| PathBuf::from(v).join(rest))
}
fn sys32(name: &str) -> Vec<PathBuf> {
    vec![env_path("SystemRoot", &format!("System32\\{name}")).unwrap_or_else(|| PathBuf::from(format!("C:\\Windows\\System32\\{name}")))]
}
fn exe_notepad() -> Vec<PathBuf> {
    sys32("notepad.exe")
}
fn exe_calc() -> Vec<PathBuf> {
    sys32("calc.exe")
}
fn exe_explorer() -> Vec<PathBuf> {
    vec![env_path("SystemRoot", "explorer.exe").unwrap_or_else(|| PathBuf::from("C:\\Windows\\explorer.exe"))]
}
fn exe_vscode() -> Vec<PathBuf> {
    [
        env_path("LOCALAPPDATA", "Programs\\Microsoft VS Code\\Code.exe"),
        env_path("ProgramFiles", "Microsoft VS Code\\Code.exe"),
    ]
    .into_iter()
    .flatten()
    .collect()
}
fn exe_antigravity() -> Vec<PathBuf> {
    [env_path("LOCALAPPDATA", "Programs\\Antigravity IDE\\Antigravity IDE.exe"), env_path("LOCALAPPDATA", "Programs\\Antigravity\\Antigravity.exe")]
        .into_iter()
        .flatten()
        .collect()
}
fn exe_edge() -> Vec<PathBuf> {
    [env_path("ProgramFiles(x86)", "Microsoft\\Edge\\Application\\msedge.exe"), env_path("ProgramFiles", "Microsoft\\Edge\\Application\\msedge.exe")]
        .into_iter()
        .flatten()
        .collect()
}
fn exe_chrome() -> Vec<PathBuf> {
    [
        env_path("ProgramFiles", "Google\\Chrome\\Application\\chrome.exe"),
        env_path("ProgramFiles(x86)", "Google\\Chrome\\Application\\chrome.exe"),
        env_path("LOCALAPPDATA", "Google\\Chrome\\Application\\chrome.exe"),
    ]
    .into_iter()
    .flatten()
    .collect()
}
fn exe_paint() -> Vec<PathBuf> {
    sys32("mspaint.exe")
}

/// The approved-app catalog: the only apps ZENO can launch or drive. Each
/// still needs an explicit grant in Permissions.
pub fn catalog() -> Vec<AppSpec> {
    vec![
        AppSpec { id: "notepad", name: "Notepad", aliases: &["notepad", "note pad", "notes app", "நோட்பேட்"], exe: exe_notepad, matcher: Matcher::Class("Notepad"), browser: false, opens_folders: false },
        AppSpec { id: "calculator", name: "Calculator", aliases: &["calculator", "calc", "கால்குலேட்டர்"], exe: exe_calc, matcher: Matcher::ClassTitle("ApplicationFrameWindow", "Calculator"), browser: false, opens_folders: false },
        AppSpec { id: "explorer", name: "File Explorer", aliases: &["file explorer", "explorer", "files", "my files"], exe: exe_explorer, matcher: Matcher::Class("CabinetWClass"), browser: false, opens_folders: true },
        AppSpec { id: "vscode", name: "VS Code", aliases: &["vs code", "vscode", "visual studio code", "code editor"], exe: exe_vscode, matcher: Matcher::Exe("code.exe"), browser: false, opens_folders: true },
        AppSpec { id: "antigravity", name: "Antigravity", aliases: &["antigravity", "antigravity ide", "anti gravity"], exe: exe_antigravity, matcher: Matcher::Exe("antigravity ide.exe"), browser: false, opens_folders: true },
        AppSpec { id: "edge", name: "Microsoft Edge", aliases: &["edge", "microsoft edge"], exe: exe_edge, matcher: Matcher::Exe("msedge.exe"), browser: true, opens_folders: false },
        AppSpec { id: "chrome", name: "Google Chrome", aliases: &["chrome", "google chrome"], exe: exe_chrome, matcher: Matcher::Exe("chrome.exe"), browser: true, opens_folders: false },
        AppSpec { id: "paint", name: "Paint", aliases: &["paint", "ms paint"], exe: exe_paint, matcher: Matcher::ClassTitle("MSPaintApp", "Paint"), browser: false, opens_folders: false },
    ]
}

pub fn app_by_id(id: &str) -> Option<AppSpec> {
    catalog().into_iter().find(|a| a.id == id)
}

/// Resolve a spoken app name (exact alias first, then a near spelling).
pub fn resolve_app(spoken: &str) -> Option<AppSpec> {
    let s = spoken.trim().trim_start_matches("the ").trim().to_lowercase();
    let s = s.trim_end_matches(" app").trim_end_matches(" window").trim();
    let cat = catalog();
    if let Some(a) = cat.iter().find(|a| a.aliases.contains(&s) || a.id == s) {
        return Some(a.clone());
    }
    // Near spellings from speech recognition ("calculater", "note pat").
    let mut best: Option<(usize, &AppSpec)> = None;
    for a in &cat {
        for al in a.aliases {
            let d = crate::fuzzy::distance(s, al);
            let limit = if al.chars().count() >= 6 { 2 } else { 1 };
            if d <= limit && best.map(|(bd, _)| d < bd).unwrap_or(true) {
                best = Some((d, a));
            }
        }
    }
    best.map(|(_, a)| a.clone())
}

/// A top-level window ZENO observed.
#[derive(Debug, Clone, Serialize)]
pub struct WinInfo {
    pub identity: Identity,
    pub title: String,
    pub class: String,
    pub exe: String,
    pub minimized: bool,
    pub maximized: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShowCmd {
    Minimize,
    Maximize,
    Restore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScrollDir {
    Up,
    Down,
    Left,
    Right,
}

/// A keyboard shortcut from the allow-list (see `keys.rs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chord {
    pub label: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Windows virtual-key code.
    pub vk: u16,
}

#[derive(Debug, Clone, Serialize)]
pub struct Control {
    pub kind: String,
    pub name: String,
}

/// One visible control that can be numbered or found under a grid cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UiTarget {
    /// UI Automation runtime id: identifies this exact element while it lives.
    pub key: String,
    pub kind: String,
    pub name: String,
    /// Physical screen pixels.
    pub rect: Rect,
    pub enabled: bool,
    pub password: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScreenSummary {
    pub app: String,
    pub title: String,
    pub focused: Option<Control>,
    /// Named interactive controls that are on screen (buttons, links, fields,
    /// tabs, menu items), in tree order, capped.
    pub controls: Vec<Control>,
    /// Visible static text, capped.
    pub text: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Invoked {
    pub kind: String,
    pub name: String,
    pub pattern: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AudioState {
    pub device: String,
    /// 0..=100
    pub volume: u32,
    pub muted: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct MediaState {
    pub app: String,
    pub title: String,
    pub artist: String,
    /// "playing", "paused", "stopped", ...
    pub status: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaOp {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProcUse {
    pub name: String,
    pub pid: u32,
    /// Share of total CPU capacity over the sample, %.
    pub cpu: f64,
    pub memory_mb: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiskUse {
    pub drive: String,
    pub free_gb: f64,
    pub total_gb: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct GpuUse {
    pub name: String,
    pub utilization: u32,
    pub memory_used_mb: u64,
    pub memory_total_mb: u64,
    pub temperature_c: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SystemSnapshot {
    pub sample_ms: u64,
    pub cpu: f64,
    pub logical_cpus: u32,
    pub memory_used_mb: u64,
    pub memory_total_mb: u64,
    pub top_cpu: Vec<ProcUse>,
    pub top_memory: Vec<ProcUse>,
    pub disks: Vec<DiskUse>,
    /// Only when telemetry exists (nvidia-smi); never estimated.
    pub gpu: Option<GpuUse>,
    pub battery_percent: Option<u32>,
    pub on_battery: Option<bool>,
    pub uptime_h: f64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct WifiState {
    pub adapter: String,
    pub connected: bool,
    pub ssid: Option<String>,
    /// 0..=100 signal quality.
    pub signal: Option<u32>,
    pub radio_on: Option<bool>,
}

/// Device and network state; every field is only what Windows reported
/// (None = not available on this PC).
#[derive(Debug, Clone, Serialize, Default)]
pub struct DeviceStatus {
    pub wifi: Option<WifiState>,
    pub bluetooth_on: Option<bool>,
    pub bluetooth_connected: Vec<String>,
    pub network_connected: Option<bool>,
    pub internet: Option<bool>,
    pub power_plan: Option<String>,
    pub battery_percent: Option<u32>,
    pub on_battery: Option<bool>,
    pub charging: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerPlan {
    pub guid: String,
    pub name: String,
    pub active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum SessionOp {
    Lock,
    Sleep,
    Restart { delay_s: u32 },
    Shutdown { delay_s: u32 },
    CancelShutdown,
}

/// What "this" refers to (see `winselect`).
#[derive(Debug, Clone)]
pub enum ThisWindow {
    One(WinInfo),
    /// Several plausible windows, best first: ZENO asks which one.
    Ambiguous(Vec<WinInfo>),
    None,
}

pub trait DesktopAdapter: Send + Sync {
    /// Visible top-level windows of an approved app.
    fn windows_of(&self, app: &AppSpec) -> Vec<WinInfo>;
    /// Start the app (optionally with one argument: a folder or URL) and
    /// return the new window. Fails if no new window appears.
    fn launch(&self, app: &AppSpec, arg: Option<&str>, cancel: &CancelToken, timeout_ms: u64) -> Result<WinInfo, AdapterError>;
    /// Bring the window to the front and verify it is the foreground window.
    fn focus(&self, id: &Identity) -> Result<(), AdapterError>;
    fn foreground(&self) -> Option<WinInfo>;
    /// The topmost app window not owned by `exclude_pid` (the window the user
    /// was looking at before typing into ZENO).
    fn previous_window(&self, exclude_pid: u32) -> Option<WinInfo>;
    /// The window "this" means: the eligible foreground window, else the
    /// last eligible window that held the foreground before ZENO, else the
    /// Z order (asking when it is ambiguous). ZENO's own windows, shell
    /// surfaces, vendor helpers and hidden/minimized/tiny windows never count.
    fn this_window(&self, own_pid: u32) -> ThisWindow {
        match self.foreground().filter(|w| w.identity.pid != own_pid).or_else(|| self.previous_window(own_pid)) {
            Some(w) => ThisWindow::One(w),
            None => ThisWindow::None,
        }
    }
    fn window(&self, id: &Identity) -> Option<WinInfo>;
    fn is_alive(&self, id: &Identity) -> bool;
    /// Minimize / maximize / restore and report the observed state.
    fn show(&self, id: &Identity, cmd: ShowCmd) -> Result<ShowCmd, AdapterError>;
    fn bounds(&self, id: &Identity) -> Result<Rect, AdapterError>;
    fn set_bounds(&self, id: &Identity, r: &Rect) -> Result<Rect, AdapterError>;
    /// Snap to the left/right half of the window's display; (before, after).
    fn snap(&self, id: &Identity, left: bool) -> Result<(Rect, Rect), AdapterError>;
    /// Send an allow-listed shortcut, only while `id` is the foreground window.
    fn send_chord(&self, id: &Identity, chord: &Chord, cancel: &CancelToken) -> Result<(), AdapterError>;
    /// Type into the focused, empty, non-password text field of `id` and
    /// return what the field holds afterwards.
    fn type_in_focused_field(&self, id: &Identity, text: &str, cancel: &CancelToken) -> Result<String, AdapterError>;
    /// Find one on-screen control by name and invoke it (UI Automation).
    fn invoke_named(&self, id: &Identity, name: &str, cancel: &CancelToken) -> Result<Invoked, AdapterError>;
    /// Names of on-screen controls matching `name` (for ambiguity/sensitivity checks).
    fn find_named(&self, id: &Identity, name: &str) -> Result<Vec<Control>, AdapterError>;
    /// Scroll by pages; returns the scroll position (%) before and after, or
    /// None when the app exposes no position (then the result is unverified).
    fn scroll(&self, id: &Identity, dir: ScrollDir, pages: u32, cancel: &CancelToken) -> Result<(Option<f64>, Option<f64>), AdapterError>;
    fn describe(&self, id: &Identity) -> Result<ScreenSummary, AdapterError>;
    /// OCR of the window's own pixels (Windows.Media.Ocr), in memory only.
    fn ocr(&self, id: &Identity) -> Result<String, AdapterError>;
    fn audio(&self) -> Result<AudioState, AdapterError>;
    fn set_volume(&self, percent: u32) -> Result<AudioState, AdapterError>;
    fn set_mute(&self, mute: bool) -> Result<AudioState, AdapterError>;
    fn media(&self) -> Result<Option<MediaState>, AdapterError>;
    fn media_control(&self, op: MediaOp) -> Result<Option<MediaState>, AdapterError>;
    fn brightness(&self) -> Result<u32, AdapterError>;
    fn set_brightness(&self, percent: u32) -> Result<u32, AdapterError>;
    fn system_snapshot(&self, sample_ms: u64, cancel: &CancelToken) -> Result<SystemSnapshot, AdapterError>;
    /// Open a granted document with its default app, or a folder in File
    /// Explorer (`ShellExecute` "open" verb). Returns the observed window if one appeared.
    fn open_path(&self, path: &std::path::Path) -> Result<Option<WinInfo>, AdapterError>;
    /// Move files to the Recycle Bin (undoable by the user from the bin).
    fn recycle(&self, paths: &[PathBuf]) -> Result<(), AdapterError>;
    /// Visible interactive controls of the window (for numbering).
    fn targets(&self, _id: &Identity) -> Result<Vec<UiTarget>, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    /// The interactive control under a screen point, only if it belongs to
    /// this window (for the grid).
    fn target_at(&self, _id: &Identity, _x: i32, _y: i32) -> Result<Option<UiTarget>, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    /// Press (invoke / select / toggle / expand) or focus exactly this
    /// control, after checking it still has the same identity, name and place.
    fn activate(&self, _id: &Identity, _t: &UiTarget, _cancel: &CancelToken) -> Result<Invoked, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    /// Read the clipboard's text once (never cached).
    fn clipboard(&self) -> Result<crate::clip::Clip, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    /// Wi-Fi, Bluetooth, connectivity, power plan and battery as reported.
    fn devices(&self) -> Result<DeviceStatus, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn power_plans(&self) -> Result<Vec<PowerPlan>, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    /// Activate one listed plan; returns the plans read back afterwards.
    fn set_power_plan(&self, _guid: &str) -> Result<Vec<PowerPlan>, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    /// Lock / sleep / delayed restart or shutdown / cancel a pending one.
    fn session(&self, _op: SessionOp) -> Result<String, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    /// Visible app windows whose title suggests unsaved changes ("*name",
    /// "● name"), as "App: title".
    fn unsaved_windows(&self) -> Vec<String> {
        vec![]
    }
    /// Open an allow-listed URI (ms-settings: pages) with the shell.
    fn open_uri(&self, _uri: &str) -> Result<(), AdapterError> {
        Err(AdapterError::Unsupported)
    }
    /// Whether the app's executable is present on this PC.
    fn is_installed(&self, app: &AppSpec) -> bool {
        (app.exe)().iter().any(|p| p.is_file())
    }
    /// Hand a message to the default mail app as a draft (mailto:). Never sends.
    fn open_mailto(&self, _uri: &str) -> Result<(), AdapterError> {
        Err(AdapterError::Unsupported)
    }
    /// Whether the interactive session is locked (None = unknown).
    fn session_locked(&self) -> Option<bool> {
        None
    }
    /// Windows failing IsHungAppWindow: ("pid:start", app label).
    fn hung_windows(&self) -> Vec<(String, String)> {
        vec![]
    }
}

/// Titles that mark unsaved changes: Notepad/Office "*name", VS Code "● name".
pub fn title_suggests_unsaved(title: &str) -> bool {
    let t = title.trim_start();
    t.starts_with('*') || t.starts_with('●') || t.contains(" *") || title.contains("(Unsaved)") || title.to_lowercase().contains("unsaved")
}

/// Refuses everything (non-Windows builds and tests that don't need it).
pub struct NoDesktop;

impl DesktopAdapter for NoDesktop {
    fn windows_of(&self, _: &AppSpec) -> Vec<WinInfo> {
        vec![]
    }
    fn launch(&self, _: &AppSpec, _: Option<&str>, _: &CancelToken, _: u64) -> Result<WinInfo, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn focus(&self, _: &Identity) -> Result<(), AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn foreground(&self) -> Option<WinInfo> {
        None
    }
    fn previous_window(&self, _: u32) -> Option<WinInfo> {
        None
    }
    fn window(&self, _: &Identity) -> Option<WinInfo> {
        None
    }
    fn is_alive(&self, _: &Identity) -> bool {
        false
    }
    fn show(&self, _: &Identity, _: ShowCmd) -> Result<ShowCmd, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn bounds(&self, _: &Identity) -> Result<Rect, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn set_bounds(&self, _: &Identity, _: &Rect) -> Result<Rect, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn snap(&self, _: &Identity, _: bool) -> Result<(Rect, Rect), AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn send_chord(&self, _: &Identity, _: &Chord, _: &CancelToken) -> Result<(), AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn type_in_focused_field(&self, _: &Identity, _: &str, _: &CancelToken) -> Result<String, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn invoke_named(&self, _: &Identity, _: &str, _: &CancelToken) -> Result<Invoked, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn find_named(&self, _: &Identity, _: &str) -> Result<Vec<Control>, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn scroll(&self, _: &Identity, _: ScrollDir, _: u32, _: &CancelToken) -> Result<(Option<f64>, Option<f64>), AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn describe(&self, _: &Identity) -> Result<ScreenSummary, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn ocr(&self, _: &Identity) -> Result<String, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn audio(&self) -> Result<AudioState, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn set_volume(&self, _: u32) -> Result<AudioState, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn set_mute(&self, _: bool) -> Result<AudioState, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn media(&self) -> Result<Option<MediaState>, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn media_control(&self, _: MediaOp) -> Result<Option<MediaState>, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn brightness(&self) -> Result<u32, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn set_brightness(&self, _: u32) -> Result<u32, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn system_snapshot(&self, _: u64, _: &CancelToken) -> Result<SystemSnapshot, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn open_path(&self, _: &std::path::Path) -> Result<Option<WinInfo>, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn recycle(&self, _: &[PathBuf]) -> Result<(), AdapterError> {
        Err(AdapterError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_names_resolve_with_near_spellings() {
        assert_eq!(resolve_app("Calculator").unwrap().id, "calculator");
        assert_eq!(resolve_app("the calculater app").unwrap().id, "calculator");
        assert_eq!(resolve_app("VS code").unwrap().id, "vscode");
        assert_eq!(resolve_app("Edge").unwrap().id, "edge");
        assert_eq!(resolve_app("file explorer").unwrap().id, "explorer");
        assert_eq!(resolve_app("நோட்பேட்").unwrap().id, "notepad");
        assert!(resolve_app("cmd").is_none());
        assert!(resolve_app("powershell").is_none());
        assert!(resolve_app("registry editor").is_none());
    }

    #[test]
    fn catalog_uses_fixed_paths_only() {
        for a in catalog() {
            for p in (a.exe)() {
                assert!(p.is_absolute(), "{} -> {:?}", a.id, p);
            }
        }
    }
}
