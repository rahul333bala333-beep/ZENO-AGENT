// UI state reducer driven by broker events. Conversation state lives in
// memory only and is cleared on "Forget this session".
import type { BrokerEvent, PlanStep, ReplyKind, StatusLabel, StepResult, TaskState } from "@zeno/contracts";

/** armed = hands-free, waiting for "Hey Zeno" (stream open, nothing kept). */
export type MicState = "off" | "armed" | "listening" | "transcribing" | "denied" | "unavailable";

/** Visual state of the robot assistant (Phase 4). */
export type RobotState = "idle" | "listening" | "thinking" | "executing" | "speaking";

export interface ActiveTask {
  id: string;
  state: TaskState;
  label: StatusLabel;
  plan: PlanStep[];
  steps: Record<number, StepResult & { tool: string }>;
  target: { app: string; document: string } | null;
  finishedAt: number | null;
}

export interface LogEntry {
  id: number;
  role: "user" | "zeno";
  text: string;
  kind?: ReplyKind;
  source?: "typed" | "voice";
  at: number;
}

export interface UiState {
  task: ActiveTask | null;
  paused: boolean;
  automationEnabled: boolean;
  automationReason: string | null;
  mic: MicState;
  speaking: boolean;
  dictation: { active: boolean; document: string | null };
  log: LogEntry[];
  lastStop: { committed: string[]; cancelled: number; us: number } | null;
}

export const initialState: UiState = {
  task: null,
  paused: false,
  automationEnabled: true,
  automationReason: null,
  mic: "off",
  speaking: false,
  dictation: { active: false, document: null },
  log: [],
  lastStop: null,
};

export type Action =
  | { type: "broker"; event: BrokerEvent; now: number }
  | { type: "user"; text: string; source: "typed" | "voice"; now: number }
  | { type: "mic"; mic: MicState }
  | { type: "speaking"; speaking: boolean }
  | { type: "local_reply"; text: string; kind: ReplyKind; now: number }
  | { type: "forget" };

let seq = 0;
const MAX_LOG = 60;

function pushLog(log: LogEntry[], e: Omit<LogEntry, "id">): LogEntry[] {
  const next = [...log, { ...e, id: ++seq }];
  return next.length > MAX_LOG ? next.slice(next.length - MAX_LOG) : next;
}

const TERMINAL: TaskState[] = ["succeeded", "partial", "unverified", "failed", "interrupted", "cancelled"];

export function reduce(s: UiState, a: Action): UiState {
  switch (a.type) {
    case "user":
      return { ...s, log: pushLog(s.log, { role: "user", text: a.text, source: a.source, at: a.now }) };
    case "mic":
      return { ...s, mic: a.mic };
    case "speaking":
      return { ...s, speaking: a.speaking };
    case "local_reply":
      return { ...s, log: pushLog(s.log, { role: "zeno", text: a.text, kind: a.kind, at: a.now }) };
    case "forget":
      return { ...s, log: [], task: null, lastStop: null };
    case "broker": {
      const e = a.event;
      switch (e.type) {
        case "task_state": {
          const base: ActiveTask =
            s.task && s.task.id === e.task_id
              ? s.task
              : { id: e.task_id, state: e.state, label: e.label, plan: [], steps: {}, target: null, finishedAt: null };
          return {
            ...s,
            task: { ...base, state: e.state, label: e.label, finishedAt: TERMINAL.includes(e.state) ? a.now : null },
          };
        }
        case "plan":
          if (!s.task || s.task.id !== e.task_id) return s;
          return { ...s, task: { ...s.task, plan: e.steps } };
        case "step":
          if (!s.task || s.task.id !== e.task_id) return s;
          return { ...s, task: { ...s.task, steps: { ...s.task.steps, [e.ordinal]: { ...e.result, tool: e.tool } } } };
        case "target":
          if (!s.task || s.task.id !== e.task_id) return s;
          return { ...s, task: { ...s.task, target: { app: e.app, document: e.document } } };
        case "reply":
          return { ...s, log: pushLog(s.log, { role: "zeno", text: e.text, kind: e.kind, at: a.now }) };
        case "paused":
          return { ...s, paused: e.paused };
        case "stopped":
          return {
            ...s,
            paused: false,
            mic: s.mic === "listening" || s.mic === "transcribing" || s.mic === "armed" ? "off" : s.mic,
            lastStop: { committed: e.committed, cancelled: e.cancelled_tasks, us: e.broker_cancel_us },
          };
        case "automation_enabled":
          return { ...s, automationEnabled: e.enabled, automationReason: e.reason };
        case "quiet":
          return { ...s, speaking: false };
        case "dictation":
          return { ...s, dictation: { active: e.active, document: e.document } };
      }
      return s;
    }
  }
}

/** The single status word shown in the Assistant view. */
export function statusLabel(s: UiState, now: number): StatusLabel {
  if (s.mic === "listening") return "Listening";
  if (s.mic === "transcribing") return "Planning";
  if (s.task) {
    const terminal = TERMINAL.includes(s.task.state);
    if (!terminal) return s.paused ? "Paused" : s.task.label;
    if (s.task.finishedAt && now - s.task.finishedAt < 8000) return s.task.label;
  }
  if (s.paused) return "Paused";
  return "Idle";
}

/** "On device" is shown only while local processing is happening. */
export function onDevice(label: StatusLabel): boolean {
  return ["Listening", "Planning", "Acting", "Waiting", "Verifying"].includes(label);
}

/** Idle, Listening, Thinking, Executing or Speaking, for the robot. */
export function robotState(s: UiState): RobotState {
  if (s.speaking) return "speaking";
  if (s.mic === "listening") return "listening";
  if (s.task && !TERMINAL.includes(s.task.state)) {
    return s.task.state === "planning" || s.task.state === "queued" || s.task.state === "clarifying" ? "thinking" : "executing";
  }
  if (s.mic === "transcribing") return "thinking";
  return "idle";
}

export function isBusy(s: UiState): boolean {
  return !!s.task && !TERMINAL.includes(s.task.state);
}
