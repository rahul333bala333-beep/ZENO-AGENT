//! Real Notepad adapter (Windows 11 Notepad and classic Notepad) using UI
//! Automation control patterns, with SendInput only as a verified-focus
//! fallback.
//!
//! Safety properties:
//! * A *new* top-level Notepad window must appear after launch. Existing
//!   windows (and their restored tabs) are never written to.
//! * If the new window shows a restored, non-empty tab, a fresh tab is
//!   requested through the app's own "new tab" button and re-verified empty.
//! * Immediately before the write the broker re-checks identity, foreground,
//!   keyboard focus, emptiness and cancellation. Text is written once.

use super::uia::{self, Uia};
use super::{AdapterError, DocumentState, Identity, InsertMethod, NotepadAdapter};
use crate::cancel::CancelToken;
use crate::text::is_empty_document;
use std::collections::HashSet;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::IUIAutomationElement;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_RETURN,
};

pub const NOTEPAD_CLASS: &str = "Notepad";

pub fn current_session_id() -> u32 {
    uia::session_of(std::process::id()).unwrap_or(0)
}

#[derive(Default)]
pub struct WinNotepad;

pub fn notepad_windows() -> Vec<HWND> {
    uia::top_level_windows()
        .into_iter()
        .filter(|h| uia::class_name(*h) == NOTEPAD_CLASS && uia::is_visible(*h))
        .collect()
}

struct Located {
    editor: IUIAutomationElement,
    editor_hwnd: isize,
    doc_name: String,
    doc_id: String,
}

/// Strip app-added "modified" decorations so a document keeps its identity
/// after its first edit (e.g. "*Untitled", "Untitled. Unmodified.").
pub fn doc_key(name: &str) -> String {
    let mut s = name.trim().trim_start_matches('*').trim().to_string();
    for suffix in [". Unmodified.", ". Modified.", "\u{2022}", "\u{25CF}", "*", " - Modified", "(modified)", ". Unsaved."] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.trim().to_string();
        }
    }
    s
}

fn locate_editor(u: &Uia, top: HWND) -> Result<Located, String> {
    let root = u.from_hwnd(top)?;
    let all = u.descendants(&root)?;
    let mut editors: Vec<(IUIAutomationElement, uia::ElemInfo)> = Vec::new();
    let mut selected_tab: Option<(String, String)> = None;
    for e in all {
        let i = uia::info(&e);
        if uia::is_editor_type(i.control_type) && !i.offscreen {
            editors.push((e, i));
        } else if uia::is_tab_item(i.control_type) && selected_tab.is_none() && uia::is_selected(&e) {
            let rid = uia::runtime_id(&e).unwrap_or_default();
            selected_tab = Some((i.name.clone(), rid));
        }
    }
    // Prefer the known editor classes, then the focused one.
    editors.sort_by_key(|(_, i)| {
        let class_rank = match i.class.as_str() {
            "RichEditD2DPT" => 0,
            "Edit" => 1,
            _ => 2,
        };
        (class_rank, if i.focused { 0 } else { 1 })
    });
    let known: Vec<_> = editors.iter().filter(|(_, i)| i.class == "RichEditD2DPT" || i.class == "Edit").collect();
    let chosen = match known.len() {
        0 => editors.first(),
        1 => known.first().copied(),
        _ => known.iter().find(|(_, i)| i.focused).copied().or_else(|| {
            // Several visible editors and none focused: ambiguous.
            None
        }),
    };
    let (editor, info) = chosen.ok_or_else(|| {
        if known.len() > 1 {
            "several editors are visible and none has focus".to_string()
        } else {
            "no editable document control found".to_string()
        }
    })?;
    let (doc_name, doc_id) = match selected_tab {
        Some((name, rid)) if !rid.is_empty() => (name, format!("tab:{rid}")),
        _ => {
            // Single-document Notepad: the editor control is the document.
            let t = uia::window_title(top);
            let name = t.rsplit_once(" - ").map(|(a, _)| a.trim_start_matches('*').to_string()).unwrap_or(t);
            let rid = uia::runtime_id(editor).unwrap_or_else(|| format!("hwnd:{}", info.hwnd));
            (name, format!("editor:{rid}"))
        }
    };
    if doc_id.is_empty() {
        return Err("document identity unavailable".into());
    }
    Ok(Located { editor: editor.clone(), editor_hwnd: info.hwnd, doc_name, doc_id })
}

fn read_located(l: &Located) -> Result<String, AdapterError> {
    match uia::element_text(&l.editor) {
        Ok(t) => Ok(t),
        Err(e) => {
            if l.editor_hwnd != 0 {
                if let Some(t) = uia::wm_gettext(uia::hwnd_from(l.editor_hwnd)) {
                    return Ok(t);
                }
            }
            Err(AdapterError::Inaccessible(e))
        }
    }
}

fn editor_has_focus(u: &Uia, l: &Located) -> bool {
    match u.focused() {
        Some(f) => {
            if u.same(&f, &l.editor) {
                return true;
            }
            let fi = uia::info(&f);
            fi.hwnd != 0 && fi.hwnd == l.editor_hwnd
        }
        None => false,
    }
}

fn ensure_foreground_and_focus(u: &Uia, top: HWND, l: &Located) -> Result<(), AdapterError> {
    if uia::foreground() != top {
        uia::bring_to_front(top);
        std::thread::sleep(Duration::from_millis(150));
        if uia::foreground() != top {
            return Err(AdapterError::NotFocused);
        }
    }
    if !editor_has_focus(u, l) {
        let _ = uia::set_focus(&l.editor);
        std::thread::sleep(Duration::from_millis(80));
        if !editor_has_focus(u, l) {
            return Err(AdapterError::NotFocused);
        }
    }
    Ok(())
}

fn find_new_tab_button(u: &Uia, top: HWND) -> Option<IUIAutomationElement> {
    let root = u.from_hwnd(top).ok()?;
    for e in u.descendants(&root).ok()? {
        let i = uia::info(&e);
        if uia::is_button(i.control_type) {
            let n = i.name.to_ascii_lowercase();
            if n.contains("new tab") || i.automation_id == "AddButton" {
                return Some(e);
            }
        }
    }
    None
}

fn system_notepad() -> std::path::PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    std::path::Path::new(&root).join("System32").join("notepad.exe")
}

impl WinNotepad {
    fn reacquire(&self, u: &Uia, id: &Identity) -> Result<Located, AdapterError> {
        if !self.is_alive(id) {
            return Err(AdapterError::Stale);
        }
        let top = uia::hwnd_from(id.top_hwnd);
        let l = locate_editor(u, top).map_err(AdapterError::Inaccessible)?;
        if id.editor_hwnd != 0 && l.editor_hwnd != id.editor_hwnd {
            return Err(AdapterError::Stale);
        }
        if l.doc_id != id.doc_id {
            return Err(AdapterError::Stale);
        }
        Ok(l)
    }
}

impl NotepadAdapter for WinNotepad {
    fn open_new_document(&self, cancel: &CancelToken, timeout_ms: u64) -> Result<Identity, AdapterError> {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let before: HashSet<isize> = notepad_windows().into_iter().map(uia::hwnd_val).collect();
        if cancel.is_cancelled() {
            return Err(AdapterError::Cancelled);
        }
        // Fixed system path; never a PATH lookup or a shell string.
        super::spawn::spawn_detached(&system_notepad(), &[]).map_err(|e| AdapterError::Other(format!("could not start Notepad: {e}")))?;

        let mut new_top: Option<HWND> = None;
        while Instant::now() < deadline {
            if cancel.is_cancelled() {
                return Err(AdapterError::Cancelled);
            }
            let fresh: Vec<HWND> =
                notepad_windows().into_iter().filter(|h| !before.contains(&uia::hwnd_val(*h))).collect();
            if fresh.len() == 1 {
                new_top = Some(fresh[0]);
                break;
            }
            if fresh.len() > 1 {
                return Err(AdapterError::Other("more than one new Notepad window appeared; not guessing".into()));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let top = new_top.ok_or_else(|| {
            AdapterError::NoNewWindow(
                "Notepad did not open a new window (it may have reused an existing one). Nothing was typed.".into(),
            )
        })?;

        let u = Uia::new().map_err(AdapterError::Inaccessible)?;
        // Wait for the editor to become available.
        let mut located: Option<Located> = None;
        let mut last_err = String::new();
        while Instant::now() < deadline {
            if cancel.is_cancelled() {
                return Err(AdapterError::Cancelled);
            }
            match locate_editor(&u, top) {
                Ok(l) => {
                    located = Some(l);
                    break;
                }
                Err(e) => last_err = e,
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        let mut l = located.ok_or(AdapterError::Inaccessible(last_err))?;

        // Restored session content must never be overwritten.
        let text = read_located(&l)?;
        if !is_empty_document(&text) {
            let btn = find_new_tab_button(&u, top).ok_or(AdapterError::NotEmpty)?;
            uia::invoke(&btn).map_err(|_| AdapterError::NotEmpty)?;
            let start_doc = l.doc_id.clone();
            let mut ok = false;
            while Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(120));
                if let Ok(nl) = locate_editor(&u, top) {
                    if let Ok(t) = read_located(&nl) {
                        if is_empty_document(&t) && nl.doc_id != start_doc {
                            l = nl;
                            ok = true;
                            break;
                        }
                    }
                }
            }
            if !ok {
                return Err(AdapterError::NotEmpty);
            }
        }

        ensure_foreground_and_focus(&u, top, &l)?;
        let pid = uia::window_pid(top);
        let identity = Identity {
            session_id: uia::session_of(pid).unwrap_or(u32::MAX),
            pid,
            process_start: uia::process_start(pid).unwrap_or(0),
            top_hwnd: uia::hwnd_val(top),
            editor_hwnd: l.editor_hwnd,
            document: l.doc_name.clone(),
            doc_id: l.doc_id.clone(),
            app: "notepad".into(),
        };
        Ok(identity)
    }

    fn is_alive(&self, id: &Identity) -> bool {
        let top = uia::hwnd_from(id.top_hwnd);
        if !uia::is_window(top) || uia::class_name(top) != NOTEPAD_CLASS {
            return false;
        }
        if id.editor_hwnd != 0 && !uia::is_window(uia::hwnd_from(id.editor_hwnd)) {
            return false;
        }
        let pid = uia::window_pid(top);
        pid == id.pid
            && uia::process_start(pid).unwrap_or(0) == id.process_start
            && uia::session_of(pid) == Some(id.session_id)
    }

    fn read_text(&self, id: &Identity) -> Result<String, AdapterError> {
        let u = Uia::new().map_err(AdapterError::Inaccessible)?;
        let l = self.reacquire(&u, id)?;
        read_located(&l)
    }

    fn insert_literal_text(&self, id: &Identity, text: &str, cancel: &CancelToken) -> Result<InsertMethod, AdapterError> {
        let u = Uia::new().map_err(AdapterError::Inaccessible)?;
        let l = self.reacquire(&u, id)?;
        let top = uia::hwnd_from(id.top_hwnd);
        if cancel.is_cancelled() {
            return Err(AdapterError::Cancelled);
        }
        ensure_foreground_and_focus(&u, top, &l)?;
        let current = read_located(&l)?;
        if !is_empty_document(&current) {
            return Err(AdapterError::NotEmpty);
        }
        // Last point before dispatch.
        if cancel.is_cancelled() {
            return Err(AdapterError::Cancelled);
        }
        match uia::set_value(&l.editor, text) {
            Ok(()) => Ok(InsertMethod::UiaValuePattern),
            Err(set_err) => {
                // Never type twice: if SetValue failed but changed anything,
                // the state is unknown and we stop here.
                let after = read_located(&l)?;
                if !is_empty_document(&after) {
                    return Err(AdapterError::Other(format!(
                        "SetValue reported failure ({set_err}) but the editor changed; not retrying"
                    )));
                }
                if cancel.is_cancelled() {
                    return Err(AdapterError::Cancelled);
                }
                send_unicode(text, top, cancel)?;
                Ok(InsertMethod::SendInputUnicode)
            }
        }
    }

    fn append_literal_text(&self, id: &Identity, expected_before: &str, text: &str, cancel: &CancelToken) -> Result<InsertMethod, AdapterError> {
        let u = Uia::new().map_err(AdapterError::Inaccessible)?;
        let l = self.reacquire(&u, id)?;
        let top = uia::hwnd_from(id.top_hwnd);
        if cancel.is_cancelled() {
            return Err(AdapterError::Cancelled);
        }
        ensure_foreground_and_focus(&u, top, &l)?;
        let current = read_located(&l)?;
        // Notepad may normalise line endings; compare on \n.
        if current.replace("\r\n", "\n").replace('\r', "\n") != expected_before.replace("\r\n", "\n") {
            return Err(AdapterError::Stale);
        }
        if cancel.is_cancelled() {
            return Err(AdapterError::Cancelled);
        }
        // SetValue replaces the whole document with the verified previous
        // content plus the new text: one write, no keystrokes.
        let mut next = current.clone();
        next.push_str(text);
        uia::set_value(&l.editor, &next).map_err(|e| AdapterError::Other(format!("could not append: {e}")))?;
        Ok(InsertMethod::UiaValuePattern)
    }

    fn replace_document(&self, id: &Identity, expected_before: &str, text: &str, cancel: &CancelToken) -> Result<InsertMethod, AdapterError> {
        let u = Uia::new().map_err(AdapterError::Inaccessible)?;
        let l = self.reacquire(&u, id)?;
        let top = uia::hwnd_from(id.top_hwnd);
        if cancel.is_cancelled() {
            return Err(AdapterError::Cancelled);
        }
        ensure_foreground_and_focus(&u, top, &l)?;
        let current = read_located(&l)?;
        if current.replace("\r\n", "\n").replace('\r', "\n") != expected_before.replace("\r\n", "\n") {
            return Err(AdapterError::Stale);
        }
        if cancel.is_cancelled() {
            return Err(AdapterError::Cancelled);
        }
        uia::set_value(&l.editor, text).map_err(|e| AdapterError::Other(format!("could not replace: {e}")))?;
        Ok(InsertMethod::UiaValuePattern)
    }

    fn document_state(&self, id: &Identity) -> Result<DocumentState, AdapterError> {
        let u = Uia::new().map_err(AdapterError::Inaccessible)?;
        let l = self.reacquire(&u, id)?;
        let title = uia::window_title(uia::hwnd_from(id.top_hwnd));
        let untitled_at_open = doc_key(&id.document).to_ascii_lowercase().starts_with("untitled");
        let name = l.doc_name.trim();
        let modified_marker = if name.ends_with(". Modified.") || name.starts_with('*') {
            Some(true)
        } else if name.ends_with(". Unmodified.") {
            Some(false)
        } else if title.starts_with('*') {
            Some(true)
        } else {
            None
        };
        let unsaved_changes = modified_marker == Some(true) || title.starts_with('*');
        Ok(DocumentState { title, display_name: doc_key(&l.doc_name), untitled_at_open, modified_marker, unsaved_changes })
    }
}

/// Unicode keystrokes, only while the target window stays in the foreground.
pub(super) fn send_unicode(text: &str, top: HWND, cancel: &CancelToken) -> Result<(), AdapterError> {
    let norm = text.replace("\r\n", "\n");
    let chars: Vec<char> = norm.chars().collect();
    let total = chars.len();
    let mut typed = 0usize;
    for chunk in chars.chunks(8) {
        if cancel.is_cancelled() || uia::foreground() != top {
            return Err(AdapterError::Partial { typed, total });
        }
        let mut inputs: Vec<INPUT> = Vec::new();
        for c in chunk {
            if *c == '\n' {
                for flags in [Default::default(), KEYEVENTF_KEYUP] {
                    inputs.push(INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT { wVk: VK_RETURN, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 },
                        },
                    });
                }
                continue;
            }
            let mut buf = [0u16; 2];
            for unit in c.encode_utf16(&mut buf).iter() {
                for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
                    inputs.push(INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: *unit, dwFlags: flags, time: 0, dwExtraInfo: 0 },
                        },
                    });
                }
            }
        }
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent as usize != inputs.len() {
            return Err(AdapterError::Partial { typed, total });
        }
        typed += chunk.len();
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// Diagnostic dump of a Notepad window's UIA tree (used by `zeno-cli inspect`).
pub fn inspect(top: HWND) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(u) = Uia::new() else { return out };
    let Ok(root) = u.from_hwnd(top) else { return out };
    out.push(format!("window title={:?} class={:?}", uia::window_title(top), uia::class_name(top)));
    if let Ok(all) = u.descendants(&root) {
        for e in all {
            let i = uia::info(&e);
            let sel = if uia::is_tab_item(i.control_type) && uia::is_selected(&e) { " [selected]" } else { "" };
            out.push(format!(
                "{:<9} name={:?} class={:?} aid={:?} hwnd={} offscreen={} focus={}{}",
                uia::control_type_name(i.control_type),
                i.name.chars().take(60).collect::<String>(),
                i.class,
                i.automation_id,
                i.hwnd,
                i.offscreen,
                i.focused,
                sel
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::doc_key;
    #[test]
    fn doc_key_strips_modified_markers() {
        assert_eq!(doc_key("*Untitled"), "Untitled");
        assert_eq!(doc_key("Untitled \u{2022}"), "Untitled");
        assert_eq!(doc_key("Untitled"), "Untitled");
        assert_eq!(doc_key("Untitled. Unmodified."), "Untitled");
        assert_eq!(doc_key("project review at four. Modified."), "project review at four");
    }
}
