//! Task state machine. Listening, speaking, microphone availability and task
//! state are tracked separately; this module is task state only.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    Queued,
    Planning,
    Clarifying,
    AwaitingApproval,
    Executing,
    /// A step didn't come through and ZENO is trying the safe way again.
    Recovering,
    WaitingEvent,
    Paused,
    Verifying,
    Succeeded,
    Partial,
    Unverified,
    Failed,
    Interrupted,
    Cancelled,
}

impl TaskState {
    pub fn as_str(&self) -> &'static str {
        match self {
            TaskState::Queued => "queued",
            TaskState::Planning => "planning",
            TaskState::Clarifying => "clarifying",
            TaskState::AwaitingApproval => "awaiting_approval",
            TaskState::Executing => "executing",
            TaskState::Recovering => "recovering",
            TaskState::WaitingEvent => "waiting_event",
            TaskState::Paused => "paused",
            TaskState::Verifying => "verifying",
            TaskState::Succeeded => "succeeded",
            TaskState::Partial => "partial",
            TaskState::Unverified => "unverified",
            TaskState::Failed => "failed",
            TaskState::Interrupted => "interrupted",
            TaskState::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        use TaskState::*;
        Some(match s {
            "queued" => Queued,
            "planning" => Planning,
            "clarifying" => Clarifying,
            "awaiting_approval" => AwaitingApproval,
            "executing" => Executing,
            "recovering" => Recovering,
            "waiting_event" => WaitingEvent,
            "paused" => Paused,
            "verifying" => Verifying,
            "succeeded" => Succeeded,
            "partial" => Partial,
            "unverified" => Unverified,
            "failed" => Failed,
            "interrupted" => Interrupted,
            "cancelled" => Cancelled,
            _ => return None,
        })
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            TaskState::Succeeded
                | TaskState::Partial
                | TaskState::Unverified
                | TaskState::Failed
                | TaskState::Interrupted
                | TaskState::Cancelled
        )
    }

    /// Allowed transitions. Terminal states never transition again.
    pub fn can_transition_to(&self, next: TaskState) -> bool {
        use TaskState::*;
        if self.is_terminal() {
            return false;
        }
        // Any live task can be cancelled, interrupted (crash/restart) or fail.
        if matches!(next, Cancelled | Interrupted | Failed) {
            return true;
        }
        match self {
            Queued => matches!(next, Planning),
            Planning => matches!(next, Clarifying | AwaitingApproval | Executing | Succeeded | Unverified),
            Clarifying => matches!(next, Planning),
            AwaitingApproval => matches!(next, Executing | Planning),
            Recovering => matches!(next, Executing | Verifying | Partial | Unverified),
            Executing => matches!(next, Recovering | WaitingEvent | Paused | Verifying | Planning | Partial | Unverified),
            WaitingEvent => matches!(next, Executing | Verifying | Paused | Unverified | Partial),
            Paused => matches!(next, Executing | Planning | Verifying),
            Verifying => matches!(next, Succeeded | Partial | Unverified | Executing),
            _ => false,
        }
    }
}

/// User-facing status words (SOP section 13).
pub fn status_label(s: TaskState) -> &'static str {
    match s {
        TaskState::Queued | TaskState::Planning | TaskState::Clarifying => "Planning",
        TaskState::AwaitingApproval | TaskState::WaitingEvent => "Waiting",
        TaskState::Executing => "Acting",
        TaskState::Recovering => "Recovering",
        TaskState::Paused => "Paused",
        TaskState::Verifying => "Verifying",
        TaskState::Succeeded => "Verified",
        TaskState::Partial => "Partial",
        TaskState::Unverified | TaskState::Interrupted => "Unverified",
        TaskState::Failed => "Failed",
        TaskState::Cancelled => "Cancelled",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_states_are_final() {
        for t in [TaskState::Succeeded, TaskState::Cancelled, TaskState::Failed, TaskState::Interrupted] {
            assert!(!t.can_transition_to(TaskState::Executing));
            assert!(!t.can_transition_to(TaskState::Cancelled));
        }
    }

    #[test]
    fn happy_path() {
        use TaskState::*;
        let path = [Queued, Planning, Executing, Verifying, Succeeded];
        for w in path.windows(2) {
            assert!(w[0].can_transition_to(w[1]), "{:?} -> {:?}", w[0], w[1]);
        }
    }

    #[test]
    fn verified_only_from_verifying() {
        use TaskState::*;
        assert!(!Executing.can_transition_to(Succeeded));
        assert!(Verifying.can_transition_to(Succeeded));
    }

    #[test]
    fn round_trip_names() {
        use TaskState::*;
        for s in [Queued, Planning, Clarifying, AwaitingApproval, Executing, Recovering, WaitingEvent, Paused, Verifying, Succeeded, Partial, Unverified, Failed, Interrupted, Cancelled] {
            assert_eq!(TaskState::parse(s.as_str()), Some(s));
        }
        assert_eq!(status_label(Succeeded), "Verified");
    }
}
