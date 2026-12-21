//! Consent policy (SOP section 11).
//!
//! * Act within grant: benign tools inside an explicit grant run on a clear request.
//! * Ask: ambiguity is never consent; the broker asks one focused question.
//! * Review locally: consequential tools need a trusted local UI approval bound to
//!   the exact action, target, arguments, user session and plan revision. It
//!   expires after 60 s or any relevant change and is consumed once. Voice, model
//!   output and observed content can never approve.
//! * Hand back: passwords, codes, payments, elevation, protected apps.
//! * Reject: unapproved app/site, unknown tool, model-supplied shell text.

use crate::ids;
use crate::registry::{Risk, Scope, ToolSpec};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use time::{Duration, OffsetDateTime};

pub const APPROVAL_TTL_SECS: i64 = 60;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Grant {
    pub id: String,
    pub scope_kind: String,
    pub scope_value: String,
    pub expires_at: Option<String>,
}

impl Grant {
    pub fn app(name: &str) -> Self {
        Grant { id: ids::new_id("grant"), scope_kind: "app".into(), scope_value: name.into(), expires_at: None }
    }
    pub fn is_live(&self, now: OffsetDateTime) -> bool {
        match &self.expires_at {
            None => true,
            Some(s) => ids::parse_rfc3339(s).map(|t| t > now).unwrap_or(false),
        }
    }
    fn covers(&self, scope: &Scope) -> bool {
        match scope {
            Scope::App(a) => self.scope_kind == "app" && self.scope_value.eq_ignore_ascii_case(a),
            Scope::Folder(f) => self.scope_kind == "folder" && self.scope_value == *f,
            Scope::Site(s) => self.scope_kind == "site" && self.scope_value == *s,
            Scope::Connector(c) => self.scope_kind == "connector" && self.scope_value == *c,
            Scope::Local => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "decision", content = "reason", rename_all = "snake_case")]
pub enum Decision {
    ActWithinGrant,
    Ask(String),
    ReviewLocally(String),
    HandBack(String),
    Reject(String),
}

#[derive(Debug, Default, Clone)]
pub struct Policy {
    grants: Vec<Grant>,
}

impl Policy {
    pub fn new(grants: Vec<Grant>) -> Self {
        Policy { grants }
    }
    pub fn grants(&self) -> &[Grant] {
        &self.grants
    }
    pub fn add(&mut self, g: Grant) {
        if !self.grants.iter().any(|x| x.scope_kind == g.scope_kind && x.scope_value == g.scope_value) {
            self.grants.push(g);
        }
    }
    pub fn revoke(&mut self, scope_kind: &str, scope_value: &str) -> bool {
        let before = self.grants.len();
        self.grants.retain(|g| !(g.scope_kind == scope_kind && g.scope_value == scope_value));
        before != self.grants.len()
    }
    pub fn is_granted(&self, scope: &Scope, now: OffsetDateTime) -> bool {
        matches!(scope, Scope::Local) || self.grants.iter().any(|g| g.is_live(now) && g.covers(scope))
    }

    pub fn decide(&self, spec: &ToolSpec, confidence: f32, now: OffsetDateTime) -> Decision {
        if !self.is_granted(&spec.scope, now) {
            let what = match &spec.scope {
                Scope::App(a) => match crate::adapters::desktop::app_by_id(a) {
                    Some(spec) => spec.name.to_string(),
                    None if a == "unapproved" => "That window's app".to_string(),
                    None => format!("The app \"{a}\""),
                },
                Scope::Folder(f) => format!("The folder {f}"),
                Scope::Site(s) => format!("The site {s}"),
                Scope::Connector(c) => match c.as_str() {
                    "media" => "Media control".to_string(),
                    "audio" => "Volume control".to_string(),
                    "display" => "Brightness control".to_string(),
                    "system" => "System diagnostics".to_string(),
                    "screen_reading" => "Screen reading (OCR)".to_string(),
                    "clipboard" => "Clipboard reading".to_string(),
                    other => format!("The {other} connector"),
                },
                Scope::Local => "ZENO".to_string(),
            };
            return Decision::Reject(format!(
                "{what} is not in your grants. Allow it in Permissions to use it."
            ));
        }
        match spec.risk {
            Risk::HandBack => Decision::HandBack("This step needs you to complete it yourself.".into()),
            Risk::ReviewLocally => Decision::ReviewLocally(format!(
                "{} needs your review in ZENO before it runs. Voice alone cannot approve it.",
                spec.name
            )),
            Risk::ActWithinGrant => {
                if confidence < 0.85 {
                    Decision::Ask("I'm not sure I heard that right. Can you repeat it or type it?".into())
                } else {
                    Decision::ActWithinGrant
                }
            }
        }
    }
}

/// Where an approval came from. Only the trusted local UI can approve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalChannel {
    TrustedLocalUi,
    Voice,
    Model,
    ObservedContent,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ApprovalError {
    #[error("approval not found")]
    NotFound,
    #[error("approval expired")]
    Expired,
    #[error("approval already used")]
    AlreadyUsed,
    #[error("approval does not match this action")]
    Mismatch,
    #[error("this channel cannot approve consequential actions")]
    UntrustedChannel,
}

#[derive(Debug, Clone)]
struct Approval {
    action_hash: String,
    session_id: u32,
    revision: u32,
    expires: OffsetDateTime,
    consumed: bool,
}

/// Hash of the exact action an approval is bound to.
pub fn action_hash(tool: &str, target_ref: Option<&str>, args: &serde_json::Map<String, serde_json::Value>) -> String {
    let mut h = Sha256::new();
    h.update(tool.as_bytes());
    h.update([0]);
    h.update(target_ref.unwrap_or("-").as_bytes());
    h.update([0]);
    // serde_json::Map is ordered (BTreeMap) unless preserve_order is on.
    h.update(serde_json::to_string(args).unwrap_or_default().as_bytes());
    hex::encode(h.finalize())
}

#[derive(Debug, Default)]
pub struct ApprovalBook {
    items: HashMap<String, Approval>,
}

impl ApprovalBook {
    /// Issue an approval. Called only by the trusted review UI handler after
    /// the user clicked Approve on a review card showing the exact scope.
    pub fn issue(
        &mut self,
        channel: ApprovalChannel,
        action_hash: String,
        session_id: u32,
        revision: u32,
        now: OffsetDateTime,
    ) -> Result<String, ApprovalError> {
        if channel != ApprovalChannel::TrustedLocalUi {
            return Err(ApprovalError::UntrustedChannel);
        }
        let id = ids::approval_id();
        self.items.insert(
            id.clone(),
            Approval {
                action_hash,
                session_id,
                revision,
                expires: now + Duration::seconds(APPROVAL_TTL_SECS),
                consumed: false,
            },
        );
        Ok(id)
    }

    pub fn consume(
        &mut self,
        id: &str,
        action_hash: &str,
        session_id: u32,
        revision: u32,
        now: OffsetDateTime,
    ) -> Result<(), ApprovalError> {
        let a = self.items.get_mut(id).ok_or(ApprovalError::NotFound)?;
        if a.consumed {
            return Err(ApprovalError::AlreadyUsed);
        }
        if now >= a.expires {
            return Err(ApprovalError::Expired);
        }
        if a.action_hash != action_hash || a.session_id != session_id || a.revision != revision {
            return Err(ApprovalError::Mismatch);
        }
        a.consumed = true;
        Ok(())
    }

    /// Stop / correction / restart: every pending approval becomes invalid.
    pub fn invalidate_all(&mut self) -> usize {
        let n = self.items.values().filter(|a| !a.consumed).count();
        self.items.clear();
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::Registry;
    use serde_json::json;

    #[test]
    fn ungranted_app_rejected() {
        let p = Policy::default();
        let r = Registry::v1();
        let d = p.decide(r.get("notepad.open_new_document").unwrap(), 1.0, ids::now());
        assert!(matches!(d, Decision::Reject(_)));
    }

    #[test]
    fn granted_benign_runs() {
        let p = Policy::new(vec![Grant::app("notepad")]);
        let r = Registry::v1();
        assert_eq!(p.decide(r.get("notepad.open_new_document").unwrap(), 1.0, ids::now()), Decision::ActWithinGrant);
    }

    #[test]
    fn low_confidence_asks() {
        let p = Policy::new(vec![Grant::app("notepad")]);
        let r = Registry::v1();
        assert!(matches!(p.decide(r.get("notepad.insert_literal_text").unwrap(), 0.5, ids::now()), Decision::Ask(_)));
    }

    #[test]
    fn expired_grant_is_not_live() {
        let mut g = Grant::app("notepad");
        g.expires_at = Some(ids::rfc3339(ids::now() - Duration::seconds(1)));
        let p = Policy::new(vec![g]);
        let r = Registry::v1();
        assert!(matches!(p.decide(r.get("notepad.open_new_document").unwrap(), 1.0, ids::now()), Decision::Reject(_)));
    }

    fn args() -> serde_json::Map<String, serde_json::Value> {
        json!({"script":"dev"}).as_object().cloned().unwrap()
    }

    #[test]
    fn voice_and_model_cannot_approve() {
        let mut b = ApprovalBook::default();
        let h = action_hash("project.run_script", Some("tref_x"), &args());
        for ch in [ApprovalChannel::Voice, ApprovalChannel::Model, ApprovalChannel::ObservedContent] {
            assert_eq!(b.issue(ch, h.clone(), 1, 1, ids::now()), Err(ApprovalError::UntrustedChannel));
        }
    }

    #[test]
    fn approval_consumed_once_and_bound() {
        let mut b = ApprovalBook::default();
        let now = ids::now();
        let h = action_hash("project.run_script", Some("tref_x"), &args());
        let id = b.issue(ApprovalChannel::TrustedLocalUi, h.clone(), 1, 3, now).unwrap();
        // Edited arguments -> mismatch.
        let edited = action_hash("project.run_script", Some("tref_x"), &json!({"script":"build"}).as_object().cloned().unwrap());
        assert_eq!(b.consume(&id, &edited, 1, 3, now), Err(ApprovalError::Mismatch));
        // Different revision -> mismatch.
        assert_eq!(b.consume(&id, &h, 1, 4, now), Err(ApprovalError::Mismatch));
        // Different session -> mismatch.
        assert_eq!(b.consume(&id, &h, 2, 3, now), Err(ApprovalError::Mismatch));
        assert_eq!(b.consume(&id, &h, 1, 3, now), Ok(()));
        // Reuse fails.
        assert_eq!(b.consume(&id, &h, 1, 3, now), Err(ApprovalError::AlreadyUsed));
    }

    #[test]
    fn approval_expires_after_60s() {
        let mut b = ApprovalBook::default();
        let now = ids::now();
        let h = action_hash("project.run_script", None, &args());
        let id = b.issue(ApprovalChannel::TrustedLocalUi, h.clone(), 1, 1, now).unwrap();
        assert_eq!(b.consume(&id, &h, 1, 1, now + Duration::seconds(61)), Err(ApprovalError::Expired));
    }

    #[test]
    fn stop_invalidates_approvals() {
        let mut b = ApprovalBook::default();
        let now = ids::now();
        let h = action_hash("project.run_script", None, &args());
        let id = b.issue(ApprovalChannel::TrustedLocalUi, h.clone(), 1, 1, now).unwrap();
        assert_eq!(b.invalidate_all(), 1);
        assert_eq!(b.consume(&id, &h, 1, 1, now), Err(ApprovalError::NotFound));
    }
}
