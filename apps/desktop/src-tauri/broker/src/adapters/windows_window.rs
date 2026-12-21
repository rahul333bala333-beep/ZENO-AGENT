//! Real window arrangement adapter (Win32 + DWM). Verifies the visible frame
//! (DWM extended frame bounds), which accounts for invisible resize borders.
//! Coordinates are physical pixels; the process must be per-monitor DPI aware.

use super::uia;
use super::{AdapterError, DisplayInfo, Identity, Rect, WindowAdapter};
use crate::cancel::CancelToken;
use std::ffi::c_void;
use std::time::Duration;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Foundation::LPARAM;
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, IsZoomed, SetWindowPos, ShowWindow, SWP_NOACTIVATE, SWP_NOZORDER, SW_RESTORE,
};

pub struct WinWindow;

/// Monitor flag in MONITORINFO.dwFlags.
const MONITORINFOF_PRIMARY: u32 = 1;

unsafe extern "system" fn collect_monitor(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> windows::core::BOOL {
    let v = &mut *(data.0 as *mut Vec<HMONITOR>);
    v.push(m);
    windows::core::BOOL(1)
}

/// Attached monitors with ZENO's numbering (1 = primary, then left to right,
/// then top to bottom), paired with their handles.
fn monitors() -> Vec<(HMONITOR, DisplayInfo)> {
    let mut hs: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect_monitor), LPARAM(&mut hs as *mut Vec<HMONITOR> as isize));
    }
    let mut out: Vec<(HMONITOR, DisplayInfo)> = hs
        .into_iter()
        .filter_map(|m| unsafe {
            let mut mi = MONITORINFOEXW::default();
            mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if !GetMonitorInfoW(m, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool() {
                return None;
            }
            let (mut dx, mut dy) = (96u32, 96u32);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let n = mi.szDevice.iter().position(|c| *c == 0).unwrap_or(mi.szDevice.len());
            Some((
                m,
                DisplayInfo {
                    index: 0,
                    name: String::from_utf16_lossy(&mi.szDevice[..n]).trim_start_matches("\\\\.\\").to_string(),
                    primary: mi.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                    bounds: to_rect(mi.monitorInfo.rcMonitor),
                    work: to_rect(mi.monitorInfo.rcWork),
                    scale_percent: (dx * 100 + 48) / 96,
                },
            ))
        })
        .collect();
    out.sort_by_key(|(_, d)| (!d.primary, d.bounds.left, d.bounds.top));
    for (i, (_, d)) in out.iter_mut().enumerate() {
        d.index = i + 1;
    }
    out
}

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

    fn displays(&self) -> Vec<DisplayInfo> {
        monitors().into_iter().map(|(_, d)| d).collect()
    }

    fn display_of(&self, id: &Identity) -> Option<usize> {
        if !self.is_alive(id) {
            return None;
        }
        let m = unsafe { MonitorFromWindow(uia::hwnd_from(id.top_hwnd), MONITOR_DEFAULTTONEAREST) };
        monitors().into_iter().find(|(h, _)| h.0 == m.0).map(|(_, d)| d.index)
    }

    fn move_to_display(&self, id: &Identity, display: &DisplayInfo, cancel: &CancelToken) -> Result<(Rect, Rect), AdapterError> {
        if !self.is_alive(id) {
            return Err(AdapterError::Stale);
        }
        let h = uia::hwnd_from(id.top_hwnd);
        let before = frame(h)?;
        let src = unsafe {
            let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(mon, &mut mi).as_bool() {
                return Err(AdapterError::Other("monitor info unavailable".into()));
            }
            to_rect(mi.rcWork)
        };
        let dw = &display.work;
        // Keep the size (clamped to the destination work area) and the
        // window's relative position.
        let w = (before.right - before.left).min(dw.right - dw.left);
        let ht = (before.bottom - before.top).min(dw.bottom - dw.top);
        let rel = |pos: i32, start: i32, span: i32, size: i32| -> f64 {
            let room = span - size;
            if room <= 0 { 0.5 } else { ((pos - start) as f64 / room as f64).clamp(0.0, 1.0) }
        };
        let fx = rel(before.left, src.left, src.right - src.left, before.right - before.left);
        let fy = rel(before.top, src.top, src.bottom - src.top, before.bottom - before.top);
        let left = dw.left + ((dw.right - dw.left - w) as f64 * fx).round() as i32;
        let top = dw.top + ((dw.bottom - dw.top - ht) as f64 * fy).round() as i32;
        let target = Rect { left, top, right: left + w, bottom: top + ht };
        if cancel.is_cancelled() {
            return Err(AdapterError::Cancelled);
        }
        // Phase 1: land on the display so Windows applies its DPI scale;
        // phase 2: place the exact rectangle (verified by `place`).
        unsafe {
            if IsZoomed(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
                std::thread::sleep(Duration::from_millis(120));
            }
            let _ = SetWindowPos(h, None, target.left, target.top, w, ht, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        std::thread::sleep(Duration::from_millis(200));
        let after = place(h, &target)?;
        Ok((before, after))
    }
}
