//! Local target registry. Only the broker mints references; a planner or
//! model can only echo a reference it was given. References are bound to the
//! current user session and to a live process/window/control/document
//! identity, and are revalidated before every dispatch.

use crate::adapters::Identity;
use crate::ids;
use serde::Serialize;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Follow-ups such as "move it left" may use the last uniquely verified
/// window for up to two minutes.
pub const FOLLOWUP_TTL: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetKind {
    Editor,
    Window,
}

#[derive(Debug, Clone)]
pub struct Binding {
    pub kind: TargetKind,
    pub identity: Identity,
    pub task_id: String,
    pub minted_at: Instant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveError {
    Unknown,
    WrongSession,
    NoRecentTarget,
    Expired,
}

#[derive(Debug)]
pub struct TargetRegistry {
    session_id: u32,
    map: HashMap<String, Binding>,
    last_window: Option<(String, Instant)>,
}

impl TargetRegistry {
    pub fn new(session_id: u32) -> Self {
        TargetRegistry { session_id, map: HashMap::new(), last_window: None }
    }

    pub fn mint(&mut self, kind: TargetKind, identity: Identity, task_id: &str) -> String {
        let r = ids::target_ref();
        self.map.insert(
            r.clone(),
            Binding { kind, identity, task_id: task_id.to_string(), minted_at: Instant::now() },
        );
        r
    }

    pub fn get(&self, r: &str) -> Result<&Binding, ResolveError> {
        let b = self.map.get(r).ok_or(ResolveError::Unknown)?;
        if b.identity.session_id != self.session_id {
            return Err(ResolveError::WrongSession);
        }
        Ok(b)
    }

    /// The reference of `kind` minted for `task_id`, if still registered.
    pub fn find_for_task(&self, task_id: &str, kind: TargetKind) -> Option<(String, &Binding)> {
        self.map.iter().find(|(_, b)| b.task_id == task_id && b.kind == kind).map(|(r, b)| (r.clone(), b))
    }

    /// Record the last *verified* window for follow-up references.
    pub fn note_verified_window(&mut self, r: &str) {
        if self.map.contains_key(r) {
            self.last_window = Some((r.to_string(), Instant::now()));
        }
    }

    pub fn resolve_followup(&self, now: Instant) -> Result<String, ResolveError> {
        match &self.last_window {
            None => Err(ResolveError::NoRecentTarget),
            Some((r, at)) => {
                if now.duration_since(*at) > FOLLOWUP_TTL {
                    Err(ResolveError::Expired)
                } else {
                    self.get(r).map(|_| r.clone())
                }
            }
        }
    }

    /// Lock, profile change, "Forget this session".
    pub fn clear(&mut self) {
        self.map.clear();
        self.last_window = None;
    }

    /// The newest live editor reference (a note ZENO opened in this session).
    pub fn latest_editor(&self) -> Option<(String, crate::adapters::Identity)> {
        self.map
            .iter()
            .filter(|(_, b)| b.kind == TargetKind::Editor && b.identity.session_id == self.session_id)
            .max_by_key(|(_, b)| b.minted_at)
            .map(|(r, b)| (r.clone(), b.identity.clone()))
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ident(session: u32) -> Identity {
        Identity {
            session_id: session,
            pid: 10,
            process_start: 99,
            top_hwnd: 1,
            editor_hwnd: 2,
            document: "Untitled".into(),
            doc_id: "tab:42.1.2".into(),
            app: "notepad".into(),
        }
    }

    #[test]
    fn unknown_reference_rejected() {
        let r = TargetRegistry::new(1);
        assert_eq!(r.get("tref_deadbeef").unwrap_err(), ResolveError::Unknown);
    }

    #[test]
    fn other_session_rejected() {
        let mut r = TargetRegistry::new(1);
        let t = r.mint(TargetKind::Editor, ident(2), "task_x");
        assert_eq!(r.get(&t).unwrap_err(), ResolveError::WrongSession);
    }

    #[test]
    fn followup_expires_after_two_minutes() {
        let mut r = TargetRegistry::new(1);
        let t = r.mint(TargetKind::Window, ident(1), "task_x");
        assert_eq!(r.resolve_followup(Instant::now()).unwrap_err(), ResolveError::NoRecentTarget);
        r.note_verified_window(&t);
        assert_eq!(r.resolve_followup(Instant::now()).unwrap(), t);
        let later = Instant::now() + FOLLOWUP_TTL + Duration::from_secs(1);
        assert_eq!(r.resolve_followup(later).unwrap_err(), ResolveError::Expired);
    }

    #[test]
    fn clear_forgets_everything() {
        let mut r = TargetRegistry::new(1);
        let t = r.mint(TargetKind::Window, ident(1), "task_x");
        r.note_verified_window(&t);
        r.clear();
        assert!(r.is_empty());
        assert_eq!(r.resolve_followup(Instant::now()).unwrap_err(), ResolveError::NoRecentTarget);
    }
}
