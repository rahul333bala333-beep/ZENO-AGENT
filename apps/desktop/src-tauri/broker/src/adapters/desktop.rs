//! Desktop control beyond Notepad: approved apps, windows, keyboard, UI
//! controls, scrolling, screen reading, audio, media, brightness and system
//! diagnostics. Portable types and the adapter trait live here; the real
//! Windows implementation is `windows_desktop.rs`. Test doubles exist only in
//! test code and never qualify an adapter.

use super::{AdapterError, Identity, Rect};
use crate::cancel::CancelToken;
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::LazyLock;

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
    /// Title contains this (case-insensitive): discovered Store apps whose
    /// process isn't known in advance.
    Title(&'static str),
}

/// Where an app's program is.
#[derive(Debug, Clone, Copy)]
pub enum Exe {
    /// Fixed candidate paths (built-in apps).
    Known(fn() -> Vec<PathBuf>),
    /// One absolute path found by discovery (Start menu entry).
    Path(&'static str),
    /// A Start-menu app ID (Store apps, shortcuts): started through the
    /// shell's Apps folder, never through a command line.
    Shell(&'static str),
}

#[derive(Debug, Clone)]
pub struct AppSpec {
    /// Grant scope value, e.g. "calculator".
    pub id: &'static str,
    pub name: &'static str,
    /// Spoken names (lower case), English and Tanglish spellings.
    pub aliases: &'static [&'static str],
    /// Fixed executable candidates or a Start-menu app ID (never a PATH
    /// lookup or a shell string).
    pub exe: Exe,
    pub matcher: Matcher,
    /// The app is a web browser (URLs may be opened in it for granted sites).
    pub browser: bool,
    /// The app accepts a folder argument (editors, File Explorer).
    pub opens_folders: bool,
    /// Found on this PC's Start menu (not one of the built-in apps).
    pub discovered: bool,
}

impl AppSpec {
    /// Candidate executable paths (empty for Start-menu app IDs).
    pub fn exe_paths(&self) -> Vec<PathBuf> {
        match self.exe {
            Exe::Known(f) => f(),
            Exe::Path(p) => vec![PathBuf::from(p)],
            Exe::Shell(_) => vec![],
        }
    }
    /// The Start-menu app ID, for apps started through the shell.
    pub fn shell_id(&self) -> Option<&'static str> {
        match self.exe {
            Exe::Shell(id) => Some(id),
            _ => None,
        }
    }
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
    let mut v = builtin_catalog();
    v.extend(DISCOVERED.read().iter().cloned());
    v
}

/// The built-in apps (known on every Windows PC or common editors/browsers).
pub fn builtin_catalog() -> Vec<AppSpec> {
    vec![
        AppSpec { id: "notepad", name: "Notepad", aliases: &["notepad", "note pad", "notes app", "நோட்பேட்"], exe: Exe::Known(exe_notepad), matcher: Matcher::Class("Notepad"), browser: false, opens_folders: false, discovered: false },
        AppSpec { id: "calculator", name: "Calculator", aliases: &["calculator", "calc", "கால்குலேட்டர்"], exe: Exe::Known(exe_calc), matcher: Matcher::ClassTitle("ApplicationFrameWindow", "Calculator"), browser: false, opens_folders: false, discovered: false },
        AppSpec { id: "explorer", name: "File Explorer", aliases: &["file explorer", "explorer", "files", "my files"], exe: Exe::Known(exe_explorer), matcher: Matcher::Class("CabinetWClass"), browser: false, opens_folders: true, discovered: false },
        AppSpec { id: "vscode", name: "VS Code", aliases: &["vs code", "vscode", "visual studio code", "code editor"], exe: Exe::Known(exe_vscode), matcher: Matcher::Exe("code.exe"), browser: false, opens_folders: true, discovered: false },
        AppSpec { id: "antigravity", name: "Antigravity", aliases: &["antigravity", "antigravity ide", "anti gravity"], exe: Exe::Known(exe_antigravity), matcher: Matcher::Exe("antigravity ide.exe"), browser: false, opens_folders: true, discovered: false },
        AppSpec { id: "edge", name: "Microsoft Edge", aliases: &["edge", "microsoft edge"], exe: Exe::Known(exe_edge), matcher: Matcher::Exe("msedge.exe"), browser: true, opens_folders: false, discovered: false },
        AppSpec { id: "chrome", name: "Google Chrome", aliases: &["chrome", "google chrome"], exe: Exe::Known(exe_chrome), matcher: Matcher::Exe("chrome.exe"), browser: true, opens_folders: false, discovered: false },
        AppSpec { id: "paint", name: "Paint", aliases: &["paint", "ms paint"], exe: Exe::Known(exe_paint), matcher: Matcher::ClassTitle("MSPaintApp", "Paint"), browser: false, opens_folders: false, discovered: false },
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
    // Speech splits names ("whats app", "you tube music"): compare without spaces,
    // also before " app" was taken off.
    let full = spoken.trim().trim_start_matches("the ").trim().to_lowercase();
    for cand in [full.replace(' ', ""), s.replace(' ', "")] {
        if cand.chars().count() >= 4 {
            if let Some(a) = cat.iter().find(|a| a.aliases.iter().any(|al| al.replace(' ', "") == cand)) {
                return Some(a.clone());
            }
        }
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

/// One active playback device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AudioOutput {
    /// Windows endpoint id.
    pub id: String,
    pub name: String,
    pub default: bool,
}

/// An editable text area of a window. Offsets are characters of `text`,
/// whose lines end with '\n'.
#[derive(Debug, Clone, Serialize)]
pub struct TextField {
    /// UIA runtime id: this exact field while it lives.
    pub key: String,
    pub name: String,
    pub text: String,
    pub selection: Option<(usize, usize)>,
    /// Where typing would go (None = unknown).
    pub caret: Option<usize>,
    pub writable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mouse {
    Double,
    Right,
}

/// Battery wear and use as Windows reports it (None = not reported).
#[derive(Debug, Clone, Default, Serialize)]
pub struct BatteryHealth {
    pub percent: Option<u32>,
    pub plugged_in: Option<bool>,
    pub minutes_left: Option<u32>,
    pub design_mwh: Option<u64>,
    pub full_mwh: Option<u64>,
    pub cycles: Option<u32>,
}

impl BatteryHealth {
    pub fn describe(&self) -> String {
        let Some(p) = self.percent else { return "This PC has no battery that Windows can see.".into() };
        let mut s = match self.plugged_in {
            Some(true) => format!("Battery at {p}%, plugged in."),
            Some(false) => format!("Battery at {p}%, on battery."),
            None => format!("Battery at {p}%."),
        };
        if let Some(m) = self.minutes_left.filter(|_| self.plugged_in == Some(false)) {
            s.push_str(&format!(" Windows estimates {} h {:02} min left.", m / 60, m % 60));
        }
        if let (Some(d), Some(f)) = (self.design_mwh.filter(|d| *d > 0), self.full_mwh) {
            let h = f as f64 * 100.0 / d as f64;
            s.push_str(&format!(" A full charge holds {:.1} of the original {:.1} Wh ({h:.0}%).", f as f64 / 1000.0, d as f64 / 1000.0));
            if h < 60.0 {
                s.push_str(" That's quite worn: a new battery would last clearly longer.");
            }
        }
        if let Some(c) = self.cycles.filter(|c| *c > 0) {
            s.push_str(&format!(" {c} charge cycles so far."));
        }
        s
    }
}

/// What was observed after a drag.
#[derive(Debug, Clone, Default, Serialize)]
pub struct DragSeen {
    /// The dragged item is no longer where it was.
    pub left_source: bool,
    /// An item with its name is now inside the destination and wasn't before.
    pub at_destination: bool,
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
    /// Search with the browser's own find bar. Returns what the bar holds and
    /// its result label ("2/14", "No results"), when it shows one.
    fn find_in_page(&self, _: &Identity, _: &str, _: &CancelToken) -> Result<(String, Option<String>), AdapterError> {
        Err(AdapterError::Unsupported)
    }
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
    /// The text field with the keyboard focus, else the window's largest
    /// editable text area. Password fields are refused.
    fn text_field(&self, _id: &Identity) -> Result<TextField, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    /// Select characters `start..end` of the field, only while its text is
    /// still `text`; returns the selected text read back.
    fn select_text(&self, _id: &Identity, _key: &str, _text: &str, _start: usize, _end: usize, _cancel: &CancelToken) -> Result<String, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    /// Replace the current selection (which must be exactly `selected` in
    /// `text`) and return the field's text afterwards.
    fn replace_selection(&self, _id: &Identity, _key: &str, _text: &str, _selected: &str, _with: &str, _cancel: &CancelToken) -> Result<String, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    /// Visible elements with this name (exact, else unique start), also lists,
    /// panes and documents: possible ends of a drag.
    fn find_items(&self, _id: &Identity, _name: &str) -> Result<Vec<UiTarget>, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    /// Drag one exact element onto another with the mouse. Both must still be
    /// the same element in the same place and not covered; the user taking
    /// the mouse, or a stop, abandons the drag with Esc.
    fn drag(&self, _from: &Identity, _a: &UiTarget, _to: &Identity, _b: &UiTarget, _cancel: &CancelToken) -> Result<DragSeen, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    /// Double or right click exactly this element (same checks as `drag`).
    /// Returns whether the window's content or the foreground changed.
    fn point(&self, _id: &Identity, _t: &UiTarget, _how: Mouse, _cancel: &CancelToken) -> Result<bool, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn battery_health(&self) -> Result<BatteryHealth, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    /// (sensor, °C), only what the hardware reports.
    fn temperatures(&self) -> Result<Vec<(String, f64)>, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    /// Active microphones (listed, never opened).
    fn audio_inputs(&self) -> Result<Vec<AudioOutput>, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn audio_outputs(&self) -> Result<Vec<AudioOutput>, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    /// Make this the default playback device; returns the devices read back.
    fn set_audio_output(&self, _id: &str) -> Result<Vec<AudioOutput>, AdapterError> {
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
        app.shell_id().is_some() || app.exe_paths().iter().any(|p| p.is_file())
    }
    /// Apps on this PC's Start menu (desktop and Store apps).
    fn discover_apps(&self) -> Vec<Discovered> {
        vec![]
    }
    fn network_test(&self) -> Result<NetTest, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn network_activity(&self) -> Result<NetActivity, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn disk_activity(&self) -> Result<DiskActivity, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn startup_items(&self) -> Result<Vec<StartupItem>, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn temp_files(&self, _min_age_days: u64) -> Result<TempFiles, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    /// Process ids that own a visible top-level window.
    fn windowed_pids(&self) -> Vec<u32> {
        vec![]
    }
    /// Catalog apps with visible windows: (app id, name, window count),
    /// in Z order (front first). Unknown apps are not listed.
    fn running_apps(&self) -> Vec<(String, String, usize)> {
        vec![]
    }
    /// Ask the window to close the normal way (WM_CLOSE: the app asks about
    /// unsaved work itself). Never terminates the process.
    fn close_window(&self, _id: &Identity, _timeout_ms: u64) -> Result<CloseOutcome, AdapterError> {
        Err(AdapterError::Unsupported)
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

#[derive(Debug, Clone, Default, Serialize)]
pub struct NetTest {
    /// Name lookup time (None = failed).
    pub dns_ms: Option<u64>,
    /// Connection to the Windows connectivity test site.
    pub web_ms: Option<u64>,
    /// TCP connect times to well-known addresses (None = failed).
    pub connect: Vec<(String, Option<u64>)>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct NetActivity {
    pub rx_bps: u64,
    pub tx_bps: u64,
    pub busiest: Vec<(String, u64)>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct DiskActivity {
    pub read_bps: u64,
    pub write_bps: u64,
    pub busy_percent: u32,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct StartupItem {
    pub name: String,
    pub command: String,
    pub location: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct TempFiles {
    pub folder: String,
    pub count: usize,
    pub bytes: u64,
    pub paths: Vec<PathBuf>,
    pub partial: bool,
}

/// What happened after asking a window to close.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum CloseOutcome {
    Closed,
    /// The app showed a dialog (save / discard): the user decides.
    AskingToSave,
    StillOpen,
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

// ---------- discovered apps (Start menu of this PC) ----------

/// One Start-menu entry as Windows lists it (Get-StartApps): its display
/// name and app ID (a Store AUMID, a known-folder path or a full path).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Discovered {
    pub name: String,
    pub app_id: String,
    /// Absolute program path when the app ID resolves to an existing .exe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exe: Option<String>,
}

static DISCOVERED: LazyLock<RwLock<Vec<AppSpec>>> = LazyLock::new(|| RwLock::new(Vec::new()));
/// Specs already built, by app ID: re-discovery never leaks the same app twice.
static LEAKED: LazyLock<Mutex<HashMap<String, AppSpec>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// Shells, terminals and the registry editor are never launchable by ZENO
/// (code execution / system-wide changes outside any review).
pub fn hard_blocked(name: &str, app_id: &str) -> bool {
    let n = name.to_lowercase();
    let id = app_id.to_lowercase();
    // Interpreters and the Run box execute arbitrary code too.
    if n == "run" || n.starts_with("python 3") && !n.contains("docs") || n.starts_with("node.js") && !n.contains("docs") {
        return true;
    }
    const NAMES: &[&str] = &["command prompt", "powershell", "terminal", "registry editor", "regedit", "wsl", "bash", "git cmd", "developer command prompt", "developer powershell", "x64 native tools", "x86 native tools", "cross tools command prompt", "node.js command prompt", "anaconda prompt", "windows subsystem for linux", "ubuntu", "debian", "kali"];
    const EXES: &[&str] = &["cmd.exe", "powershell.exe", "pwsh.exe", "powershell_ise.exe", "wt.exe", "regedit.exe", "wsl.exe", "bash.exe", "mshta.exe", "wscript.exe", "cscript.exe", "python.exe", "pythonw.exe", "py.exe", "node.exe", "java.exe", "javaw.exe"];
    NAMES.iter().any(|x| n.contains(x)) || EXES.iter().any(|x| id.ends_with(x)) || id.contains("windowsterminal") || id.contains("microsoft.powershell")
}

/// Not an app: documentation, uninstallers, web links, help files.
fn not_an_app(name: &str, app_id: &str) -> bool {
    let n = name.to_lowercase();
    let id = app_id.to_lowercase();
    const WORDS: &[&str] = &["uninstall", "readme", "read me", "documentation", "release notes", "license", "website", "help", "manual", "what's new", "setup", "installer", "repair", "sdk"];
    // Web links on the Start menu ("… on the Web") open a site, not an app.
    WORDS.iter().any(|w| n.contains(w))
        || [".url", ".chm", ".txt", ".pdf", ".html", ".htm", ".rtf", ".lnk"].iter().any(|e| id.ends_with(e))
        || id.starts_with("http://")
        || id.starts_with("https://")
        || n.trim().is_empty()
}

/// Admin consoles, security and remote-access tools, password managers and
/// system configuration: usable with an explicit grant, never part of the
/// Everyday PC Controls preset.
pub fn sensitive_app(name: &str, app_id: &str) -> bool {
    let n = name.to_lowercase();
    let id = app_id.to_lowercase();
    const WORDS: &[&str] = &[
        "control panel", "computer management", "event viewer", "task scheduler", "services", "disk management", "device manager", "group policy",
        "local security", "security", "defender", "firewall", "system configuration", "system information", "resource monitor", "performance monitor",
        "registry", "recovery", "backup", "remote desktop", "anydesk", "teamviewer", "vpn", "password", "1password", "bitwarden", "keepass", "lastpass",
        "dashlane", "authenticator", "wallet", "bank", "odbc", "iscsi", "component services", "print management", "hyper-v", "virtual machine", "virtualbox",
        "vmware", "windows tools", "administrative", "administrator", "disk cleanup", "defragment", "memory diagnostic", "verifier", "debug", "family",
        "quick assist", "steps recorder", "character map", "magnifier", "on-screen keyboard", "narrator", "windows media player legacy", "sandbox",
        "ultraviewer", "rustdesk", "parsec", "splashtop", "chrome remote desktop", "power automate", "voice access", "speech recognition", "cert kit",
        "task manager", "idle", "package manager",
    ];
    WORDS.iter().any(|w| n.contains(w)) || id.ends_with(".msc") || id.starts_with("microsoft.autogenerated")
}

/// "Microsoft To Do" -> "microsoft-to-do".
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').chars().take(48).collect()
}

/// Spoken names for a discovered app: its name, without a vendor prefix or
/// a bracketed edition ("Spotify (Beta)" -> "spotify").
fn aliases_for(name: &str) -> Vec<String> {
    let base = name.to_lowercase();
    let mut v = vec![base.clone()];
    let no_paren = base.split(" (").next().unwrap_or(&base).trim().to_string();
    v.push(no_paren.clone());
    for p in ["microsoft ", "google ", "adobe ", "nvidia ", "intel® ", "intel ", "dell ", "hp ", "lenovo ", "asus "] {
        if let Some(rest) = no_paren.strip_prefix(p) {
            if rest.chars().count() >= 4 {
                v.push(rest.to_string());
            }
        }
    }
    v.retain(|a| !a.is_empty());
    v.dedup();
    v
}

/// Built-in names win: a Start entry that is a built-in app (Calculator,
/// Edge, Chrome, File Explorer, Notepad …) is not added twice.
fn is_builtin(name: &str, exe: Option<&str>) -> bool {
    let n = name.to_lowercase();
    let exe_name = exe.and_then(|e| std::path::Path::new(e).file_name().map(|f| f.to_string_lossy().to_lowercase()));
    builtin_catalog().iter().any(|b| {
        b.aliases.contains(&n.as_str())
            || b.name.to_lowercase() == n
            || match (b.matcher, &exe_name) {
                (Matcher::Exe(x), Some(e)) => x == e,
                _ => false,
            }
    })
}

/// Words ZENO uses for its own commands: an app with one of these names
/// would shadow a command ("settings", "files").
const RESERVED: &[&str] = &["settings", "files", "this", "it", "that", "zeno", "screen", "window", "music", "media", "volume", "brightness", "wifi", "bluetooth", "battery", "network", "power", "reminder", "reminders", "downloads", "documents", "desktop"];

/// Turn Start-menu entries into launchable app specs (pure; no I/O).
pub fn specs_from(items: &[Discovered]) -> Vec<AppSpec> {
    let mut seen: std::collections::HashSet<String> = Default::default();
    let mut out = Vec::new();
    let mut leaked = LEAKED.lock();
    for it in items {
        let name = it.name.trim();
        if hard_blocked(name, &it.app_id) || not_an_app(name, &it.app_id) || is_builtin(name, it.exe.as_deref()) || RESERVED.contains(&name.to_lowercase().as_str()) {
            continue;
        }
        let id = slug(name);
        if id.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        let key = format!("{}|{}|{}", it.app_id, name, it.exe.clone().unwrap_or_default());
        if let Some(sp) = leaked.get(&key) {
            out.push(sp.clone());
            continue;
        }
        let aliases: Vec<&'static str> = aliases_for(name).into_iter().map(leak).collect();
        let (exe, matcher) = match &it.exe {
            Some(p) => {
                let file = std::path::Path::new(p).file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default();
                (Exe::Path(leak(p.clone())), Matcher::Exe(leak(file)))
            }
            None => (Exe::Shell(leak(it.app_id.clone())), Matcher::Title(leak(name.split(" (").next().unwrap_or(name).trim().to_lowercase()))),
        };
        let lname = name.to_lowercase();
        let browser = ["firefox", "brave", "opera", "vivaldi", "arc browser", "tor browser"].iter().any(|b| lname.contains(b));
        let opens_folders = ["visual studio code", "cursor", "zed", "sublime", "notepad++", "intellij", "pycharm", "webstorm", "android studio", "rider", "clion", "goland", "fleet"].iter().any(|e| lname.contains(e));
        let sp = AppSpec { id: leak(id), name: leak(name.to_string()), aliases: Box::leak(aliases.into_boxed_slice()), exe, matcher, browser, opens_folders, discovered: true };
        leaked.insert(key, sp.clone());
        out.push(sp);
    }
    out
}

/// Replace the discovered part of the catalog. Returns how many apps it has.
pub fn set_discovered(items: &[Discovered]) -> usize {
    let mut specs = specs_from(items);
    // Program-matched apps are checked before title-matched ones.
    specs.sort_by_key(|s| matches!(s.matcher, Matcher::Title(_)));
    let n = specs.len();
    *DISCOVERED.write() = specs;
    n
}

/// The discovered apps now in the catalog.
pub fn discovered_apps() -> Vec<AppSpec> {
    DISCOVERED.read().clone()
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
            for p in a.exe_paths() {
                assert!(p.is_absolute(), "{} -> {:?}", a.id, p);
            }
        }
    }

    #[test]
    fn discovery_keeps_apps_and_drops_shells_docs_and_builtins() {
        let d = |n: &str, id: &str, exe: Option<&str>| Discovered { name: n.into(), app_id: id.into(), exe: exe.map(String::from) };
        let items = vec![
            d("Spotify", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", None),
            d("Discord", "com.squirrel.Discord.Discord", None),
            d("Command Prompt", "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\cmd.exe", Some("C:\\Windows\\System32\\cmd.exe")),
            d("Windows PowerShell", "{1AC14E77}\\WindowsPowerShell\\v1.0\\powershell.exe", None),
            d("Terminal", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", None),
            d("Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", None),
            d("Google Chrome", "Chrome", None),
            d("Documentation for UWP Apps", "{7C5A}\\Windows Kits\\10\\Shortcuts\\UWPAppsDocumentation.url", None),
            d("Uninstall Foo", "C:\\foo\\unins000.exe", None),
            d("GeForce Experience", "{6D80}\\NVIDIA GeForce Experience.exe", Some("C:\\Program Files\\NVIDIA Corporation\\NVIDIA GeForce Experience\\NVIDIA GeForce Experience.exe")),
            d("Settings", "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", None),
            d("Spotify", "duplicate", None),
            d("Razer Cortex on the Web", "https://www.razer.com/cortex", None),
        ];
        let specs = specs_from(&items);
        let ids: Vec<&str> = specs.iter().map(|s| s.id).collect();
        assert_eq!(ids, vec!["spotify", "discord", "geforce-experience"], "{ids:?}");
        let sp = &specs[0];
        assert_eq!(sp.shell_id(), Some("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"));
        assert!(sp.exe_paths().is_empty() && sp.discovered);
        assert!(matches!(sp.matcher, Matcher::Title("spotify")));
        let gf = &specs[2];
        assert!(matches!(gf.matcher, Matcher::Exe("nvidia geforce experience.exe")));
        assert!(gf.aliases.contains(&"geforce experience"), "vendor prefix dropped: {:?}", gf.aliases);
    }

    #[test]
    fn discovered_apps_resolve_by_spoken_name_and_sensitive_ones_are_marked() {
        set_discovered(&[Discovered { name: "WhatsApp".into(), app_id: "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App".into(), exe: None }]);
        assert_eq!(resolve_app("whatsapp").unwrap().id, "whatsapp");
        assert_eq!(resolve_app("whats app").unwrap().id, "whatsapp", "near spelling");
        assert!(resolve_app("cmd").is_none());
        assert!(sensitive_app("Computer Management", "Microsoft.AutoGenerated.{8ABD94FB}"));
        assert!(sensitive_app("Bitwarden", "x"));
        assert!(sensitive_app("UltraViewer", "x") && sensitive_app("Power Automate", "x"));
        assert!(hard_blocked("Python 3.12 (64-bit)", "x") && hard_blocked("Run", "x") && !hard_blocked("Python 3.12 Module Docs (64-bit)", "x"));
        assert!(!sensitive_app("WhatsApp", "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App"));
        assert_eq!(slug("Microsoft To Do"), "microsoft-to-do");
        set_discovered(&[]);
    }
}
