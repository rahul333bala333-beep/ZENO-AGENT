//! Compact floating assistant overlay (SOP p. 13, compact view): a small,
//! always-on-top panel with the current step, mic, Pause and Stop, shown
//! while ZENO works in another app. It is created non-activating
//! (WS_EX_NOACTIVATE) and shown with SW_SHOWNOACTIVATE, so it never takes
//! keyboard focus from the target app and never intercepts dictated text.
//!
//! It can be dragged anywhere (a native move loop, so it works although the
//! window never activates). Where it was left is remembered per display,
//! relative to that display's work area, and restored inside the work area
//! (a display that was removed or resized never strands it off-screen).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "overlay";
const W: f64 = 400.0;
const H: f64 = 118.0;
const MARGIN: i32 = 16;

/// "mini" (emblem, mic, Stop), "normal" (with the current step) or
/// "expanded" (with the plan and the last reply).
pub fn size_of(mode: &str) -> (f64, f64) {
    match mode {
        "mini" => (196.0, 60.0),
        "expanded" => (W, 330.0),
        _ => (W, H),
    }
}

/// Resize in place; the panel stays inside its display and never activates.
pub fn set_size(app: &AppHandle, mode: &str) {
    let Some(w) = app.get_webview_window(LABEL) else { return };
    let (width, height) = size_of(mode);
    let _ = w.set_size(tauri::LogicalSize::new(width, height));
    if w.is_visible().unwrap_or(false) {
        set_visible(app, true);
    }
}

/// Saved overlay positions: per display device name, the offset of the
/// overlay's top-left corner from the work area's top-left (physical px).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub last: Option<String>,
    #[serde(default)]
    pub displays: BTreeMap<String, (i32, i32)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct R {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Where to put a `w`×`h` overlay on a display with work area `work`:
/// the saved offset if there is one (clamped inside), else bottom-right.
pub fn position(work: R, w: i32, h: i32, offset: Option<(i32, i32)>) -> (i32, i32) {
    let (min_x, min_y) = (work.left, work.top);
    let max_x = (work.right - w).max(min_x);
    let max_y = (work.bottom - h).max(min_y);
    match offset {
        Some((dx, dy)) => ((work.left + dx).clamp(min_x, max_x), (work.top + dy).clamp(min_y, max_y)),
        None => ((work.right - w - MARGIN).clamp(min_x, max_x), (work.bottom - h - MARGIN).clamp(min_y, max_y)),
    }
}

pub fn parse_saved(s: Option<&str>) -> Saved {
    s.and_then(|v| serde_json::from_str(v).ok()).unwrap_or_default()
}

fn saved_of(app: &AppHandle) -> Saved {
    let Some(st) = app.try_state::<crate::AppState>() else { return Saved::default() };
    let v = st.broker.preferences().into_iter().find(|(k, _)| k == "overlay_position").map(|(_, v)| v);
    parse_saved(v.as_deref())
}

fn store_saved(app: &AppHandle, s: &Saved) {
    if let Some(st) = app.try_state::<crate::AppState>() {
        // Bounded: at most 8 displays are remembered.
        let mut s = s.clone();
        while s.displays.len() > 8 {
            let k = s.displays.keys().next().cloned().unwrap();
            s.displays.remove(&k);
        }
        let _ = st.broker.set_preference("overlay_position", &serde_json::to_string(&s).unwrap_or_default());
    }
}

pub fn create(app: &AppHandle) {
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html?view=overlay".into()))
        .title("ZENO")
        .inner_size(W, H)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .shadow(true)
        .build();
    if let Ok(w) = built {
        #[cfg(windows)]
        if let Ok(h) = w.hwnd() {
            win::no_activate(h.0 as isize);
        }
        let _ = w;
    }
}

pub fn set_visible(app: &AppHandle, show: bool) {
    let Some(w) = app.get_webview_window(LABEL) else { return };
    if !show {
        let _ = w.hide();
        return;
    }
    #[cfg(windows)]
    if let Ok(h) = w.hwnd() {
        win::place_and_show(h.0 as isize, &saved_of(app));
        return;
    }
    let _ = w.show();
}

/// Move the overlay with the mouse (called on mouse-down over its body).
/// Returns when the user lets go; the new place is saved for that display.
pub fn drag(app: &AppHandle) -> Option<(String, i32, i32)> {
    let w = app.get_webview_window(LABEL)?;
    #[cfg(windows)]
    {
        let h = w.hwnd().ok()?.0 as isize;
        win::move_loop(h);
        let (display, dx, dy) = win::offset_on_display(h)?;
        let mut s = saved_of(app);
        s.displays.insert(display.clone(), (dx, dy));
        s.last = Some(display.clone());
        store_saved(app, &s);
        Some((display, dx, dy))
    }
    #[cfg(not(windows))]
    {
        let _ = w;
        None
    }
}

/// Forget saved places: back to bottom-right.
pub fn reset_position(app: &AppHandle) {
    store_saved(app, &Saved::default());
    if let Some(w) = app.get_webview_window(LABEL) {
        if w.is_visible().unwrap_or(false) {
            set_visible(app, true);
        }
    }
}

#[cfg(windows)]
mod win {
    use super::{position, Saved, R};
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTOPRIMARY};
    use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, GetWindowRect, SendMessageW, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_TOPMOST, SC_MOVE, SWP_NOACTIVATE, SWP_NOSIZE, SW_SHOWNOACTIVATE,
        WM_SYSCOMMAND, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };

    fn h(v: isize) -> HWND {
        HWND(v as *mut core::ffi::c_void)
    }

    pub fn no_activate(hwnd: isize) {
        unsafe {
            let ex = GetWindowLongPtrW(h(hwnd), GWL_EXSTYLE);
            SetWindowLongPtrW(h(hwnd), GWL_EXSTYLE, ex | WS_EX_NOACTIVATE.0 as isize | WS_EX_TOOLWINDOW.0 as isize);
        }
    }

    struct Mon {
        name: String,
        work: R,
        primary: bool,
    }

    fn info(m: HMONITOR) -> Option<Mon> {
        unsafe {
            let mut mi = MONITORINFOEXW::default();
            mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if !GetMonitorInfoW(m, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool() {
                return None;
            }
            let n = mi.szDevice.iter().position(|c| *c == 0).unwrap_or(mi.szDevice.len());
            let w = mi.monitorInfo.rcWork;
            Some(Mon { name: String::from_utf16_lossy(&mi.szDevice[..n]), work: R { left: w.left, top: w.top, right: w.right, bottom: w.bottom }, primary: mi.monitorInfo.dwFlags & 1 == 1 })
        }
    }

    fn monitors() -> Vec<Mon> {
        unsafe extern "system" fn cb(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
            let v = &mut *(data.0 as *mut Vec<HMONITOR>);
            v.push(m);
            BOOL(1)
        }
        let mut v: Vec<HMONITOR> = Vec::new();
        unsafe {
            let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize));
        }
        v.into_iter().filter_map(info).collect()
    }

    pub fn place_and_show(hwnd: isize, saved: &Saved) {
        unsafe {
            let mut r = RECT::default();
            let mons = monitors();
            if GetWindowRect(h(hwnd), &mut r).is_ok() && !mons.is_empty() {
                let (w, ht) = (r.right - r.left, r.bottom - r.top);
                // The display it was last left on, if still attached; else
                // the display it is on now (primary by default).
                let current = info(MonitorFromWindow(h(hwnd), MONITOR_DEFAULTTOPRIMARY));
                let mon = saved
                    .last
                    .as_ref()
                    .and_then(|n| mons.iter().find(|m| &m.name == n))
                    .or_else(|| current.as_ref().and_then(|c| mons.iter().find(|m| m.name == c.name)))
                    .or_else(|| mons.iter().find(|m| m.primary))
                    .unwrap_or(&mons[0]);
                let (x, y) = position(mon.work, w, ht, saved.displays.get(&mon.name).copied());
                let _ = SetWindowPos(h(hwnd), Some(HWND_TOPMOST), x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
            }
            let _ = ShowWindow(h(hwnd), SW_SHOWNOACTIVATE);
        }
    }

    /// The system move loop (as if the caption were dragged). Returns when
    /// the mouse button is released.
    pub fn move_loop(hwnd: isize) {
        unsafe {
            let _ = ReleaseCapture();
            // SC_MOVE | HTCAPTION (2): move with the mouse, no keyboard mode.
            SendMessageW(h(hwnd), WM_SYSCOMMAND, Some(WPARAM((SC_MOVE | 2) as usize)), Some(LPARAM(0)));
        }
    }

    pub fn offset_on_display(hwnd: isize) -> Option<(String, i32, i32)> {
        unsafe {
            let mut r = RECT::default();
            GetWindowRect(h(hwnd), &mut r).ok()?;
            let m = info(MonitorFromWindow(h(hwnd), MONITOR_DEFAULTTOPRIMARY))?;
            Some((m.name, r.left - m.work.left, r.top - m.work.top))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: R = R { left: 0, top: 0, right: 1920, bottom: 1032 };

    #[test]
    fn every_size_fits_the_smallest_supported_display() {
        for m in ["mini", "normal", "expanded", "nonsense"] {
            let (w, h) = size_of(m);
            assert!(w <= 400.0 && h <= 330.0, "{m}");
        }
        assert_eq!(size_of("nonsense"), size_of("normal"));
    }

    #[test]
    fn default_is_bottom_right_inside_the_work_area() {
        assert_eq!(position(WORK, 400, 118, None), (1920 - 400 - 16, 1032 - 118 - 16));
    }

    #[test]
    fn saved_offset_is_restored_and_clamped() {
        assert_eq!(position(WORK, 400, 118, Some((100, 50))), (100, 50));
        // A display that got smaller (or a resolution change): stays visible.
        assert_eq!(position(WORK, 400, 118, Some((5000, 5000))), (1520, 914));
        assert_eq!(position(WORK, 400, 118, Some((-300, -10))), (0, 0));
        // Second display to the right of the first.
        let right = R { left: 1920, top: 0, right: 3840, bottom: 1040 };
        assert_eq!(position(right, 400, 118, Some((10, 10))), (1930, 10));
    }

    #[test]
    fn saved_positions_round_trip_and_bad_values_fall_back() {
        let mut s = Saved::default();
        s.displays.insert("\\\\.\\DISPLAY1".into(), (12, 34));
        s.last = Some("\\\\.\\DISPLAY1".into());
        let j = serde_json::to_string(&s).unwrap();
        assert_eq!(parse_saved(Some(&j)), s);
        assert_eq!(parse_saved(Some("not json")), Saved::default());
        assert_eq!(parse_saved(None), Saved::default());
    }
}
