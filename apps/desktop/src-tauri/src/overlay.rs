//! Compact floating assistant overlay (SOP p. 13, compact view): a small,
//! always-on-top panel with the current step, Pause and Stop, shown while
//! ZENO works in another app. It is created non-activating
//! (WS_EX_NOACTIVATE) and shown with SW_SHOWNOACTIVATE, so it never takes
//! keyboard focus from the target app and never intercepts dictated text.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "overlay";
const W: f64 = 400.0;
const H: f64 = 118.0;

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
            no_activate(h.0 as isize);
        }
        let _ = w;
    }
}

#[cfg(windows)]
fn no_activate(hwnd: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW};
    unsafe {
        let h = HWND(hwnd as *mut core::ffi::c_void);
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex | WS_EX_NOACTIVATE.0 as isize | WS_EX_TOOLWINDOW.0 as isize);
    }
}

/// Bottom-right of the work area of the monitor the overlay is on.
#[cfg(windows)]
fn place_and_show(hwnd: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOSIZE, SW_SHOWNOACTIVATE};
    unsafe {
        let h = HWND(hwnd as *mut core::ffi::c_void);
        let mon = MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mut r = Default::default();
        if GetMonitorInfoW(mon, &mut mi).as_bool() && GetWindowRect(h, &mut r).is_ok() {
            let (w, ht) = (r.right - r.left, r.bottom - r.top);
            let x = mi.rcWork.right - w - 16;
            let y = mi.rcWork.bottom - ht - 16;
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
        }
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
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
        place_and_show(h.0 as isize);
        return;
    }
    let _ = w.show();
}
