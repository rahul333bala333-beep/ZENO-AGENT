//! Prefixed random identifiers and timestamps.

use rand::RngCore;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

fn hex32() -> String {
    let mut b = [0u8; 16];
    rand::rng().fill_bytes(&mut b);
    hex::encode(b)
}

pub fn new_id(prefix: &str) -> String {
    format!("{prefix}_{}", hex32())
}

pub fn task_id() -> String {
    new_id("task")
}
pub fn turn_id() -> String {
    new_id("turn")
}
pub fn step_id() -> String {
    new_id("step")
}
pub fn op_id() -> String {
    new_id("op")
}
pub fn target_ref() -> String {
    new_id("tref")
}
pub fn approval_id() -> String {
    new_id("appr")
}
pub fn undo_ref() -> String {
    new_id("undo")
}

pub fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

pub fn rfc3339(t: OffsetDateTime) -> String {
    t.format(&Rfc3339).unwrap_or_else(|_| "1970-01-01T00:00:00Z".into())
}

pub fn now_rfc3339() -> String {
    rfc3339(now())
}

pub fn parse_rfc3339(s: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(s, &Rfc3339).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ids_have_prefix_and_32_hex() {
        let id = task_id();
        assert!(id.starts_with("task_"));
        assert_eq!(id.len(), 5 + 32);
        assert!(id[5..].chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(task_id(), task_id());
    }
}
