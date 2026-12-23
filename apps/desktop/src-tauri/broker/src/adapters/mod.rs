//! Typed adapter interfaces. Real Windows implementations live in
//! `windows_notepad.rs` / `windows_window.rs`. Simulated adapters exist only
//! in test code (`tests/` and `#[cfg(test)]`), never in the shipped broker.

use crate::cancel::CancelToken;
use serde::{Deserialize, Serialize};

pub mod desktop;
#[cfg(windows)]
pub mod uia;
#[cfg(windows)]
pub mod win_devices;
#[cfg(windows)]
pub mod win_ocr;
#[cfg(windows)]
pub mod win_system;
#[cfg(windows)]
pub mod win_edit;
#[cfg(windows)]
pub mod windows_desktop;
#[cfg(windows)]
pub mod spawn;
#[cfg(windows)]
pub mod win_diag;
#[cfg(windows)]
pub mod windows_notepad;
#[cfg(windows)]
pub mod windows_window;

/// Identity of a live desktop target. A reference minted from this is valid
/// only while the same user session, process (pid + start time), top-level
/// window, editor control and document are still present.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub session_id: u32,
    pub pid: u32,
    pub process_start: u64,
    pub top_hwnd: isize,
    pub editor_hwnd: isize,
    /// Display name of the document when the reference was minted.
    pub document: String,
    /// Stable document identity (UIA runtime id of the tab, or of the editor
    /// for single-document apps). Names can change (Windows 11 Notepad names
    /// untitled tabs after their first line), identities cannot.
    pub doc_id: String,
    pub app: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentState {
    pub title: String,
    pub display_name: String,
    /// The document had no backing file when ZENO opened it.
    pub untitled_at_open: bool,
    /// Modified marker shown by the app (if the app exposes one).
    pub modified_marker: Option<bool>,
    /// Unsaved changes are present (modified marker or "*" title).
    pub unsaved_changes: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum InsertMethod {
    UiaValuePattern,
    SendInputUnicode,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AdapterError {
    #[error("cancelled before the action was dispatched")]
    Cancelled,
    #[error("timed out: {0}")]
    Timeout(String),
    #[error("no new window appeared: {0}")]
    NoNewWindow(String),
    #[error("editor not accessible: {0}")]
    Inaccessible(String),
    #[error("editor is not empty")]
    NotEmpty,
    #[error("editor is not focused")]
    NotFocused,
    #[error("target no longer matches its identity")]
    Stale,
    #[error("partially typed {typed} of {total} characters before interruption")]
    Partial { typed: usize, total: usize },
    #[error("{0}")]
    Other(String),
    #[error("not supported on this platform")]
    Unsupported,
}

pub trait NotepadAdapter: Send + Sync {
    /// Launch a fresh Notepad document and return the identity of its empty,
    /// focused editor. Must never return a restored or reused non-empty tab.
    fn open_new_document(&self, cancel: &CancelToken, timeout_ms: u64) -> Result<Identity, AdapterError>;
    fn is_alive(&self, id: &Identity) -> bool;
    fn read_text(&self, id: &Identity) -> Result<String, AdapterError>;
    /// Re-verify the editor is empty and focused immediately before writing,
    /// then write `text` exactly once.
    fn insert_literal_text(&self, id: &Identity, text: &str, cancel: &CancelToken) -> Result<InsertMethod, AdapterError>;
    fn document_state(&self, id: &Identity) -> Result<DocumentState, AdapterError>;
    /// Dictation: append `text` once, only if the document still holds exactly
    /// `expected_before` (what ZENO last verified). Any other content means
    /// the user edited it, so nothing is written (`Stale`).
    /// Replace the whole document, only if it still equals `expected_before`.
    fn replace_document(&self, _id: &Identity, _expected_before: &str, _text: &str, _cancel: &CancelToken) -> Result<InsertMethod, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn append_literal_text(&self, _id: &Identity, _expected_before: &str, _text: &str, _cancel: &CancelToken) -> Result<InsertMethod, AdapterError> {
        Err(AdapterError::Unsupported)
    }
}

/// One display, in ZENO's numbering: 1 = primary, then left to right.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayInfo {
    pub index: usize,
    pub name: String,
    pub primary: bool,
    /// Physical pixels.
    pub bounds: Rect,
    pub work: Rect,
    pub scale_percent: u32,
}

pub trait WindowAdapter: Send + Sync {
    fn is_alive(&self, id: &Identity) -> bool;
    /// Displays attached now (numbered as in [`DisplayInfo`]).
    fn displays(&self) -> Vec<DisplayInfo> {
        vec![]
    }
    /// The display (index) that holds most of the window.
    fn display_of(&self, _id: &Identity) -> Option<usize> {
        None
    }
    /// Move the window onto `display`, keeping its size (clamped to the work
    /// area) and its relative position. Returns (before, after) frame bounds.
    fn move_to_display(&self, _id: &Identity, _display: &DisplayInfo, _cancel: &CancelToken) -> Result<(Rect, Rect), AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn bounds(&self, id: &Identity) -> Result<Rect, AdapterError>;
    /// Snap to the left/right half of the window's current monitor work area.
    /// Returns (before, after) visible frame bounds.
    fn snap(&self, id: &Identity, left: bool, cancel: &CancelToken) -> Result<(Rect, Rect), AdapterError>;
    fn set_bounds(&self, id: &Identity, r: &Rect) -> Result<Rect, AdapterError>;
}

/// Desktop adapter for this build (approved apps, input, screen, system).
pub fn platform_desktop() -> std::sync::Arc<dyn desktop::DesktopAdapter> {
    #[cfg(windows)]
    {
        windows_desktop::start_foreground_tracker();
        std::sync::Arc::new(windows_desktop::WinDesktop)
    }
    #[cfg(not(windows))]
    {
        std::sync::Arc::new(desktop::NoDesktop)
    }
}

/// Current interactive session id of this process.
pub fn current_session_id() -> u32 {
    #[cfg(windows)]
    {
        windows_notepad::current_session_id()
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// Platform adapters for this build. Non-Windows builds get adapters that
/// refuse every action, so portable tests can run without faking success.
pub fn platform_adapters() -> (std::sync::Arc<dyn NotepadAdapter>, std::sync::Arc<dyn WindowAdapter>) {
    #[cfg(windows)]
    {
        (
            std::sync::Arc::new(windows_notepad::WinNotepad::default()),
            std::sync::Arc::new(windows_window::WinWindow),
        )
    }
    #[cfg(not(windows))]
    {
        (std::sync::Arc::new(Unsupported), std::sync::Arc::new(Unsupported))
    }
}

/// Refuses everything (non-Windows builds and tests).
pub struct Unsupported;
impl NotepadAdapter for Unsupported {
    fn open_new_document(&self, _: &CancelToken, _: u64) -> Result<Identity, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn is_alive(&self, _: &Identity) -> bool {
        false
    }
    fn read_text(&self, _: &Identity) -> Result<String, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn insert_literal_text(&self, _: &Identity, _: &str, _: &CancelToken) -> Result<InsertMethod, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn document_state(&self, _: &Identity) -> Result<DocumentState, AdapterError> {
        Err(AdapterError::Unsupported)
    }
}
impl WindowAdapter for Unsupported {
    fn is_alive(&self, _: &Identity) -> bool {
        false
    }
    fn bounds(&self, _: &Identity) -> Result<Rect, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn snap(&self, _: &Identity, _: bool, _: &CancelToken) -> Result<(Rect, Rect), AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn set_bounds(&self, _: &Identity, _: &Rect) -> Result<Rect, AdapterError> {
        Err(AdapterError::Unsupported)
    }
}
