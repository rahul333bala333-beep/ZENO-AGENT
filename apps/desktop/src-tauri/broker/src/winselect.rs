//! Which window does "this" mean? (portable, unit-tested selection logic)
//!
//! When ZENO itself is in front, "this" is the window the user was working in
//! before they turned to ZENO. A plain "topmost window that isn't ZENO" walk
//! picks the wrong target on real desktops: vendor helpers (Razer Synapse /
//! Cortex, GPU overlays), shell surfaces, ZENO's own overlays and WebView2
//! helper processes, invisible or minimized windows, zero-size and
//! fully-transparent layered windows all sit high in the Z order.
//!
//! Selection order:
//! 1. The foreground window, if it is an eligible window that is not ZENO's.
//! 2. The last eligible non-ZENO window that held the foreground (recorded by
//!    the adapter's foreground tracker), if it is still the same live window
//!    (handle, pid and process start) and still eligible.
//! 3. Otherwise the Z order: the first eligible window. If a remembered
//!    foreground window disappeared or was minimized, or the first eligible
//!    window is a topmost one in front of a normal one, the choice is
//!    ambiguous and ZENO asks instead of guessing.
//!
//! The chosen window may belong to an unapproved app. That is deliberate: the
//! policy layer then refuses it by name. An unapproved intended window is
//! never silently replaced with the next approved one.

use crate::adapters::Rect;
use serde::Serialize;

/// Everything the selector needs to know about one top-level window.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Candidate {
    pub hwnd: isize,
    pub pid: u32,
    pub process_start: u64,
    /// Lower-case image file name, e.g. "razer synapse.exe".
    pub exe: String,
    pub class: String,
    pub title: String,
    pub visible: bool,
    pub cloaked: bool,
    pub minimized: bool,
    /// Has an owner window (dialogs and popups of another window).
    pub owned: bool,
    pub tool_window: bool,
    pub no_activate: bool,
    /// Layered window with zero opacity, or fully click-through.
    pub transparent: bool,
    pub disabled: bool,
    pub topmost: bool,
    /// DWM frame bounds, physical pixels.
    pub rect: Rect,
    /// The frame intersects some monitor.
    pub on_screen: bool,
    /// Owned by ZENO's process or one of its child processes (WebView2).
    pub zeno: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Exclusion {
    Zeno,
    Invisible,
    Cloaked,
    Minimized,
    Owned,
    ToolWindow,
    NoActivate,
    Transparent,
    Disabled,
    Untitled,
    TooSmall,
    OffScreen,
    Shell,
    Helper,
}

/// Window classes that are Windows shell surfaces, never an app the user means.
const SHELL_CLASSES: &[&str] = &[
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Progman",
    "WorkerW",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "XamlExplorerHostIslandWindow",
    "Windows.UI.Core.CoreWindow",
    "ForegroundStaging",
    "MultitaskingViewFrame",
    "TaskListThumbnailWnd",
    "Shell_InputSwitchTopLevelWindow",
    "EdgeUiInputTopWndClass",
    "NativeHWNDHost",
    "PseudoConsoleWindow",
    "IME",
    "MSCTFIME UI",
    "tooltips_class32",
    "#32768", // menus
    "SysShadow",
];

/// Processes that host shell surfaces or background helpers.
const SHELL_PROCESSES: &[&str] = &[
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "searchapp.exe",
    "textinputhost.exe",
    "lockapp.exe",
    "systemsettingsbroker.exe",
    "widgets.exe",
    "widgetservice.exe",
    "gamebar.exe",
    "gamebarftserver.exe",
    "crossdeviceresume.exe",
];

/// Vendor helper and overlay processes (peripheral software, GPU overlays,
/// updaters). Matched as a prefix of the lower-case image name, or a
/// fragment for vendor names.
const HELPER_PREFIXES: &[&str] = &[
    "razer",
    "rzsynapse",
    "rzsdkservice",
    "rzchromastreamserver",
    "rzappengine",
    "gamemanagerservice",
    "nvidia share",
    "nvidia overlay",
    "nvcontainer",
    "nvsphelper",
    "nvdisplay.container",
    "radeonsoftware",
    "amdrsserv",
    "lghub",
    "logioptionsplus",
    "steelseriesgg",
    "icue",
    "armourycrate",
    "msiafterburner",
    "rtss",
    "discordoverlay",
    "overwolf",
    "onedrive",
    "phoneexperiencehost",
    "msedgewebview2",
];

/// Minimum frame size (physical px) for a window the user can be working in.
const MIN_W: i32 = 120;
const MIN_H: i32 = 60;

pub fn is_shell(c: &Candidate) -> bool {
    SHELL_CLASSES.contains(&c.class.as_str()) || SHELL_PROCESSES.contains(&c.exe.as_str())
}

pub fn is_helper(exe: &str) -> bool {
    let e = exe.to_lowercase();
    HELPER_PREFIXES.iter().any(|p| e.starts_with(p))
}

/// Why a window can't be "this" (None = eligible).
pub fn exclusion(c: &Candidate) -> Option<Exclusion> {
    if c.zeno {
        return Some(Exclusion::Zeno);
    }
    if !c.visible {
        return Some(Exclusion::Invisible);
    }
    if c.cloaked {
        return Some(Exclusion::Cloaked);
    }
    if c.minimized {
        return Some(Exclusion::Minimized);
    }
    if is_shell(c) {
        return Some(Exclusion::Shell);
    }
    if is_helper(&c.exe) {
        return Some(Exclusion::Helper);
    }
    if c.owned {
        return Some(Exclusion::Owned);
    }
    if c.tool_window {
        return Some(Exclusion::ToolWindow);
    }
    if c.no_activate {
        return Some(Exclusion::NoActivate);
    }
    if c.transparent {
        return Some(Exclusion::Transparent);
    }
    if c.disabled {
        return Some(Exclusion::Disabled);
    }
    if c.title.trim().is_empty() {
        return Some(Exclusion::Untitled);
    }
    if c.rect.right - c.rect.left < MIN_W || c.rect.bottom - c.rect.top < MIN_H {
        return Some(Exclusion::TooSmall);
    }
    if !c.on_screen {
        return Some(Exclusion::OffScreen);
    }
    None
}

pub fn eligible(c: &Candidate) -> bool {
    exclusion(c).is_none()
}

/// The last eligible non-ZENO window that held the foreground.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Remembered {
    pub hwnd: isize,
    pub pid: u32,
    pub process_start: u64,
}

impl Remembered {
    pub fn of(c: &Candidate) -> Self {
        Remembered { hwnd: c.hwnd, pid: c.pid, process_start: c.process_start }
    }
    fn is(&self, c: &Candidate) -> bool {
        c.hwnd == self.hwnd && c.pid == self.pid && c.process_start == self.process_start
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    Foreground,
    LastForeground,
    ZOrder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    /// Index into the candidate list.
    One(usize, Basis),
    /// Several plausible windows (indices, best first): ask.
    Ambiguous(Vec<usize>),
    None,
}

/// Pick the window "this" refers to. `cands` are top-level windows in Z order
/// (topmost first); `fg` is the index of the foreground window if listed.
pub fn choose(cands: &[Candidate], fg: Option<usize>, remembered: Option<&Remembered>) -> Choice {
    if let Some(i) = fg {
        if cands.get(i).map(eligible).unwrap_or(false) {
            return Choice::One(i, Basis::Foreground);
        }
    }
    let ok: Vec<usize> = (0..cands.len()).filter(|i| eligible(&cands[*i])).collect();
    let mut remembered_lost = false;
    if let Some(r) = remembered {
        match cands.iter().position(|c| r.is(c)) {
            Some(i) if eligible(&cands[i]) => return Choice::One(i, Basis::LastForeground),
            // Still there but minimized/hidden, or closed: the user changed
            // something since; don't silently fall to whatever is behind.
            _ => remembered_lost = true,
        }
    }
    // Distinct processes among the eligible windows, best first.
    let mut distinct: Vec<usize> = Vec::new();
    for i in &ok {
        if !distinct.iter().any(|j| cands[*j].pid == cands[*i].pid) {
            distinct.push(*i);
        }
    }
    match distinct.len() {
        0 => Choice::None,
        1 => Choice::One(distinct[0], Basis::ZOrder),
        _ => {
            let first = &cands[distinct[0]];
            let second_normal = distinct[1..].iter().any(|i| !cands[*i].topmost);
            if remembered_lost || (first.topmost && second_normal) {
                Choice::Ambiguous(distinct.into_iter().take(3).collect())
            } else {
                Choice::One(distinct[0], Basis::ZOrder)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(hwnd: isize, pid: u32, exe: &str, class: &str, title: &str) -> Candidate {
        Candidate {
            hwnd,
            pid,
            process_start: 7,
            exe: exe.into(),
            class: class.into(),
            title: title.into(),
            visible: true,
            rect: Rect { left: 100, top: 100, right: 900, bottom: 700 },
            on_screen: true,
            ..Default::default()
        }
    }
    fn zeno() -> Candidate {
        Candidate { zeno: true, ..w(1, 99, "zeno-desktop.exe", "Tauri Window", "ZENO") }
    }
    fn notepad() -> Candidate {
        w(10, 100, "notepad.exe", "Notepad", "notes - Notepad")
    }
    fn calc() -> Candidate {
        w(20, 200, "applicationframehost.exe", "ApplicationFrameWindow", "Calculator")
    }

    #[test]
    fn razer_helpers_never_become_the_target() {
        // Razer windows above Notepad: visible, titled, unowned, even topmost.
        let razer = Candidate { topmost: true, ..w(5, 500, "razer synapse.exe", "Chrome_WidgetWin_1", "Razer Synapse") };
        let cortex = w(6, 501, "razercortex.exe", "RazerCortex", "Razer Cortex");
        let engine = w(7, 502, "razerappengine.exe", "Chrome_WidgetWin_1", "Razer App Engine");
        let cands = vec![zeno(), razer, cortex, engine, notepad()];
        assert_eq!(choose(&cands, Some(0), None), Choice::One(4, Basis::ZOrder));
        assert_eq!(exclusion(&cands[1]), Some(Exclusion::Helper));
    }

    #[test]
    fn zeno_overlays_invisible_minimized_and_tiny_windows_are_skipped() {
        let overlay = Candidate { tool_window: true, no_activate: true, topmost: true, ..zeno() };
        let hidden = Candidate { visible: false, ..w(2, 300, "app.exe", "X", "Hidden") };
        let mini = Candidate { minimized: true, ..w(3, 301, "app.exe", "X", "Minimized") };
        let tiny = Candidate { rect: Rect { left: 0, top: 0, right: 1, bottom: 1 }, ..w(4, 302, "app.exe", "X", "Tiny") };
        let ghost = Candidate { transparent: true, ..w(8, 303, "app.exe", "X", "Ghost") };
        let off = Candidate { on_screen: false, ..w(9, 304, "app.exe", "X", "Off screen") };
        let tray = w(11, 305, "explorer.exe", "Shell_TrayWnd", "Taskbar");
        let cands = vec![zeno(), overlay, hidden, mini, tiny, ghost, off, tray, calc()];
        assert_eq!(choose(&cands, Some(0), None), Choice::One(8, Basis::ZOrder));
        let reasons: Vec<_> = cands.iter().map(exclusion).collect();
        assert_eq!(
            reasons,
            vec![
                Some(Exclusion::Zeno),
                Some(Exclusion::Zeno),
                Some(Exclusion::Invisible),
                Some(Exclusion::Minimized),
                Some(Exclusion::TooSmall),
                Some(Exclusion::Transparent),
                Some(Exclusion::OffScreen),
                Some(Exclusion::Shell),
                None
            ]
        );
    }

    #[test]
    fn the_last_foreground_window_wins_over_z_order() {
        // The user worked in Notepad, then clicked ZENO; a browser window
        // that got raised in between (a notification click) is above Notepad.
        let edge = w(30, 400, "msedge.exe", "Chrome_WidgetWin_1", "News - Edge");
        let cands = vec![zeno(), edge, notepad()];
        let r = Remembered::of(&cands[2]);
        assert_eq!(choose(&cands, Some(0), Some(&r)), Choice::One(2, Basis::LastForeground));
    }

    #[test]
    fn an_unapproved_intended_window_is_kept_not_replaced() {
        // The user was in an unapproved app (a bank site in Firefox). The
        // selector returns it; policy refuses it. It never falls through to
        // the approved Notepad behind it.
        let bank = w(40, 600, "firefox.exe", "MozillaWindowClass", "Bank");
        let cands = vec![zeno(), bank, notepad()];
        let r = Remembered::of(&cands[1]);
        assert_eq!(choose(&cands, Some(0), Some(&r)), Choice::One(1, Basis::LastForeground));
        assert_eq!(choose(&cands, Some(0), None), Choice::One(1, Basis::ZOrder));
    }

    #[test]
    fn a_minimized_or_closed_remembered_window_makes_it_ambiguous() {
        let mut np = notepad();
        let r = Remembered::of(&np);
        np.minimized = true;
        let cands = vec![zeno(), calc(), np.clone(), w(30, 400, "msedge.exe", "Chrome_WidgetWin_1", "Edge")];
        assert_eq!(choose(&cands, Some(0), Some(&r)), Choice::Ambiguous(vec![1, 3]));
        // Same pid but a restarted process (new start time) is not the same window.
        let restarted = Candidate { process_start: 8, ..notepad() };
        let cands = vec![zeno(), restarted, calc()];
        assert_eq!(choose(&cands, Some(0), Some(&r)), Choice::Ambiguous(vec![1, 2]));
        // Only one plausible window left: no question needed.
        let cands = vec![zeno(), calc()];
        assert_eq!(choose(&cands, Some(0), Some(&r)), Choice::One(1, Basis::ZOrder));
    }

    #[test]
    fn legitimate_topmost_apps_stay_supported_but_ask_when_competing() {
        let pinned = Candidate { topmost: true, ..calc() };
        // Topmost Calculator was the last foreground: chosen.
        let cands = vec![zeno(), pinned.clone(), notepad()];
        assert_eq!(choose(&cands, Some(0), Some(&Remembered::of(&pinned))), Choice::One(1, Basis::LastForeground));
        // Unknown history: a topmost window in front of a normal one is ambiguous.
        assert_eq!(choose(&cands, Some(0), None), Choice::Ambiguous(vec![1, 2]));
        // Topmost alone: fine.
        let cands = vec![zeno(), pinned];
        assert_eq!(choose(&cands, Some(0), None), Choice::One(1, Basis::ZOrder));
    }

    #[test]
    fn an_eligible_foreground_window_is_used_directly_and_shell_foreground_is_not() {
        let cands = vec![notepad(), calc()];
        assert_eq!(choose(&cands, Some(1), None), Choice::One(1, Basis::Foreground));
        // The taskbar got the foreground (the user clicked it): fall back.
        let tray = w(11, 305, "explorer.exe", "Shell_TrayWnd", "");
        let cands = vec![tray, notepad()];
        assert_eq!(choose(&cands, Some(0), Some(&Remembered::of(&notepad()))), Choice::One(1, Basis::LastForeground));
    }

    #[test]
    fn several_windows_of_one_process_count_once() {
        let a = w(50, 700, "notepad.exe", "Notepad", "a - Notepad");
        let b = w(51, 700, "notepad.exe", "Notepad", "b - Notepad");
        let cands = vec![zeno(), a, b];
        assert_eq!(choose(&cands, Some(0), None), Choice::One(1, Basis::ZOrder));
    }

    #[test]
    fn nothing_eligible_means_none() {
        let cands = vec![zeno(), Candidate { visible: false, ..notepad() }];
        assert_eq!(choose(&cands, Some(0), None), Choice::None);
    }

    #[test]
    fn helper_matching_is_by_image_prefix_only() {
        assert!(is_helper("Razer Synapse 3.exe"));
        assert!(is_helper("razercentralservice.exe"));
        assert!(is_helper("msedgewebview2.exe"));
        assert!(!is_helper("msedge.exe"));
        assert!(!is_helper("notepad.exe"));
        assert!(!is_helper("applicationframehost.exe"));
    }
}
