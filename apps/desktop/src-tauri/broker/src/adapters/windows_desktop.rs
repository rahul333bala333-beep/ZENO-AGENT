//! Real Windows desktop adapter: approved app windows, focus, show state,
//! allow-listed shortcuts, UI Automation controls, scrolling, screen
//! summaries, OCR, audio endpoint volume, media sessions, display
//! brightness, system diagnostics and shell open / Recycle Bin.
//!
//! Every write is followed by a read of the observed state; callers turn
//! missing evidence into "unverified", never "verified".

use super::desktop::*;
use super::uia::{self, Uia};
use super::{AdapterError, Identity, Rect};
use crate::cancel::CancelToken;
use crate::winselect::{self, Candidate, Choice, Remembered};
use parking_lot::Mutex;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_CONTROL, VK_LMENU, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Default)]
pub struct WinDesktop;

// ------------------------------------------------------------------ windows

pub fn exe_of(pid: u32) -> String {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

fn file_name_lower(p: &str) -> String {
    Path::new(p).file_name().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn is_cloaked(h: HWND) -> bool {
    let mut v: u32 = 0;
    unsafe {
        DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut v as *mut u32 as *mut _, std::mem::size_of::<u32>() as u32).is_ok() && v != 0
    }
}

/// An app's main windows: visible, not cloaked, unowned, titled, not tool windows.
fn is_app_window(h: HWND) -> bool {
    unsafe {
        if !uia::is_visible(h) || is_cloaked(h) {
            return false;
        }
        if GetWindow(h, GW_OWNER).map(|o| !o.0.is_null()).unwrap_or(false) {
            return false;
        }
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TOOLWINDOW.0 != 0 {
            return false;
        }
    }
    !uia::window_title(h).trim().is_empty()
}

fn identity_of(h: HWND, app: &str) -> Identity {
    let pid = uia::window_pid(h);
    Identity {
        session_id: uia::session_of(pid).unwrap_or(u32::MAX),
        pid,
        process_start: uia::process_start(pid).unwrap_or(0),
        top_hwnd: uia::hwnd_val(h),
        editor_hwnd: 0,
        document: uia::window_title(h),
        doc_id: format!("hwnd:{}", uia::hwnd_val(h)),
        app: app.to_string(),
    }
}

fn info_of(h: HWND, app: &str) -> WinInfo {
    let pid = uia::window_pid(h);
    unsafe {
        WinInfo {
            identity: identity_of(h, app),
            title: uia::window_title(h),
            class: uia::class_name(h),
            exe: file_name_lower(&exe_of(pid)),
            minimized: IsIconic(h).as_bool(),
            maximized: IsZoomed(h).as_bool(),
        }
    }
}

fn matches(h: HWND, m: Matcher) -> bool {
    match m {
        Matcher::Exe(name) => file_name_lower(&exe_of(uia::window_pid(h))) == name,
        Matcher::Class(c) => uia::class_name(h) == c,
        Matcher::ClassTitle(c, t) => uia::class_name(h) == c && uia::window_title(h).contains(t),
        Matcher::Title(t) => title_names(&uia::window_title(h), t),
    }
}

/// The title names the app as a whole word ("Spotify Premium", "Chat - WhatsApp").
pub fn title_names(title: &str, name: &str) -> bool {
    let t = title.to_lowercase();
    let mut from = 0;
    while let Some(i) = t[from..].find(name) {
        let s = from + i;
        let e = s + name.len();
        let before = t[..s].chars().next_back().map(|c| !c.is_alphanumeric()).unwrap_or(true);
        let after = t[e..].chars().next().map(|c| !c.is_alphanumeric()).unwrap_or(true);
        if before && after {
            return true;
        }
        from = e;
    }
    false
}

/// Which catalog app (if any) owns a window.
pub fn app_of_window(h: HWND) -> Option<AppSpec> {
    catalog().into_iter().find(|a| matches(h, a.matcher))
}

pub(super) fn hwnd(id: &Identity) -> HWND {
    uia::hwnd_from(id.top_hwnd)
}

pub(super) fn alive(id: &Identity) -> bool {
    let h = hwnd(id);
    uia::is_window(h)
        && uia::window_pid(h) == id.pid
        && uia::process_start(id.pid).unwrap_or(0) == id.process_start
        && uia::session_of(id.pid) == Some(id.session_id)
}

fn frame(h: HWND) -> Result<Rect, AdapterError> {
    let mut r = RECT::default();
    unsafe {
        DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut _, std::mem::size_of::<RECT>() as u32)
            .map_err(|e| AdapterError::Other(format!("window bounds: {e}")))?;
    }
    Ok(Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom })
}

pub(super) fn key(vk: u16, up: bool) -> INPUT {
    let mut flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    // Navigation keys are "extended" keys on the keyboard.
    if matches!(vk, 0x21..=0x28 | 0x2D | 0x2E) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}

/// Bring a window to the front. Windows only lets the foreground process
/// move the foreground freely, so when ZENO is in the background the input
/// queues are attached briefly; the result is always re-checked.
pub(super) fn force_foreground(h: HWND) -> bool {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
            std::thread::sleep(Duration::from_millis(150));
        }
        if SetForegroundWindow(h).as_bool() && GetForegroundWindow() == h {
            return true;
        }
        let fg = GetForegroundWindow();
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let me = GetCurrentThreadId();
        let attached = fg_thread != 0 && fg_thread != me && AttachThreadInput(me, fg_thread, true).as_bool();
        // A synthetic Alt press releases the foreground lock (documented
        // SetForegroundWindow condition: "the calling process received the last input event").
        let alt = [key(VK_LMENU.0, false), key(VK_LMENU.0, true)];
        SendInput(&alt, std::mem::size_of::<INPUT>() as i32);
        let _ = BringWindowToTop(h);
        let ok = SetForegroundWindow(h).as_bool();
        if attached {
            let _ = AttachThreadInput(me, fg_thread, false);
        }
        std::thread::sleep(Duration::from_millis(120));
        ok && GetForegroundWindow() == h || GetForegroundWindow() == h
    }
}

// ------------------------------------------------------------------ "this" window

fn info_for(h: HWND) -> WinInfo {
    let app = app_of_window(h).map(|a| a.id).unwrap_or("unapproved");
    info_of(h, app)
}

/// ZENO's process and its descendants (WebView2 renderers, the sidecar).
/// Refreshed at most every 3 s.
fn zeno_pids(own: u32) -> HashSet<u32> {
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    static CACHE: Mutex<Option<(Instant, u32, HashSet<u32>)>> = Mutex::new(None);
    if let Some((t, o, set)) = CACHE.lock().as_ref() {
        if *o == own && t.elapsed() < Duration::from_secs(3) {
            return set.clone();
        }
    }
    let mut pairs: Vec<(u32, u32)> = Vec::new();
    unsafe {
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            if Process32FirstW(snap, &mut e).is_ok() {
                loop {
                    pairs.push((e.th32ProcessID, e.th32ParentProcessID));
                    if Process32NextW(snap, &mut e).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
    }
    let mut set: HashSet<u32> = HashSet::from([own]);
    // Breadth-first over parent links; bounded so a pid cycle can't spin.
    for _ in 0..6 {
        let before = set.len();
        for (pid, parent) in &pairs {
            if *pid != 0 && set.contains(parent) {
                set.insert(*pid);
            }
        }
        if set.len() == before {
            break;
        }
    }
    *CACHE.lock() = Some((Instant::now(), own, set.clone()));
    set
}

/// Everything `winselect` needs about one top-level window.
fn candidate(h: HWND, zeno: &HashSet<u32>) -> Candidate {
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::Graphics::Gdi::{MonitorFromRect, MONITOR_DEFAULTTONULL};
    let pid = uia::window_pid(h);
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let minimized = IsIconic(h).as_bool();
        let rect = frame(h).unwrap_or_default();
        let mut transparent = false;
        if ex & WS_EX_LAYERED.0 != 0 {
            if ex & WS_EX_TRANSPARENT.0 != 0 {
                transparent = true;
            }
            let (mut key, mut alpha, mut flags) = (COLORREF(0), 255u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
            if GetLayeredWindowAttributes(h, Some(&mut key), Some(&mut alpha), Some(&mut flags)).is_ok() && flags.0 & LWA_ALPHA.0 != 0 && alpha == 0 {
                transparent = true;
            }
        }
        let r = RECT { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom };
        let on_screen = !MonitorFromRect(&r, MONITOR_DEFAULTTONULL).0.is_null();
        Candidate {
            hwnd: uia::hwnd_val(h),
            pid,
            process_start: uia::process_start(pid).unwrap_or(0),
            exe: file_name_lower(&exe_of(pid)),
            class: uia::class_name(h),
            title: uia::window_title(h),
            visible: uia::is_visible(h),
            cloaked: is_cloaked(h),
            minimized,
            owned: GetWindow(h, GW_OWNER).map(|o| !o.0.is_null()).unwrap_or(false),
            tool_window: ex & WS_EX_TOOLWINDOW.0 != 0,
            no_activate: ex & WS_EX_NOACTIVATE.0 != 0,
            transparent,
            disabled: style & WS_DISABLED.0 != 0,
            topmost: ex & WS_EX_TOPMOST.0 != 0,
            rect,
            on_screen,
            zeno: zeno.contains(&pid),
        }
    }
}

/// Last eligible non-ZENO foreground window (the window the user was in
/// before turning to ZENO).
static LAST_FOREGROUND: Mutex<Option<Remembered>> = Mutex::new(None);

/// Poll the foreground window (4 Hz, only re-evaluated when it changes) and
/// remember the last eligible one that isn't ZENO's. Started once.
pub fn start_foreground_tracker() {
    static STARTED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    STARTED.get_or_init(|| {
        let own = std::process::id();
        let _ = std::thread::Builder::new().name("zeno-foreground".into()).spawn(move || {
            let mut last = 0isize;
            let mut checked = Instant::now();
            loop {
                std::thread::sleep(Duration::from_millis(250));
                let h = uia::foreground();
                let v = uia::hwnd_val(h);
                if v == 0 || (v == last && checked.elapsed() < Duration::from_secs(2)) {
                    continue;
                }
                last = v;
                checked = Instant::now();
                let c = candidate(h, &zeno_pids(own));
                if winselect::eligible(&c) {
                    *LAST_FOREGROUND.lock() = Some(Remembered::of(&c));
                }
            }
        });
    });
}

/// Diagnostics (zeno-cli windows): every visible top-level window with its
/// exclusion reason, and what "this" resolves to.
pub fn explain_windows() -> (Vec<(Candidate, Option<winselect::Exclusion>)>, Option<Remembered>) {
    let zp = zeno_pids(std::process::id());
    let list = uia::top_level_windows()
        .into_iter()
        .filter(|h| uia::is_visible(*h))
        .map(|h| {
            let c = candidate(h, &zp);
            let x = winselect::exclusion(&c);
            (c, x)
        })
        .collect();
    (list, LAST_FOREGROUND.lock().clone())
}

// ------------------------------------------------------------------ UIA helpers

pub(super) fn uia_window(u: &Uia, id: &Identity) -> Result<IUIAutomationElement, AdapterError> {
    if !alive(id) {
        return Err(AdapterError::Stale);
    }
    u.from_hwnd(hwnd(id)).map_err(AdapterError::Inaccessible)
}

/// On-screen elements of a window, capped (browser trees can be huge).
pub(super) fn onscreen(u: &Uia, root: &IUIAutomationElement, cap: usize) -> Vec<IUIAutomationElement> {
    unsafe {
        let Ok(cond) = u.a.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &windows::Win32::System::Variant::VARIANT::from(false)) else {
            return vec![];
        };
        let Ok(arr) = root.FindAll(TreeScope_Descendants, &cond) else { return vec![] };
        let n = arr.Length().unwrap_or(0).min(cap as i32);
        (0..n).filter_map(|i| arr.GetElement(i).ok()).collect()
    }
}

pub(super) fn kind_name(ct: i32) -> &'static str {
    match UIA_CONTROLTYPE_ID(ct) {
        x if x == UIA_ButtonControlTypeId => "button",
        x if x == UIA_HyperlinkControlTypeId => "link",
        x if x == UIA_EditControlTypeId => "text field",
        x if x == UIA_ComboBoxControlTypeId => "combo box",
        x if x == UIA_CheckBoxControlTypeId => "check box",
        x if x == UIA_RadioButtonControlTypeId => "option",
        x if x == UIA_TabItemControlTypeId => "tab",
        x if x == UIA_MenuItemControlTypeId => "menu item",
        x if x == UIA_ListItemControlTypeId => "list item",
        x if x == UIA_TreeItemControlTypeId => "tree item",
        x if x == UIA_SplitButtonControlTypeId => "button",
        x if x == UIA_DocumentControlTypeId => "document",
        x if x == UIA_TextControlTypeId => "text",
        _ => "",
    }
}

fn interactive(ct: i32) -> bool {
    matches!(
        kind_name(ct),
        "button" | "link" | "text field" | "combo box" | "check box" | "option" | "tab" | "menu item" | "list item" | "tree item"
    )
}

pub(super) fn norm_name(s: &str) -> String {
    s.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ").trim_matches(|c: char| !c.is_alphanumeric()).to_string()
}

/// Exact name matches first; if none, a unique "starts with" match.
fn named(u: &Uia, id: &Identity, name: &str) -> Result<Vec<(IUIAutomationElement, Control)>, AdapterError> {
    let root = uia_window(u, id)?;
    let want = norm_name(name);
    let mut exact = Vec::new();
    let mut prefix = Vec::new();
    for e in onscreen(u, &root, 4000) {
        let i = uia::info(&e);
        if !interactive(i.control_type) || i.name.trim().is_empty() {
            continue;
        }
        let n = norm_name(&i.name);
        let c = Control { kind: kind_name(i.control_type).into(), name: i.name.clone() };
        if n == want {
            exact.push((e, c));
        } else if n.starts_with(&want) && want.len() >= 3 {
            prefix.push((e, c));
        }
    }
    Ok(if exact.is_empty() { prefix } else { exact })
}

/// Invoke / select / toggle / expand one control through its UIA pattern.
fn press(e: &IUIAutomationElement, c: &Control) -> Result<Invoked, AdapterError> {
    unsafe {
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
            p.Invoke().map_err(|x| AdapterError::Other(x.to_string()))?;
            return Ok(Invoked { kind: c.kind.clone(), name: c.name.clone(), pattern: "invoke".into() });
        }
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
            p.Select().map_err(|x| AdapterError::Other(x.to_string()))?;
            let sel = p.CurrentIsSelected().map(|b| b.as_bool()).unwrap_or(false);
            return Ok(Invoked { kind: c.kind.clone(), name: c.name.clone(), pattern: format!("select (selected: {sel})") });
        }
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
            p.Toggle().map_err(|x| AdapterError::Other(x.to_string()))?;
            let st = p.CurrentToggleState().map(|s| s.0).unwrap_or(-1);
            return Ok(Invoked { kind: c.kind.clone(), name: c.name.clone(), pattern: format!("toggle (state {st})") });
        }
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId) {
            p.Expand().map_err(|x| AdapterError::Other(x.to_string()))?;
            return Ok(Invoked { kind: c.kind.clone(), name: c.name.clone(), pattern: "expand".into() });
        }
    }
    Err(AdapterError::Other(format!("\"{}\" cannot be activated through UI Automation", c.name)))
}

/// A numberable control, or None if the element is not interactive.
fn ui_target(e: &IUIAutomationElement) -> Option<UiTarget> {
    let i = uia::info(e);
    if !interactive(i.control_type) || i.offscreen {
        return None;
    }
    unsafe {
        let r = e.CurrentBoundingRectangle().ok()?;
        Some(UiTarget {
            key: uia::runtime_id(e)?,
            kind: kind_name(i.control_type).into(),
            name: i.name.trim().to_string(),
            rect: Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom },
            enabled: e.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false),
            password: e.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false),
        })
    }
}

// ------------------------------------------------------------------ trait impl

impl DesktopAdapter for WinDesktop {
    fn windows_of(&self, app: &AppSpec) -> Vec<WinInfo> {
        uia::top_level_windows()
            .into_iter()
            .filter(|h| is_app_window(*h) && matches(*h, app.matcher))
            .map(|h| info_of(h, app.id))
            .collect()
    }

    fn launch(&self, app: &AppSpec, arg: Option<&str>, cancel: &CancelToken, timeout_ms: u64) -> Result<WinInfo, AdapterError> {
        // Start-menu apps (Store apps, shortcuts) start through the shell's
        // Apps folder: no command line, no arguments.
        let shell = app.shell_id();
        let exe = match shell {
            Some(_) => explorer_exe(),
            None => app
                .exe_paths()
                .into_iter()
                .find(|p| p.is_file())
                .ok_or_else(|| AdapterError::Other(format!("{} is not installed in its usual location", app.name)))?,
        };
        if shell.is_some() && arg.is_some() {
            return Err(AdapterError::Other(format!("{} can't be opened with a file or address", app.name)));
        }
        let before: HashSet<isize> = self.windows_of(app).iter().map(|w| w.identity.top_hwnd).collect();
        let all_before: HashSet<isize> = uia::top_level_windows().into_iter().map(uia::hwnd_val).collect();
        let fg_before = uia::foreground();
        let title_before = uia::window_title(fg_before);
        if cancel.is_cancelled() {
            return Err(AdapterError::Cancelled);
        }
        // The app gets no handles of ZENO's (no inherited pipes or files).
        let shell_arg = shell.map(|id| format!("shell:AppsFolder\\{id}"));
        let args: Vec<&str> = shell_arg.as_deref().or(arg).into_iter().collect();
        super::spawn::spawn_detached(&exe, &args).map_err(|e| AdapterError::Other(format!("could not start {}: {e}", app.name)))?;
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        while Instant::now() < deadline {
            if cancel.is_cancelled() {
                return Err(AdapterError::Cancelled);
            }
            let now = self.windows_of(app);
            let fresh: Vec<&WinInfo> = now.iter().filter(|w| !before.contains(&w.identity.top_hwnd)).collect();
            if fresh.len() == 1 {
                let w = fresh[0].clone();
                // Give the window a moment to take the foreground.
                std::thread::sleep(Duration::from_millis(200));
                let h = uia::hwnd_from(w.identity.top_hwnd);
                if uia::foreground() != h {
                    force_foreground(h);
                }
                return Ok(info_of(h, app.id));
            }
            if fresh.len() > 1 {
                return Err(AdapterError::Other(format!("more than one new {} window appeared; not guessing", app.name)));
            }
            // A Start-menu app whose title doesn't name it: accept the one new
            // window that took the foreground (not ZENO's, not one from before).
            if shell.is_some() && fresh.is_empty() {
                let fg = uia::foreground();
                let v = uia::hwnd_val(fg);
                if !fg.0.is_null() && !all_before.contains(&v) && uia::is_visible(fg) && !zeno_pids(std::process::id()).contains(&uia::window_pid(fg)) {
                    std::thread::sleep(Duration::from_millis(300));
                    if uia::is_window(fg) {
                        return Ok(info_of(fg, app.id));
                    }
                }
            }
            // Browsers open a URL as a tab in an existing window: accept the
            // existing window only if it came forward with a changed title.
            if app.browser && arg.is_some() {
                let fg = uia::foreground();
                if before.contains(&uia::hwnd_val(fg)) && (fg != fg_before || uia::window_title(fg) != title_before) {
                    std::thread::sleep(Duration::from_millis(600));
                    return Ok(info_of(fg, app.id));
                }
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        Err(AdapterError::NoNewWindow(format!("{} did not show a new window in {} s", app.name, timeout_ms / 1000)))
    }

    fn focus(&self, id: &Identity) -> Result<(), AdapterError> {
        if !alive(id) {
            return Err(AdapterError::Stale);
        }
        if force_foreground(hwnd(id)) {
            Ok(())
        } else {
            Err(AdapterError::NotFocused)
        }
    }

    fn foreground(&self) -> Option<WinInfo> {
        let h = uia::foreground();
        if h.0.is_null() {
            return None;
        }
        let app = app_of_window(h).map(|a| a.id).unwrap_or("unapproved");
        Some(info_of(h, app))
    }

    fn previous_window(&self, exclude_pid: u32) -> Option<WinInfo> {
        // EnumWindows walks top-level windows in Z order, topmost first.
        let zp = zeno_pids(exclude_pid);
        uia::top_level_windows()
            .into_iter()
            .filter(|h| uia::is_visible(*h))
            .find(|h| winselect::eligible(&candidate(*h, &zp)))
            .map(info_for)
    }

    fn this_window(&self, own_pid: u32) -> ThisWindow {
        start_foreground_tracker();
        let zp = zeno_pids(own_pid);
        let fg = uia::foreground();
        let hs: Vec<HWND> = uia::top_level_windows().into_iter().filter(|h| *h == fg || uia::is_visible(*h)).collect();
        let cands: Vec<Candidate> = hs.iter().map(|h| candidate(*h, &zp)).collect();
        let fgi = hs.iter().position(|h| *h == fg && !fg.0.is_null());
        let remembered = LAST_FOREGROUND.lock().clone();
        match winselect::choose(&cands, fgi, remembered.as_ref()) {
            Choice::One(i, _) => ThisWindow::One(info_for(hs[i])),
            Choice::Ambiguous(v) => ThisWindow::Ambiguous(v.into_iter().map(|i| info_for(hs[i])).collect()),
            Choice::None => ThisWindow::None,
        }
    }

    fn window(&self, id: &Identity) -> Option<WinInfo> {
        alive(id).then(|| info_of(hwnd(id), &id.app))
    }

    fn is_alive(&self, id: &Identity) -> bool {
        alive(id)
    }

    fn show(&self, id: &Identity, cmd: ShowCmd) -> Result<ShowCmd, AdapterError> {
        if !alive(id) {
            return Err(AdapterError::Stale);
        }
        let h = hwnd(id);
        unsafe {
            let sw = match cmd {
                ShowCmd::Minimize => SW_MINIMIZE,
                ShowCmd::Maximize => SW_MAXIMIZE,
                ShowCmd::Restore => SW_RESTORE,
            };
            let _ = ShowWindow(h, sw);
            std::thread::sleep(Duration::from_millis(250));
            let observed = if IsIconic(h).as_bool() {
                ShowCmd::Minimize
            } else if IsZoomed(h).as_bool() {
                ShowCmd::Maximize
            } else {
                ShowCmd::Restore
            };
            Ok(observed)
        }
    }

    fn bounds(&self, id: &Identity) -> Result<Rect, AdapterError> {
        if !alive(id) {
            return Err(AdapterError::Stale);
        }
        frame(hwnd(id))
    }

    fn set_bounds(&self, id: &Identity, r: &Rect) -> Result<Rect, AdapterError> {
        if !alive(id) {
            return Err(AdapterError::Stale);
        }
        use super::WindowAdapter;
        super::windows_window::WinWindow.set_bounds(id, r)
    }

    fn snap(&self, id: &Identity, left: bool) -> Result<(Rect, Rect), AdapterError> {
        use super::WindowAdapter;
        super::windows_window::WinWindow.snap(id, left, &CancelToken::detached())
    }

    fn send_chord(&self, id: &Identity, chord: &Chord, cancel: &CancelToken) -> Result<(), AdapterError> {
        if !alive(id) {
            return Err(AdapterError::Stale);
        }
        let h = hwnd(id);
        if uia::foreground() != h && !force_foreground(h) {
            return Err(AdapterError::NotFocused);
        }
        if cancel.is_cancelled() {
            return Err(AdapterError::Cancelled);
        }
        let mut seq = Vec::new();
        let mods: Vec<u16> = [(chord.ctrl, VK_CONTROL.0), (chord.alt, VK_MENU.0), (chord.shift, VK_SHIFT.0)]
            .into_iter()
            .filter(|(on, _)| *on)
            .map(|(_, vk)| vk)
            .collect();
        for m in &mods {
            seq.push(key(*m, false));
        }
        seq.push(key(chord.vk, false));
        seq.push(key(chord.vk, true));
        for m in mods.iter().rev() {
            seq.push(key(*m, true));
        }
        // Last check right before dispatch: still the same foreground window.
        if uia::foreground() != h {
            return Err(AdapterError::NotFocused);
        }
        let sent = unsafe { SendInput(&seq, std::mem::size_of::<INPUT>() as i32) };
        if sent as usize != seq.len() {
            return Err(AdapterError::Other("Windows blocked the key input (a higher-privilege window may be in front)".into()));
        }
        std::thread::sleep(Duration::from_millis(120));
        Ok(())
    }

    fn find_in_page(&self, id: &Identity, text: &str, cancel: &CancelToken) -> Result<(String, Option<String>), AdapterError> {
        let find = Chord { label: "Ctrl+F".into(), ctrl: true, alt: false, shift: false, vk: b'F' as u16 };
        self.send_chord(id, &find, cancel)?;
        let u = Uia::new().map_err(AdapterError::Inaccessible)?;
        // The find bar's own edit field, not a field of the page: it sits
        // outside every web document.
        let walker = unsafe { u.a.ControlViewWalker() }.map_err(|e| AdapterError::Inaccessible(e.to_string()))?;
        let in_page = |e: &IUIAutomationElement| {
            let mut cur = Some(e.clone());
            for _ in 0..40 {
                let Some(c) = cur else { return false };
                if uia::info(&c).control_type == UIA_DocumentControlTypeId.0 {
                    return true;
                }
                cur = unsafe { walker.GetParentElement(&c) }.ok();
            }
            true
        };
        let t0 = Instant::now();
        let bar = loop {
            if cancel.is_cancelled() {
                return Err(AdapterError::Cancelled);
            }
            if let Some(f) = u.focused() {
                let own = unsafe { f.CurrentProcessId().unwrap_or(0) } as u32 == id.pid;
                if own && uia::info(&f).control_type == UIA_EditControlTypeId.0 && !in_page(&f) {
                    break f;
                }
            }
            if t0.elapsed() > Duration::from_secs(3) {
                return Err(AdapterError::Other("the browser's find bar didn't open".into()));
            }
            std::thread::sleep(Duration::from_millis(80));
        };
        // Ctrl+F selects an earlier search, so typing replaces it.
        // Edge shows the bar as its own small window of the same process.
        let top = uia::foreground();
        if uia::window_pid(top) != id.pid {
            return Err(AdapterError::NotFocused);
        }
        super::windows_notepad::send_unicode(text, top, cancel)?;
        std::thread::sleep(Duration::from_millis(700));
        let back = uia::element_text(&bar).unwrap_or_default();
        // The bar's result label: "1/3", "1 of 3" or "No results".
        let count = unsafe { walker.GetParentElement(&bar) }.ok().and_then(|p| u.descendants(&p).ok()).and_then(|v| {
            v.iter().map(uia::info).filter(|i| i.control_type == UIA_StatusBarControlTypeId.0 || i.control_type == UIA_TextControlTypeId.0).map(|i| i.name).find(|n| !n.trim().is_empty())
        });
        Ok((back, count))
    }

    fn type_in_focused_field(&self, id: &Identity, text: &str, cancel: &CancelToken) -> Result<String, AdapterError> {
        let u = Uia::new().map_err(AdapterError::Inaccessible)?;
        if !alive(id) {
            return Err(AdapterError::Stale);
        }
        if uia::foreground() != hwnd(id) {
            return Err(AdapterError::NotFocused);
        }
        let f = u.focused().ok_or(AdapterError::NotFocused)?;
        // The focused element must belong to the target window's process.
        let fpid = unsafe { f.CurrentProcessId().unwrap_or(0) } as u32;
        if fpid != id.pid && !matches!(id.app.as_str(), "calculator" | "paint") {
            return Err(AdapterError::NotFocused);
        }
        unsafe {
            if f.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false) {
                return Err(AdapterError::Other("handback: the focused field is a password field".into()));
            }
        }
        let i = uia::info(&f);
        let ct = UIA_CONTROLTYPE_ID(i.control_type);
        if ct != UIA_EditControlTypeId && ct != UIA_ComboBoxControlTypeId && ct != UIA_DocumentControlTypeId {
            return Err(AdapterError::Other(format!("the focused control is a {} , not a text field", kind_name(i.control_type).trim())));
        }
        let read = |f: &IUIAutomationElement| if ct == UIA_DocumentControlTypeId { uia::element_text(f) } else { uia::field_text(f) };
        let current = read(&f).unwrap_or_default();
        if !current.trim().is_empty() {
            return Err(AdapterError::NotEmpty);
        }
        if cancel.is_cancelled() {
            return Err(AdapterError::Cancelled);
        }
        uia::set_value(&f, text).map_err(AdapterError::Inaccessible)?;
        std::thread::sleep(Duration::from_millis(100));
        read(&f).map_err(AdapterError::Inaccessible)
    }

    fn invoke_named(&self, id: &Identity, name: &str, cancel: &CancelToken) -> Result<Invoked, AdapterError> {
        let u = Uia::new().map_err(AdapterError::Inaccessible)?;
        let found = named(&u, id, name)?;
        let distinct: HashSet<String> = found.iter().map(|(_, c)| format!("{}|{}", c.kind, c.name)).collect();
        if found.is_empty() {
            return Err(AdapterError::Other(format!("no control named \"{name}\" is on screen")));
        }
        if distinct.len() > 1 || found.len() > 1 {
            return Err(AdapterError::Other(format!("ambiguous: {} controls match \"{name}\"", found.len())));
        }
        let (e, c) = &found[0];
        if cancel.is_cancelled() {
            return Err(AdapterError::Cancelled);
        }
        press(e, c)
    }

    fn targets(&self, id: &Identity) -> Result<Vec<UiTarget>, AdapterError> {
        let u = Uia::new().map_err(AdapterError::Inaccessible)?;
        let root = uia_window(&u, id)?;
        Ok(onscreen(&u, &root, 4000).iter().filter_map(ui_target).collect())
    }

    fn target_at(&self, id: &Identity, x: i32, y: i32) -> Result<Option<UiTarget>, AdapterError> {
        // The window's own visible controls, not a screen hit test: ZENO's
        // grid layer (or any window on top) can't be mistaken for the target,
        // and the result is inside this window by construction. The smallest
        // control containing the point wins (a button over its pane).
        let inside = |t: &UiTarget| x >= t.rect.left && x < t.rect.right && y >= t.rect.top && y < t.rect.bottom;
        Ok(self
            .targets(id)?
            .into_iter()
            .filter(|t| t.enabled && inside(t))
            .min_by_key(|t| ((t.rect.right - t.rect.left) as i64) * ((t.rect.bottom - t.rect.top) as i64)))
    }

    fn activate(&self, id: &Identity, t: &UiTarget, cancel: &CancelToken) -> Result<Invoked, AdapterError> {
        let u = Uia::new().map_err(AdapterError::Inaccessible)?;
        let root = uia_window(&u, id)?;
        let e = onscreen(&u, &root, 4000)
            .into_iter()
            .find(|e| uia::runtime_id(e).as_deref() == Some(t.key.as_str()))
            .ok_or(AdapterError::Stale)?;
        let now = ui_target(&e).ok_or(AdapterError::Stale)?;
        let close = |a: i32, b: i32| (a - b).abs() <= 4;
        let same_place = close(now.rect.left, t.rect.left) && close(now.rect.top, t.rect.top) && close(now.rect.right, t.rect.right) && close(now.rect.bottom, t.rect.bottom);
        if now.name != t.name || now.kind != t.kind || !same_place || !now.enabled {
            return Err(AdapterError::Stale);
        }
        if cancel.is_cancelled() {
            return Err(AdapterError::Cancelled);
        }
        let c = Control { kind: now.kind.clone(), name: now.name.clone() };
        if now.kind == "text field" || now.kind == "combo box" {
            uia::set_focus(&e).map_err(AdapterError::Inaccessible)?;
            // Done only when the keyboard is really there.
            let t0 = Instant::now();
            while !unsafe { e.CurrentHasKeyboardFocus() }.map(|b| b.as_bool()).unwrap_or(false) {
                if t0.elapsed() > Duration::from_millis(800) {
                    return Err(AdapterError::NotFocused);
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            return Ok(Invoked { kind: c.kind, name: c.name, pattern: "focus, keyboard confirmed there".into() });
        }
        press(&e, &c)
    }

    fn text_field(&self, id: &Identity) -> Result<TextField, AdapterError> {
        super::win_edit::text_field(id)
    }
    fn select_text(&self, id: &Identity, key: &str, text: &str, start: usize, end: usize, cancel: &CancelToken) -> Result<String, AdapterError> {
        super::win_edit::select_text(id, key, text, start, end, cancel)
    }
    fn replace_selection(&self, id: &Identity, key: &str, text: &str, selected: &str, with: &str, cancel: &CancelToken) -> Result<String, AdapterError> {
        super::win_edit::replace_selection(id, key, text, selected, with, cancel)
    }
    fn find_items(&self, id: &Identity, name: &str) -> Result<Vec<UiTarget>, AdapterError> {
        super::win_edit::find_items(id, name)
    }
    fn drag(&self, from: &Identity, a: &UiTarget, to: &Identity, b: &UiTarget, cancel: &CancelToken) -> Result<DragSeen, AdapterError> {
        super::win_edit::drag(from, a, to, b, cancel)
    }
    fn point(&self, id: &Identity, t: &UiTarget, how: Mouse, cancel: &CancelToken) -> Result<bool, AdapterError> {
        super::win_edit::point(id, t, how, cancel)
    }
    fn battery_health(&self) -> Result<BatteryHealth, AdapterError> {
        super::win_diag::battery_health()
    }
    fn temperatures(&self) -> Result<Vec<(String, f64)>, AdapterError> {
        Ok(super::win_diag::temperatures())
    }
    fn audio_inputs(&self) -> Result<Vec<AudioOutput>, AdapterError> {
        super::win_system::audio_devices(true)
    }
    fn audio_outputs(&self) -> Result<Vec<AudioOutput>, AdapterError> {
        super::win_system::audio_outputs()
    }
    fn set_audio_output(&self, id: &str) -> Result<Vec<AudioOutput>, AdapterError> {
        super::win_system::set_audio_output(id)
    }

    fn find_named(&self, id: &Identity, name: &str) -> Result<Vec<Control>, AdapterError> {
        let u = Uia::new().map_err(AdapterError::Inaccessible)?;
        Ok(named(&u, id, name)?.into_iter().map(|(_, c)| c).collect())
    }

    fn scroll(&self, id: &Identity, dir: ScrollDir, pages: u32, cancel: &CancelToken) -> Result<(Option<f64>, Option<f64>), AdapterError> {
        let u = Uia::new().map_err(AdapterError::Inaccessible)?;
        let root = uia_window(&u, id)?;
        let vertical = matches!(dir, ScrollDir::Up | ScrollDir::Down);
        // The largest on-screen element that can scroll in that direction.
        let mut best: Option<(i64, IUIAutomationScrollPattern)> = None;
        let mut cands = vec![root.clone()];
        cands.extend(onscreen(&u, &root, 3000));
        for e in cands {
            unsafe {
                let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId) else { continue };
                let can = if vertical { p.CurrentVerticallyScrollable() } else { p.CurrentHorizontallyScrollable() };
                if !can.map(|b| b.as_bool()).unwrap_or(false) {
                    continue;
                }
                let r = e.CurrentBoundingRectangle().unwrap_or_default();
                let area = ((r.right - r.left) as i64) * ((r.bottom - r.top) as i64);
                if best.as_ref().map(|(a, _)| area > *a).unwrap_or(true) {
                    best = Some((area, p));
                }
            }
        }
        let (_, p) = best.ok_or_else(|| AdapterError::Other("this window exposes no scrollable area to UI Automation".into()))?;
        let pos = |p: &IUIAutomationScrollPattern| unsafe {
            let v = if vertical { p.CurrentVerticalScrollPercent() } else { p.CurrentHorizontalScrollPercent() };
            v.ok().filter(|x| *x >= 0.0)
        };
        let before = pos(&p);
        let (h, v) = match dir {
            ScrollDir::Down => (ScrollAmount_NoAmount, ScrollAmount_LargeIncrement),
            ScrollDir::Up => (ScrollAmount_NoAmount, ScrollAmount_LargeDecrement),
            ScrollDir::Right => (ScrollAmount_LargeIncrement, ScrollAmount_NoAmount),
            ScrollDir::Left => (ScrollAmount_LargeDecrement, ScrollAmount_NoAmount),
        };
        for _ in 0..pages.clamp(1, 20) {
            if cancel.is_cancelled() {
                return Err(AdapterError::Cancelled);
            }
            unsafe { p.Scroll(h, v).map_err(|e| AdapterError::Other(format!("scroll: {e}")))? };
            std::thread::sleep(Duration::from_millis(60));
        }
        std::thread::sleep(Duration::from_millis(120));
        Ok((before, pos(&p)))
    }

    fn describe(&self, id: &Identity) -> Result<ScreenSummary, AdapterError> {
        let u = Uia::new().map_err(AdapterError::Inaccessible)?;
        let root = uia_window(&u, id)?;
        let mut controls = Vec::new();
        let mut text = Vec::new();
        let mut seen = HashSet::new();
        for e in onscreen(&u, &root, 2500) {
            let i = uia::info(&e);
            let name = i.name.trim().to_string();
            if name.is_empty() || name.chars().count() > 120 || !seen.insert(name.clone()) {
                continue;
            }
            if interactive(i.control_type) {
                if controls.len() < 40 {
                    controls.push(Control { kind: kind_name(i.control_type).into(), name });
                }
            } else if UIA_CONTROLTYPE_ID(i.control_type) == UIA_TextControlTypeId && text.len() < 30 {
                text.push(name);
            }
        }
        let focused = u.focused().and_then(|f| {
            let fpid = unsafe { f.CurrentProcessId().unwrap_or(0) } as u32;
            let i = uia::info(&f);
            (fpid == id.pid).then(|| Control { kind: kind_name(i.control_type).to_string(), name: i.name })
        });
        let app = app_by_id(&id.app).map(|a| a.name.to_string()).unwrap_or_else(|| id.app.clone());
        Ok(ScreenSummary { app, title: uia::window_title(hwnd(id)), focused, controls, text })
    }

    fn ocr(&self, id: &Identity) -> Result<String, AdapterError> {
        if !alive(id) {
            return Err(AdapterError::Stale);
        }
        super::win_ocr::ocr_window(hwnd(id))
    }

    fn audio(&self) -> Result<AudioState, AdapterError> {
        super::win_system::audio_state()
    }
    fn set_volume(&self, percent: u32) -> Result<AudioState, AdapterError> {
        super::win_system::set_volume(percent)
    }
    fn set_mute(&self, mute: bool) -> Result<AudioState, AdapterError> {
        super::win_system::set_mute(mute)
    }
    fn media(&self) -> Result<Option<MediaState>, AdapterError> {
        super::win_system::media_state()
    }
    fn media_control(&self, op: MediaOp) -> Result<Option<MediaState>, AdapterError> {
        super::win_system::media_control(op)
    }
    fn brightness(&self) -> Result<u32, AdapterError> {
        super::win_system::brightness()
    }
    fn set_brightness(&self, percent: u32) -> Result<u32, AdapterError> {
        super::win_system::set_brightness(percent)
    }
    fn system_snapshot(&self, sample_ms: u64, cancel: &CancelToken) -> Result<SystemSnapshot, AdapterError> {
        super::win_system::snapshot(sample_ms, cancel)
    }

    fn open_path(&self, path: &Path) -> Result<Option<WinInfo>, AdapterError> {
        use windows::Win32::UI::Shell::ShellExecuteW;
        let explorer = app_by_id("explorer").expect("catalog");
        let before: HashSet<isize> = self.windows_of(&explorer).iter().map(|w| w.identity.top_hwnd).collect();
        let fg_before = uia::foreground();
        let r = unsafe {
            ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from(path.as_os_str()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL)
        };
        if (r.0 as isize) <= 32 {
            return Err(AdapterError::Other(format!("Windows could not open it (code {})", r.0 as isize)));
        }
        // Observe what came forward (the default app's window or a folder window).
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(150));
            if path.is_dir() {
                if let Some(w) = self.windows_of(&explorer).into_iter().find(|w| !before.contains(&w.identity.top_hwnd)) {
                    return Ok(Some(w));
                }
            } else {
                let fg = uia::foreground();
                if fg != fg_before && !fg.0.is_null() && is_app_window(fg) {
                    let app = app_of_window(fg).map(|a| a.id).unwrap_or("unapproved");
                    return Ok(Some(info_of(fg, app)));
                }
            }
        }
        Ok(None)
    }

    fn recycle(&self, paths: &[PathBuf]) -> Result<(), AdapterError> {
        super::win_system::recycle(paths)
    }

    fn clipboard(&self) -> Result<crate::clip::Clip, AdapterError> {
        read_clipboard()
    }

    fn devices(&self) -> Result<DeviceStatus, AdapterError> {
        Ok(super::win_devices::status())
    }
    fn power_plans(&self) -> Result<Vec<PowerPlan>, AdapterError> {
        super::win_devices::power_plans()
    }
    fn set_power_plan(&self, guid: &str) -> Result<Vec<PowerPlan>, AdapterError> {
        super::win_devices::set_power_plan(guid)
    }
    fn session(&self, op: SessionOp) -> Result<String, AdapterError> {
        super::win_devices::session(op)
    }
    fn discover_apps(&self) -> Vec<Discovered> {
        discover_start_apps()
    }
    fn network_test(&self) -> Result<NetTest, AdapterError> {
        Ok(super::win_diag::network_test())
    }
    fn network_activity(&self) -> Result<NetActivity, AdapterError> {
        super::win_diag::network_activity()
    }
    fn disk_activity(&self) -> Result<DiskActivity, AdapterError> {
        super::win_diag::disk_activity()
    }
    fn startup_items(&self) -> Result<Vec<StartupItem>, AdapterError> {
        super::win_diag::startup_items()
    }
    fn temp_files(&self, min_age_days: u64) -> Result<TempFiles, AdapterError> {
        Ok(super::win_diag::temp_files(min_age_days))
    }
    fn windowed_pids(&self) -> Vec<u32> {
        let mut v: Vec<u32> = uia::top_level_windows().into_iter().filter(|h| uia::is_visible(*h)).map(uia::window_pid).collect();
        v.sort();
        v.dedup();
        v
    }
    fn running_apps(&self) -> Vec<(String, String, usize)> {
        let zp = zeno_pids(std::process::id());
        let mut out: Vec<(String, String, usize)> = Vec::new();
        for h in uia::top_level_windows().into_iter().filter(|h| uia::is_visible(*h)) {
            let c = candidate(h, &zp);
            if !(winselect::eligible(&c) || c.minimized) {
                continue;
            }
            if let Some(a) = app_of_window(h) {
                match out.iter_mut().find(|(id, _, _)| id == a.id) {
                    Some(e) => e.2 += 1,
                    None => out.push((a.id.to_string(), a.name.to_string(), 1)),
                }
            }
        }
        out
    }
    fn close_window(&self, id: &Identity, timeout_ms: u64) -> Result<CloseOutcome, AdapterError> {
        if !alive(id) {
            return Err(AdapterError::Stale);
        }
        let h = hwnd(id);
        unsafe {
            PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)).map_err(|e| AdapterError::Other(e.to_string()))?;
        }
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        while Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(120));
            if !alive(id) || !uia::is_visible(h) && !unsafe { IsIconic(h).as_bool() } {
                return Ok(CloseOutcome::Closed);
            }
            // A modal save/discard dialog disables the owner or pops up over it.
            let popup = unsafe { GetWindow(h, GW_ENABLEDPOPUP) }.ok().filter(|p| !p.0.is_null() && *p != h);
            if popup.is_some() || !unsafe { windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(h).as_bool() } {
                return Ok(CloseOutcome::AskingToSave);
            }
        }
        Ok(CloseOutcome::StillOpen)
    }
    fn open_uri(&self, uri: &str) -> Result<(), AdapterError> {
        use windows::Win32::UI::Shell::ShellExecuteW;
        // Only ms-settings: pages from the allow-list reach this point.
        if !uri.starts_with("ms-settings:") || !crate::actions::SETTINGS_PAGES.iter().any(|(_, u, _)| *u == uri) {
            return Err(AdapterError::Other("that address isn't an allowed Settings page".into()));
        }
        let r = unsafe { ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from(uri), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
        if (r.0 as isize) <= 32 {
            return Err(AdapterError::Other(format!("Windows could not open Settings (code {})", r.0 as isize)));
        }
        Ok(())
    }
    fn open_mailto(&self, uri: &str) -> Result<(), AdapterError> {
        use windows::Win32::UI::Shell::ShellExecuteW;
        if !uri.starts_with("mailto:") || uri.len() > 8000 || uri.chars().any(|c| c.is_control()) {
            return Err(AdapterError::Other("not a mail draft address".into()));
        }
        let r = unsafe { ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from(uri), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
        if (r.0 as isize) <= 32 {
            return Err(AdapterError::Other(format!("no mail app accepted the draft (code {})", r.0 as isize)));
        }
        Ok(())
    }
    fn session_locked(&self) -> Option<bool> {
        use windows::Win32::System::RemoteDesktop::{WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfoEx, WTSINFOEXW, WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION};
        unsafe {
            let mut buf = PWSTR::null();
            let mut len = 0u32;
            WTSQuerySessionInformationW(Some(WTS_CURRENT_SERVER_HANDLE), WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut buf, &mut len).ok()?;
            if buf.is_null() || (len as usize) < std::mem::size_of::<WTSINFOEXW>() {
                return None;
            }
            let info = &*(buf.0 as *const WTSINFOEXW);
            // WTS_SESSIONSTATE_LOCK = 0, UNLOCK = 1 (documented inverted on Windows 7 only).
            let flags = info.Data.WTSInfoExLevel1.SessionFlags;
            WTSFreeMemory(buf.0 as *mut _);
            match flags {
                0 => Some(true),
                1 => Some(false),
                _ => None,
            }
        }
    }
    fn unsaved_windows(&self) -> Vec<String> {
        let zp = zeno_pids(std::process::id());
        uia::top_level_windows()
            .into_iter()
            .filter(|h| uia::is_visible(*h))
            .map(|h| candidate(h, &zp))
            .filter(|c| (winselect::eligible(c) || c.minimized) && title_suggests_unsaved(&c.title))
            .map(|c| format!("{}: {}", c.exe.trim_end_matches(".exe"), c.title.chars().take(60).collect::<String>()))
            .collect()
    }
    fn hung_windows(&self) -> Vec<(String, String)> {
        let zp = zeno_pids(std::process::id());
        let mut out: Vec<(String, String)> = Vec::new();
        for h in uia::top_level_windows().into_iter().filter(|h| uia::is_visible(*h)) {
            let c = candidate(h, &zp);
            if !(winselect::eligible(&c) || c.minimized) {
                continue;
            }
            if unsafe { IsHungAppWindow(h).as_bool() } {
                let key = format!("{}:{}", c.pid, c.process_start);
                if !out.iter().any(|(k, _)| *k == key) {
                    let label = app_of_window(h).map(|a| a.name.to_string()).unwrap_or_else(|| c.exe.trim_end_matches(".exe").to_string());
                    // A process we may not look into (another user's, elevated)
                    // has no file name here: its window title says which it is.
                    let label = if label.trim().is_empty() { uia::window_title(h).trim().to_string() } else { label };
                    if label.is_empty() {
                        continue;
                    }
                    out.push((key, label));
                }
            }
        }
        out
    }
}

/// Read CF_UNICODETEXT once. Content the copying app marked private for
/// clipboard monitors/history (password managers) is reported, not read.
fn read_clipboard() -> Result<crate::clip::Clip, AdapterError> {
    use crate::clip::Clip;
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    const MAX_CHARS: usize = 1 << 20;
    struct Closer;
    impl Drop for Closer {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseClipboard();
            }
        }
    }
    unsafe {
        // Another app may hold the clipboard for a moment.
        let mut open = false;
        for _ in 0..10 {
            if OpenClipboard(None).is_ok() {
                open = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        if !open {
            return Err(AdapterError::Other("the clipboard is in use by another app".into()));
        }
        let _close = Closer;
        let fmt = |name: &str| RegisterClipboardFormatW(PCWSTR(HSTRING::from(name).as_ptr()));
        for name in ["ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore"] {
            let f = fmt(name);
            if f != 0 && IsClipboardFormatAvailable(f).is_ok() {
                return Ok(Clip::MarkedPrivate);
            }
        }
        let hist = fmt("CanIncludeInClipboardHistory");
        if hist != 0 && IsClipboardFormatAvailable(hist).is_ok() {
            if let Ok(h) = GetClipboardData(hist) {
                let g = HGLOBAL(h.0);
                let p = GlobalLock(g) as *const u32;
                let allowed = p.is_null() || GlobalSize(g) < 4 || *p != 0;
                let _ = GlobalUnlock(g);
                if !allowed {
                    return Ok(Clip::MarkedPrivate);
                }
            }
        }
        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() {
            return Ok(Clip::NoText);
        }
        let h = GetClipboardData(CF_UNICODETEXT).map_err(|e| AdapterError::Other(format!("clipboard read failed: {e}")))?;
        let g = HGLOBAL(h.0);
        let p = GlobalLock(g) as *const u16;
        if p.is_null() {
            return Ok(Clip::NoText);
        }
        let cap = (GlobalSize(g) / 2).min(MAX_CHARS);
        let units = std::slice::from_raw_parts(p, cap);
        let n = units.iter().position(|c| *c == 0).unwrap_or(cap);
        let text = String::from_utf16_lossy(&units[..n]);
        let _ = GlobalUnlock(g);
        Ok(Clip::Text(text))
    }
}

// Silence an unused-import warning on builds where BOOL isn't otherwise used.
#[allow(dead_code)]
fn _unused(_: BOOL) {}


// ------------------------------------------------------------------ discovery

fn explorer_exe() -> PathBuf {
    std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows")).join("explorer.exe")
}

/// "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\charmap.exe" -> C:\\Windows\\System32\\charmap.exe
pub fn resolve_known_folder_path(app_id: &str) -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KNOWN_FOLDER_FLAG};
    let rest = app_id.strip_prefix('{')?;
    let (guid, tail) = rest.split_once("}\\")?;
    let hex: String = guid.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 32 {
        return None;
    }
    let g = windows::core::GUID::from_u128(u128::from_str_radix(&hex, 16).ok()?);
    unsafe {
        let p = SHGetKnownFolderPath(&g, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let base = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const core::ffi::c_void));
        Some(PathBuf::from(base?).join(tail))
    }
}

/// Every Start-menu app (Get-StartApps): desktop programs with their
/// resolved .exe where Windows gives a path, Store apps by app ID.
pub fn discover_start_apps() -> Vec<Discovered> {
    use std::os::windows::process::CommandExt;
    let ps = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows")).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
    let out = std::process::Command::new(ps)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-StartApps | Select-Object Name,AppID | ConvertTo-Json -Compress",
        ])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output();
    let Ok(out) = out else { return vec![] };
    let text = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value = serde_json::from_str(text.trim().trim_start_matches('\u{feff}')).unwrap_or(serde_json::Value::Null);
    let rows: Vec<serde_json::Value> = match v {
        serde_json::Value::Array(a) => a,
        o @ serde_json::Value::Object(_) => vec![o],
        _ => vec![],
    };
    rows.into_iter()
        .filter_map(|r| {
            let name = r.get("Name")?.as_str()?.trim().to_string();
            let app_id = r.get("AppID")?.as_str()?.trim().to_string();
            let path = if app_id.starts_with('{') {
                resolve_known_folder_path(&app_id)
            } else if app_id.len() > 3 && app_id.as_bytes().get(1) == Some(&b':') && app_id.contains('\\') {
                Some(PathBuf::from(&app_id))
            } else {
                None
            };
            let exe = path.filter(|p| p.extension().map(|e| e.eq_ignore_ascii_case("exe")).unwrap_or(false) && p.is_file()).map(|p| p.to_string_lossy().to_string());
            Some(Discovered { name, app_id, exe })
        })
        .collect()
}

#[cfg(test)]
mod discovery_tests {
    use super::*;

    #[test]
    fn title_must_name_the_app_as_a_word() {
        assert!(title_names("Spotify Premium", "spotify"));
        assert!(title_names("Chat - WhatsApp", "whatsapp"));
        assert!(!title_names("Gmail - Inbox", "mail"));
        assert!(!title_names("spotifyx", "spotify"));
    }

    #[test]
    fn known_folder_app_ids_resolve() {
        let p = resolve_known_folder_path("{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\charmap.exe").unwrap();
        assert!(p.to_string_lossy().to_lowercase().ends_with("system32\\charmap.exe"), "{p:?}");
        assert!(resolve_known_folder_path("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App").is_none());
    }
}
