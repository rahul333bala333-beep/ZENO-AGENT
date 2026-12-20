//! Rust mirror of packages/contracts/schemas. Unknown fields fail closed
//! (`deny_unknown_fields`) so a planner cannot smuggle extra arguments.

use serde::{Deserialize, Serialize};
use serde_json::Map;
use serde_json::Value;

pub const SCHEMA_VERSION: &str = "1.0.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Typed,
    Voice,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expected {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_equals: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor_empty: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_unsaved: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreground_app: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    pub schema_version: String,
    pub task_id: String,
    pub turn_id: String,
    pub revision: u32,
    pub step_id: String,
    pub depends_on: Vec<String>,
    pub tool: String,
    pub target_ref: Option<String>,
    pub args: Map<String, Value>,
    pub expected: Expected,
    pub deadline: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Verified,
    Unverified,
    Failed,
    Refused,
    Cancelled,
    HandedBack,
    Skipped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    UnknownTool,
    UnknownField,
    InvalidArgument,
    NotGranted,
    TargetStale,
    TargetAmbiguous,
    EditorNotEmpty,
    EditorInaccessible,
    TextMismatch,
    DeadlineExceeded,
    Cancelled,
    RevisionSuperseded,
    LeaseUnavailable,
    AdapterError,
    UnsupportedPlatform,
    ApprovalRequired,
    HandbackRequired,
    RejectedByPolicy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextDiff {
    pub expected_len: usize,
    pub actual_len: usize,
    pub first_difference_at: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepResult {
    pub schema_version: String,
    pub task_id: String,
    pub step_id: String,
    pub operation_id: String,
    pub status: StepStatus,
    pub observation: String,
    pub error_code: Option<ErrorCode>,
    pub timestamp: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<TextDiff>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntentKind {
    NotepadType,
    AppLaunch,
    WindowMove,
    Control,
    DictationStart,
    DictationEnd,
    QueryStatus,
    Desktop,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlWord {
    Stop,
    StopEverything,
    Quiet,
    Pause,
    Resume,
    Cancel,
    ForgetSession,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "en")]
    En,
    #[serde(rename = "ta")]
    Ta,
    #[serde(rename = "ta-en")]
    TaEn,
    #[serde(rename = "unknown")]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParserKind {
    Deterministic,
    Model,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Intent {
    pub schema_version: String,
    pub parser: ParserKind,
    pub parser_version: String,
    pub kind: IntentKind,
    pub source: Source,
    #[serde(default)]
    pub language: Option<Language>,
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub control: Option<ControlWord>,
    #[serde(default)]
    pub direction: Option<Direction>,
    pub confidence: f32,
    #[serde(default)]
    pub clarification: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actions: Option<Vec<crate::actions::Action>>,
}
