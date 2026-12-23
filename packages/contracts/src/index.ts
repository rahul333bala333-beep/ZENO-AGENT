// TypeScript mirror of packages/contracts/schemas (schema_version 1.0.0).
// The Rust broker (apps/desktop/src-tauri/broker/src/contracts.rs) is the
// enforcing implementation; tests/contract checks both against the schemas.

export const SCHEMA_VERSION = "1.0.0" as const;

export type Source = "typed" | "voice";

export type TaskState =
  | "queued" | "planning" | "clarifying" | "awaiting_approval" | "executing" | "recovering"
  | "waiting_event" | "paused" | "verifying" | "succeeded" | "partial"
  | "unverified" | "failed" | "interrupted" | "cancelled";

/** User-facing status words (SOP section 13). */
export type StatusLabel =
  | "Idle" | "Listening" | "Planning" | "Acting" | "Recovering" | "Waiting" | "Paused" | "Verifying"
  | "Verified" | "Partial" | "Unverified" | "Failed" | "Cancelled";

export type StepStatus = "verified" | "unverified" | "failed" | "refused" | "cancelled" | "handed_back" | "skipped";

export type ErrorCode =
  | "unknown_tool" | "unknown_field" | "invalid_argument" | "not_granted" | "target_stale"
  | "target_ambiguous" | "editor_not_empty" | "editor_inaccessible" | "text_mismatch"
  | "deadline_exceeded" | "cancelled" | "revision_superseded" | "lease_unavailable"
  | "adapter_error" | "unsupported_platform" | "approval_required" | "handback_required"
  | "rejected_by_policy";

export interface Expected {
  text_equals?: string;
  editor_empty?: boolean;
  document_unsaved?: boolean;
  foreground_app?: string;
}

export interface Proposal {
  schema_version: typeof SCHEMA_VERSION;
  task_id: string;
  turn_id: string;
  revision: number;
  step_id: string;
  depends_on: string[];
  tool: string;
  target_ref: string | null;
  args: Record<string, unknown>;
  expected: Expected;
  deadline: string;
}

export interface TextDiff {
  expected_len: number;
  actual_len: number;
  first_difference_at: number;
}

export interface StepResult {
  schema_version: typeof SCHEMA_VERSION;
  task_id: string;
  step_id: string;
  operation_id: string;
  status: StepStatus;
  observation: string;
  error_code: ErrorCode | null;
  timestamp: string;
  undo_ref?: string | null;
  diff?: TextDiff | null;
}

export type IntentKind =
  | "notepad_type" | "app_launch" | "window_move" | "control"
  | "dictation_start" | "dictation_end" | "query_status" | "desktop" | "unknown";

/** One desktop step (kind = "desktop"); see broker/src/actions.rs. */
export interface DesktopAction {
  action: string;
  [field: string]: unknown;
}

export interface Intent {
  schema_version: typeof SCHEMA_VERSION;
  parser: "deterministic" | "model";
  parser_version: string;
  kind: IntentKind;
  source: Source;
  language?: "en" | "ta" | "ta-en" | "unknown" | null;
  app?: string | null;
  text?: string | null;
  control?: "stop" | "stop_everything" | "quiet" | "pause" | "resume" | "cancel" | "forget_session" | null;
  direction?: "left" | "right" | null;
  confidence: number;
  clarification?: string | null;
  actions?: DesktopAction[] | null;
}

export type ReplyKind = "result" | "clarify" | "refusal" | "info" | "handback";

export interface PlanStep {
  ordinal: number;
  step_id: string;
  tool: string;
  summary: string;
}

/** Events emitted by the broker to the UI ("zeno://event"). */
export type BrokerEvent =
  | { type: "task_state"; task_id: string; state: TaskState; label: StatusLabel; revision: number }
  | { type: "plan"; task_id: string; revision: number; steps: PlanStep[] }
  | { type: "step"; task_id: string; ordinal: number; tool: string; result: StepResult }
  | { type: "reply"; task_id: string | null; kind: ReplyKind; text: string }
  | { type: "reply_chunk"; turn_id: string; text: string }
  | { type: "stopped"; cancelled_tasks: number; approvals_invalidated: number; broker_cancel_us: number; committed: string[] }
  | { type: "paused"; paused: boolean }
  | { type: "quiet" }
  | { type: "target"; task_id: string; app: string; document: string; kind: "editor" | "window" }
  | { type: "automation_enabled"; enabled: boolean; reason: string | null }
  | { type: "dictation"; active: boolean; document: string | null }
  | { type: "review"; review_id: string; task_id: string; title: string; details: string[]; expires_in_s: number }
  | { type: "review_closed"; review_id: string; approved: boolean }
  | { type: "job"; job_id: string; kind: string; title: string; state: string; last_signal: string | null }
  | { type: "notify"; title: string; body: string; job_id: string | null; rule: string; measured_at: string }
  | { type: "files"; items: FileHit[] }
  /** Numbers or grid over one window (physical px); window null = hide. */
  | { type: "marks"; app: string | null; hwnd: number | null; window: ScreenRect | null; marks: MarkView[]; grid: ScreenRect | null };

export interface ScreenRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export interface MarkView {
  n: number;
  rect: ScreenRect;
  /** Screen-reader label, e.g. "button Seven". */
  label: string;
}

export interface FileHit {
  index: number;
  name: string;
  path: string;
  modified: string;
  size_kb: number;
  is_dir: boolean;
}

export interface RoutineRow {
  name: string;
  version: number;
  steps_json: string;
  active: boolean;
  updated_at: string;
}

export interface JobRow {
  id: string;
  kind: string;
  title: string;
  state: string;
  last_signal: string | null;
  started_at: string;
  ended_at: string | null;
}

export interface Catalog {
  apps: { id: string; name: string; installed: boolean; browser: boolean; discovered?: boolean; sensitive?: boolean }[];
  connectors: string[];
}

export interface Outcome {
  task_id: string | null;
  state: TaskState | null;
  label: StatusLabel | null;
  kind: ReplyKind;
  reply: string;
  intent: Intent;
  ack_ms: number | null;
  duration_ms: number;
}

export interface Grant {
  id: string;
  scope_kind: "app" | "folder" | "site" | "connector";
  scope_value: string;
  expires_at: string | null;
}

export interface TaskRow {
  id: string;
  state: TaskState;
  revision: number;
  summary: string;
  source: Source;
  started_at: string;
  ended_at: string | null;
  result_text: string | null;
}

export interface StepRow {
  id: string;
  ordinal: number;
  revision: number;
  tool: string;
  status: string;
  error_code: string | null;
  evidence: string | null;
}

export interface ToolSpecView {
  name: string;
  version: string;
  risk: "act_within_grant" | "review_locally" | "hand_back";
  timeout_ms: number;
  effects: string[];
  evidence: string;
  rollback: string | null;
  adapter_available: boolean;
}

export interface SpeechStatus {
  available: boolean;
  engine: string | null;
  reason: string | null;
  languages: string[];
  /** "pending" until the model has loaded and decoded once, then "ready". */
  warm_up?: string | null;
  /** e.g. "cuda/float16" or "cpu/int8". */
  device?: string | null;
  warm_ms?: number | null;
  /** Why a present GPU is not used. */
  gpu_fallback?: string | null;
}

export interface AppStatus {
  automation_enabled: boolean;
  stop_shortcut: string;
  stop_shortcut_registered: boolean;
  stop_shortcut_error: string | null;
  paused: boolean;
  speech: SpeechStatus;
  tts_available: boolean;
  dictation: boolean;
  recovery: { interrupted_tasks: number; unknown_intents: number; expired_grants: number; purged_tasks: number };
  parser_version: string;
  registry_version: string;
  db_path: string;
}
