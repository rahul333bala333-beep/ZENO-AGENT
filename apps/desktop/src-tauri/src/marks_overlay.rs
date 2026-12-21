//! Numbers / grid layer (SOP p. 6, on-screen targets). A transparent
//! window placed exactly over the target window and directly above it in Z
//! order (not topmost: ZENO or any window in front of the target covers it). It is created
//! click-through (WS_EX_TRANSPARENT | WS_EX_LAYERED), non-activating and
//! without a taskbar entry, so input still reaches the app underneath and
//! the layer never takes focus. It only draws what the broker bound.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use zeno_broker::adapters::Rect;

pub const LABEL: &str = "marks";

pub fn create(app: &AppHandle) {
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html?view=marks".into()))
        .title("ZENO numbers")
        .inner_size(400.0, 300.0)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .shadow(false)
        .build();
    if let Ok(w) = built {
        let _ = w.set_ignore_cursor_events(true);
        #[cfg(windows)]
        if let Ok(h) = w.hwnd() {
            click_through(h.0 as isize);
        }
    }
}

#[cfg(windows)]
fn click_through(hwnd: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };
    unsafe {
        let h = HWND(hwnd as *mut core::ffi::c_void);
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let add = WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0;
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex | add as isize);
    }
}

/// (layer, target) while numbers or a grid are shown.
static ACTIVE: std::sync::Mutex<Option<(isize, isize)>> = std::sync::Mutex::new(None);

/// Keep the layer directly above the target when the foreground window
/// changes (the target comes forward when one of its controls is pressed;
/// the user may switch windows). Installed once on the UI thread.
#[cfg(windows)]
pub fn watch_foreground(app: &AppHandle) {
    use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
    use windows::Win32::UI::WindowsAndMessaging::{EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT};
    unsafe extern "system" fn on_fg(_: HWINEVENTHOOK, _: u32, _: windows::Win32::Foundation::HWND, _: i32, _: i32, _: u32, _: u32) {
        if ACTIVE.lock().map(|a| a.is_none()).unwrap_or(true) {
            return;
        }
        // Some apps (UWP frames such as Calculator) finish raising their
        // window after the foreground event: restack now and twice more.
        std::thread::spawn(|| {
            for ms in [0u64, 150, 500] {
                std::thread::sleep(std::time::Duration::from_millis(ms));
                let cur = *ACTIVE.lock().unwrap();
                if let Some((layer, target)) = cur {
                    restack(layer, target);
                }
            }
        });
    }
    let _ = app.run_on_main_thread(|| unsafe {
        let _ = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_fg), 0, 0, WINEVENT_OUTOFCONTEXT);
    });
}
#[cfg(not(windows))]
pub fn watch_foreground(_: &AppHandle) {}

/// Where to insert the layer so it sits directly above `target`: under the
/// first window above the target, or at the top of the normal (non-topmost)
/// band when the target is the top normal window. None = already there.
#[cfg(windows)]
fn insert_after(layer: isize, target: isize) -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetWindow, GetWindowLongPtrW, GWL_EXSTYLE, GW_HWNDPREV, HWND_TOP, WS_EX_TOPMOST};
    unsafe {
        let t = HWND(target as *mut core::ffi::c_void);
        match GetWindow(t, GW_HWNDPREV).ok().filter(|p| !p.0.is_null()) {
            Some(p) if p.0 as isize == layer => None,
            Some(p) if GetWindowLongPtrW(p, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as isize == 0 => Some(p),
            _ => Some(HWND_TOP),
        }
    }
}

/// Z order only: put `layer` directly above `target`.
#[cfg(windows)]
fn restack(layer: isize, target: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE};
    if let Some(after) = insert_after(layer, target) {
        unsafe {
            let _ = SetWindowPos(HWND(layer as *mut core::ffi::c_void), Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

/// Cover `r` (physical pixels) just above `target` and show without
/// activation; None = hide.
pub fn place(app: &AppHandle, r: Option<&Rect>, target: Option<isize>) {
    let Some(w) = app.get_webview_window(LABEL) else { return };
    let Some(r) = r else {
        *ACTIVE.lock().unwrap() = None;
        let _ = w.hide();
        return;
    };
    #[cfg(windows)]
    if let (Ok(h), Some(t)) = (w.hwnd(), target) {
        *ACTIVE.lock().unwrap() = Some((h.0 as isize, t));
    }
    #[cfg(windows)]
    if let Ok(h) = w.hwnd() {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, ShowWindow, HWND_TOP, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOWNOACTIVATE};
        unsafe {
            let h = HWND(h.0);
            let (after, flags) = match target {
                Some(t) => match insert_after(h.0 as isize, t) {
                    Some(a) => (Some(a), SWP_NOACTIVATE),
                    None => (None, SWP_NOACTIVATE | SWP_NOZORDER),
                },
                None => (Some(HWND_TOP), SWP_NOACTIVATE),
            };
            let _ = SetWindowPos(h, after, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        }
        return;
    }
    let _ = w.show();
}
