// Typed bridge to the Rust broker. In a plain browser (no Tauri) every call
// rejects: the UI shows "broker not connected" instead of faking results.
import type { AppStatus, BrokerEvent, Grant, Outcome, SpeechStatus, StepRow, TaskRow, ToolSpecView } from "@zeno/contracts";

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

export interface VoiceResult {
  transcript: string;
  detected_language: string;
  language_probability: number;
  outcome: Outcome | null;
}

export const zeno = {
  submit: (text: string, source: "typed" | "voice" = "typed") => call<Outcome>("submit_command", { text, source }),
  voice: (wavBase64: string, language: string) => call<VoiceResult>("voice_command", { wavBase64, language }),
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
