//! Thin helpers over Win32 + UI Automation (windows crate).

use std::ffi::c_void;
use windows::core::{Interface, BOOL, BSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn hwnd_from(v: isize) -> HWND {
    HWND(v as *mut c_void)
}
pub fn hwnd_val(h: HWND) -> isize {
    h.0 as isize
}

/// Per-call UI Automation client (MTA). Cheap enough to create per action
/// and avoids sharing COM pointers across threads.
pub struct Uia {
    pub a: IUIAutomation,
}

impl Uia {
    pub fn new() -> Result<Self, String> {
        unsafe {
            // S_FALSE / RPC_E_CHANGED_MODE are fine: COM is usable either way.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let a: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(|e| format!("UIA init: {e}"))?;
            Ok(Uia { a })
        }
    }

    pub fn from_hwnd(&self, h: HWND) -> Result<IUIAutomationElement, String> {
        unsafe { self.a.ElementFromHandle(h).map_err(|e| format!("ElementFromHandle: {e}")) }
    }

    pub fn descendants(&self, root: &IUIAutomationElement) -> Result<Vec<IUIAutomationElement>, String> {
        unsafe {
            let cond = self.a.CreateTrueCondition().map_err(|e| e.to_string())?;
            let arr = root.FindAll(TreeScope_Descendants, &cond).map_err(|e| e.to_string())?;
            let n = arr.Length().map_err(|e| e.to_string())?;
            let mut out = Vec::with_capacity(n as usize);
            for i in 0..n {
                if let Ok(e) = arr.GetElement(i) {
                    out.push(e);
                }
            }
            Ok(out)
        }
    }

    pub fn focused(&self) -> Option<IUIAutomationElement> {
        unsafe { self.a.GetFocusedElement().ok() }
    }

    pub fn same(&self, x: &IUIAutomationElement, y: &IUIAutomationElement) -> bool {
        unsafe { self.a.CompareElements(x, y).map(|b| b.as_bool()).unwrap_or(false) }
    }
}

pub struct ElemInfo {
    pub control_type: i32,
    pub name: String,
    pub class: String,
    pub automation_id: String,
    pub hwnd: isize,
    pub offscreen: bool,
    pub focused: bool,
}

pub fn info(e: &IUIAutomationElement) -> ElemInfo {
    unsafe {
        ElemInfo {
            control_type: e.CurrentControlType().map(|c| c.0).unwrap_or(0),
            name: e.CurrentName().map(|b| b.to_string()).unwrap_or_default(),
            class: e.CurrentClassName().map(|b| b.to_string()).unwrap_or_default(),
            automation_id: e.CurrentAutomationId().map(|b| b.to_string()).unwrap_or_default(),
            hwnd: e.CurrentNativeWindowHandle().map(hwnd_val).unwrap_or(0),
            offscreen: e.CurrentIsOffscreen().map(|b| b.as_bool()).unwrap_or(true),
            focused: e.CurrentHasKeyboardFocus().map(|b| b.as_bool()).unwrap_or(false),
        }
    }
}

pub fn control_type_name(id: i32) -> &'static str {
    match UIA_CONTROLTYPE_ID(id) {
        x if x == UIA_DocumentControlTypeId => "Document",
        x if x == UIA_EditControlTypeId => "Edit",
        x if x == UIA_TabControlTypeId => "Tab",
        x if x == UIA_TabItemControlTypeId => "TabItem",
        x if x == UIA_ButtonControlTypeId => "Button",
        x if x == UIA_WindowControlTypeId => "Window",
        x if x == UIA_PaneControlTypeId => "Pane",
        x if x == UIA_TextControlTypeId => "Text",
        x if x == UIA_MenuBarControlTypeId => "MenuBar",
        x if x == UIA_MenuItemControlTypeId => "MenuItem",
        x if x == UIA_TitleBarControlTypeId => "TitleBar",
        x if x == UIA_GroupControlTypeId => "Group",
        x if x == UIA_ListControlTypeId => "List",
        x if x == UIA_ListItemControlTypeId => "ListItem",
        x if x == UIA_CustomControlTypeId => "Custom",
        _ => "Other",
    }
}

pub fn is_editor_type(id: i32) -> bool {
    let c = UIA_CONTROLTYPE_ID(id);
    c == UIA_DocumentControlTypeId || c == UIA_EditControlTypeId
}

pub fn is_tab_item(id: i32) -> bool {
    UIA_CONTROLTYPE_ID(id) == UIA_TabItemControlTypeId
}

pub fn is_button(id: i32) -> bool {
    UIA_CONTROLTYPE_ID(id) == UIA_ButtonControlTypeId
}

/// Read an element's full text: TextPattern, then ValuePattern.
pub fn element_text(e: &IUIAutomationElement) -> Result<String, String> {
    unsafe {
        if let Ok(tp) = e.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) {
            if let Ok(r) = tp.DocumentRange() {
                if let Ok(b) = r.GetText(-1) {
                    return Ok(b.to_string());
                }
            }
        }
        if let Ok(vp) = e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
            if let Ok(b) = vp.CurrentValue() {
                return Ok(b.to_string());
            }
        }
    }
    Err("element exposes neither TextPattern nor ValuePattern".into())
}

/// What a single input field holds. Its value first: in a browser the text
/// pattern of a field covers the whole page.
pub fn field_text(e: &IUIAutomationElement) -> Result<String, String> {
    if let Ok(vp) = unsafe { e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) } {
        if let Ok(b) = unsafe { vp.CurrentValue() } {
            return Ok(b.to_string());
        }
    }
    element_text(e)
}

pub fn set_value(e: &IUIAutomationElement, text: &str) -> Result<(), String> {
    unsafe {
        let vp = e
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .map_err(|_| "no ValuePattern".to_string())?;
        if vp.CurrentIsReadOnly().map(|b| b.as_bool()).unwrap_or(true) {
            return Err("ValuePattern is read-only".into());
        }
        vp.SetValue(&BSTR::from(text)).map_err(|e| format!("SetValue: {e}"))
    }
}

pub fn is_selected(e: &IUIAutomationElement) -> bool {
    unsafe {
        e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
            .and_then(|p| p.CurrentIsSelected())
            .map(|b| b.as_bool())
            .unwrap_or(false)
    }
}

pub fn invoke(e: &IUIAutomationElement) -> Result<(), String> {
    unsafe {
        let p = e
            .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            .map_err(|_| "no InvokePattern".to_string())?;
        p.Invoke().map_err(|e| e.to_string())
    }
}

/// Stable UIA runtime id ("42.123.4") for the lifetime of the element.
pub fn runtime_id(e: &IUIAutomationElement) -> Option<String> {
    use windows::Win32::System::Ole::{SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound};
    unsafe {
        let psa = e.GetRuntimeId().ok()?;
        if psa.is_null() {
            return None;
        }
        let lb = SafeArrayGetLBound(psa, 1).ok();
        let ub = SafeArrayGetUBound(psa, 1).ok();
        let mut parts = Vec::new();
        if let (Some(lb), Some(ub)) = (lb, ub) {
            for i in lb..=ub {
                let mut v: i32 = 0;
                if SafeArrayGetElement(psa, &i, &mut v as *mut i32 as *mut c_void).is_ok() {
                    parts.push(v.to_string());
                }
            }
        }
        let _ = SafeArrayDestroy(psa);
        if parts.is_empty() {
            None
        } else {
            Some(parts.join("."))
        }
    }
}

pub fn set_focus(e: &IUIAutomationElement) -> Result<(), String> {
    unsafe { e.SetFocus().map_err(|e| e.to_string()) }
}

// ---------------- Win32 windows / processes ----------------

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let v = &mut *(lparam.0 as *mut Vec<HWND>);
    v.push(hwnd);
    BOOL(1)
}

pub fn top_level_windows() -> Vec<HWND> {
    let mut v: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut v as *mut Vec<HWND> as isize));
    }
    v
}

pub fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn window_title(h: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn is_visible(h: HWND) -> bool {
    unsafe { IsWindowVisible(h).as_bool() }
}

pub fn is_window(h: HWND) -> bool {
    unsafe { IsWindow(Some(h)).as_bool() }
}

pub fn window_pid(h: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    pid
}

pub fn process_start(pid: u32) -> Option<u64> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        let r = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64)
    }
}

pub fn session_of(pid: u32) -> Option<u32> {
    let mut sid = 0u32;
    unsafe { ProcessIdToSessionId(pid, &mut sid).ok().map(|_| sid) }
}

pub fn foreground() -> HWND {
    unsafe { GetForegroundWindow() }
}

pub fn bring_to_front(h: HWND) -> bool {
    unsafe { SetForegroundWindow(h).as_bool() }
}

/// WM_GETTEXT fallback for classic Edit controls.
pub fn wm_gettext(h: HWND) -> Option<String> {
    unsafe {
        let mut len_out: usize = 0;
        let r = SendMessageTimeoutW(h, WM_GETTEXTLENGTH, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, Some(&mut len_out));
        if r.0 == 0 {
            return None;
        }
        let mut buf = vec![0u16; len_out + 1];
        let mut copied: usize = 0;
        let r = SendMessageTimeoutW(
            h,
            WM_GETTEXT,
            WPARAM(buf.len()),
            LPARAM(buf.as_mut_ptr() as isize),
            SMTO_ABORTIFHUNG,
            1000,
            Some(&mut copied),
        );
        if r.0 == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..copied]))
    }
}

#[allow(dead_code)]
pub fn as_unknown<T: Interface>(x: &T) -> windows::core::IUnknown {
    x.cast().expect("IUnknown")
}
