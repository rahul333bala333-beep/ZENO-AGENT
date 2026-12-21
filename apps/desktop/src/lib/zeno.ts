// Typed bridge to the Rust broker. In a plain browser (no Tauri) every call
// rejects: the UI shows "broker not connected" instead of faking results.
import type { AppStatus, BrokerEvent, Catalog, FileHit, Grant, JobRow, Outcome, RoutineRow, SpeechStatus, StepRow, TaskRow, ToolSpecView } from "@zeno/contracts";

export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!inTauri) throw new Error("ZENO broker not connected. Run the desktop app (npm run dev).");
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(cmd, args);
}

export interface StopReport {
  cancelled_tasks: number;
  approvals_invalidated: number;
  broker_cancel_us: number;
  committed: string[];
}

export interface VoiceTimings {
  decode_ms: number;
  queued_ms: number;
  round_trip_ms: number;
  audio_ms: number;
  device: string;
  no_speech_prob: number;
  avg_logprob: number;
  /** Engine quality gate: "no speech" / "unclear" segments never run. */
  rejected: string | null;
}

export interface VoiceResult {
  transcript: string;
  detected_language: string;
  language_probability: number;
  woke: boolean | null;
  ignored: string | null;
  outcome: Outcome | null;
  timings: VoiceTimings;
}

export const zeno = {
  submit: (text: string, source: "typed" | "voice" = "typed") => call<Outcome>("submit_command", { text, source }),
  voice: (
    wavBase64: string,
    language: string,
    mode: "command" | "wake" | "dictation",
    speaking: string | null,
    allowBareControls: boolean,
    prefetchId: string | null = null,
  ) => call<VoiceResult>("voice_command", { wavBase64, language, mode, speaking, allowBareControls, prefetchId }),
  keepWarm: () => call<void>("voice_keep_warm"),
  prefetch: (wavBase64: string, language: string, mode: string) => call<string>("voice_prefetch", { wavBase64, language, mode }),
  endDictation: () => call<Outcome>("end_dictation"),
  dictateTyped: (text: string) => call<Outcome>("dictate_typed", { text }),
  stopAll: () => call<StopReport>("stop_all"),
  pause: () => call<void>("pause"),
  resume: () => call<void>("resume"),
  status: () => call<AppStatus>("get_status"),
  tasks: (limit = 100) => call<TaskRow[]>("list_tasks", { limit }),
  steps: (taskId: string) => call<StepRow[]>("task_steps", { taskId }),
  clearHistory: () => call<number>("clear_history"),
  grants: () => call<Grant[]>("list_grants"),
  setGrant: (scopeKind: string, scopeValue: string, allow: boolean) => call<void>("set_grant", { scopeKind, scopeValue, allow }),
  tools: () => call<ToolSpecView[]>("list_tools"),
  prefs: () => call<Record<string, string>>("get_preferences"),
  setPref: (key: string, value: string) => call<void>("set_preference", { key, value }),
  exportMemory: () => call<unknown>("export_memory"),
  setStopShortcut: (accel: string) => call<void>("set_stop_shortcut", { accel }),
  resolveReview: (reviewId: string, approve: boolean) => call<void>("resolve_review", { reviewId, approve }),
  routines: () => call<RoutineRow[]>("list_routines"),
  deleteRoutine: (name: string) => call<boolean>("delete_routine", { name }),
  setRoutineActive: (name: string, active: boolean) => call<boolean>("set_routine_active", { name, active }),
  jobs: () => call<JobRow[]>("list_jobs"),
  fileResults: () => call<FileHit[]>("file_results"),
  catalog: () => call<Catalog>("catalog"),
  overlay: (show: boolean) => call<void>("overlay_visible", { show }),
  showMain: () => call<void>("show_main_window"),
};

export async function onBrokerEvent(cb: (e: BrokerEvent) => void): Promise<() => void> {
  if (!inTauri) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  return listen<BrokerEvent>("zeno://event", (e) => cb(e.payload));
}

export async function onSpeechStatus(cb: (s: SpeechStatus) => void): Promise<() => void> {
  if (!inTauri) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  return listen<SpeechStatus>("zeno://speech", (e) => cb(e.payload));
}

export async function onHeard(cb: (h: { text: string; mode: string; decode_ms: number; round_trip_ms: number }) => void): Promise<() => void> {
  if (!inTauri) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  return listen<{ text: string; mode: string; decode_ms: number; round_trip_ms: number }>("zeno://heard", (e) => cb(e.payload));
}

export async function onNavigate(cb: (view: string) => void): Promise<() => void> {
  if (!inTauri) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  return listen<string>("zeno://navigate", (e) => cb(e.payload));
}

export async function windowAction(a: "minimize" | "maximize" | "close") {
  if (!inTauri) return;
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  const w = getCurrentWindow();
  if (a === "minimize") await w.minimize();
  else if (a === "maximize") await w.toggleMaximize();
  else await w.close();
}

/** Compact status the main window shares with the overlay window. */
export interface OverlayState {
  label: string;
  robot: string;
  step: string | null;
  app: string | null;
  paused: boolean;
  busy: boolean;
  review: string | null;
  listening: boolean;
}

export async function emitOverlayState(s: OverlayState) {
  if (!inTauri) return;
  const { emitTo } = await import("@tauri-apps/api/event");
  await emitTo("overlay", "zeno://overlay-state", s);
}

export async function onOverlayState(cb: (s: OverlayState) => void): Promise<() => void> {
  if (!inTauri) return () => {};
  const { getCurrentWebviewWindow } = await import("@tauri-apps/api/webviewWindow");
  return getCurrentWebviewWindow().listen<OverlayState>("zeno://overlay-state", (e) => cb(e.payload));
}
