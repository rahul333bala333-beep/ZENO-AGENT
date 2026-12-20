//! Real window arrangement adapter (Win32 + DWM). Verifies the visible frame
//! (DWM extended frame bounds), which accounts for invisible resize borders.
//! Coordinates are physical pixels; the process must be per-monitor DPI aware.

use super::uia;
use super::{AdapterError, Identity, Rect, WindowAdapter};
use crate::cancel::CancelToken;
use std::ffi::c_void;
use std::time::Duration;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, IsZoomed, SetWindowPos, ShowWindow, SWP_NOACTIVATE, SWP_NOZORDER, SW_RESTORE,
};

pub struct WinWindow;

pub const TOLERANCE_PX: i32 = 8;

fn to_rect(r: RECT) -> Rect {
    Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

fn frame(h: windows::Win32::Foundation::HWND) -> Result<Rect, AdapterError> {
    unsafe {
        let mut r = RECT::default();
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut c_void, std::mem::size_of::<RECT>() as u32)
            .is_ok()
        {
            return Ok(to_rect(r));
        }
        GetWindowRect(h, &mut r).map_err(|e| AdapterError::Other(e.to_string()))?;
        Ok(to_rect(r))
    }
}

fn close(a: &Rect, b: &Rect) -> bool {
    (a.left - b.left).abs() <= TOLERANCE_PX
        && (a.top - b.top).abs() <= TOLERANCE_PX
        && (a.right - b.right).abs() <= TOLERANCE_PX
        && (a.bottom - b.bottom).abs() <= TOLERANCE_PX
}

fn place(h: windows::Win32::Foundation::HWND, target: &Rect) -> Result<Rect, AdapterError> {
    unsafe {
        if IsZoomed(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
            std::thread::sleep(Duration::from_millis(120));
        }
        let mut wr = RECT::default();
        GetWindowRect(h, &mut wr).map_err(|e| AdapterError::Other(e.to_string()))?;
        let fr = frame(h)?;
        // Invisible border sizes.
        let dl = fr.left - wr.left;
        let dt = fr.top - wr.top;
        let dr = wr.right - fr.right;
        let db = wr.bottom - fr.bottom;
        SetWindowPos(
            h,
            None,
            target.left - dl,
            target.top - dt,
            (target.right - target.left) + dl + dr,
            (target.bottom - target.top) + dt + db,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
        .map_err(|e| AdapterError::Other(e.to_string()))?;
    }
    std::thread::sleep(Duration::from_millis(150));
    let after = frame(h)?;
    if close(&after, target) {
        Ok(after)
    } else {
        Err(AdapterError::Other(format!(
            "window bounds after move {:?} do not match target {:?}",
            after, target
        )))
    }
}

impl WindowAdapter for WinWindow {
    fn is_alive(&self, id: &Identity) -> bool {
        let top = uia::hwnd_from(id.top_hwnd);
        uia::is_window(top)
            && uia::window_pid(top) == id.pid
            && uia::process_start(id.pid).unwrap_or(0) == id.process_start
            && uia::session_of(id.pid) == Some(id.session_id)
    }

    fn bounds(&self, id: &Identity) -> Result<Rect, AdapterError> {
        if !self.is_alive(id) {
            return Err(AdapterError::Stale);
        }
        frame(uia::hwnd_from(id.top_hwnd))
    }

    fn snap(&self, id: &Identity, left: bool, cancel: &CancelToken) -> Result<(Rect, Rect), AdapterError> {
        if !self.is_alive(id) {
            return Err(AdapterError::Stale);
        }
        let h = uia::hwnd_from(id.top_hwnd);
        let before = frame(h)?;
        let work = unsafe {
            let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(mon, &mut mi).as_bool() {
                return Err(AdapterError::Other("monitor info unavailable".into()));
            }
            mi.rcWork
        };
        let mid = work.left + (work.right - work.left) / 2;
        let target = if left {
            Rect { left: work.left, top: work.top, right: mid, bottom: work.bottom }
        } else {
            Rect { left: mid, top: work.top, right: work.right, bottom: work.bottom }
        };
        if cancel.is_cancelled() {
            return Err(AdapterError::Cancelled);
        }
        let after = place(h, &target)?;
        Ok((before, after))
    }

    fn set_bounds(&self, id: &Identity, r: &Rect) -> Result<Rect, AdapterError> {
        if !self.is_alive(id) {
            return Err(AdapterError::Stale);
        }
        place(uia::hwnd_from(id.top_hwnd), r)
    }
}
