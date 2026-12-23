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

export interface NotificationRow {
  id: string;
  rule: string;
  title: string;
  body: string;
  source: string;
  measured_at: string;
  queued: boolean;
  read: boolean;
  created_at: string;
}

export interface ReminderRow {
  id: string;
  text: string;
  due_at: string;
  created_at: string;
  state: "pending" | "fired" | "cancelled" | "missed";
  fired_at: string | null;
}

export interface AlertConfig {
  battery_low: boolean;
  battery_threshold: number;
  battery_rearm: number;
  cpu_high: boolean;
  cpu_threshold: number;
  memory_high: boolean;
  memory_threshold: number;
  disk_low: boolean;
  disk_free_gb: number;
  network_down: boolean;
  app_not_responding: boolean;
  cooldown_min: number;
  quiet_start: number | null;
  quiet_end: number | null;
  interval_s: number;
}

export interface WifiState {
  adapter: string;
  connected: boolean;
  ssid: string | null;
  signal: number | null;
  radio_on: boolean | null;
}

export interface DeviceStatus {
  wifi: WifiState | null;
  bluetooth_on: boolean | null;
  bluetooth_connected: string[];
  network_connected: boolean | null;
  internet: boolean | null;
  power_plan: string | null;
  battery_percent: number | null;
  on_battery: boolean | null;
  charging: boolean | null;
}

export interface ProcUse {
  name: string;
  pid: number;
  cpu: number;
  memory_mb: number;
}

export interface SystemSnapshot {
  sample_ms: number;
  cpu: number;
  logical_cpus: number;
  memory_used_mb: number;
  memory_total_mb: number;
  top_cpu: ProcUse[];
  top_memory: ProcUse[];
  disks: { drive: string; free_gb: number; total_gb: number }[];
  gpu: { name: string; utilization: number; memory_used_mb: number; memory_total_mb: number; temperature_c: number | null } | null;
  battery_percent: number | null;
  on_battery: boolean | null;
  uptime_h: number;
}

export interface RoutinePreviewStep {
  line: string;
  summary?: string;
  tool?: string;
  granted?: boolean | null;
  review?: boolean;
  error?: string;
}

export interface RoutinePreview {
  ok: boolean;
  steps: RoutinePreviewStep[];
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
  warmConversation: () => call<void>("warm_conversation"),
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
  notifications: (limit = 100) => call<NotificationRow[]>("list_notifications", { limit }),
  markNotificationsRead: () => call<number>("mark_notifications_read"),
  clearNotifications: () => call<number>("clear_notifications"),
  alerts: () => call<AlertConfig>("get_alerts"),
  setAlerts: (config: AlertConfig) => call<AlertConfig>("set_alerts", { config }),
  reminders: (pendingOnly = false) => call<ReminderRow[]>("list_reminders", { pendingOnly }),
  createReminder: (text: string, due: string) => call<ReminderRow>("create_reminder", { text, due }),
  cancelReminder: (id: string) => call<boolean>("cancel_reminder", { id }),
  devices: () => call<DeviceStatus>("device_status"),
  snapshot: (sampleMs = 1000) => call<SystemSnapshot>("system_snapshot", { sampleMs }),
  forgetPreference: (key: string) => call<boolean>("forget_preference", { key }),
  previewRoutine: (lines: string[]) => call<RoutinePreview>("preview_routine", { lines }),
  saveRoutine: (name: string, lines: string[]) => call<number>("save_routine_editor", { name, lines }),
  routineVersions: (name: string) => call<{ name: string; version: number; steps_json: string; saved_at: string }[]>("routine_versions", { name }),
  rollbackRoutine: (name: string, version: number) => call<number>("rollback_routine", { name, version }),
  clearMemory: () => call<number>("clear_memory"),
  aiStatus: () => call<{ providers: { id: string; name: string; cloud: boolean; default_model: string }[]; keys: Record<string, boolean>; sidecar: boolean }>("ai_status"),
  setAiKey: (provider: string, key: string) => call<void>("set_ai_key", { provider, key }),
  deleteAiKey: (provider: string) => call<boolean>("delete_ai_key", { provider }),
  dbHealth: () => call<DbHealth>("db_health"),
  refreshApps: () => call<number>("refresh_apps"),
  plugins: () => call<PluginView[]>("list_plugins"),
  reloadPlugins: () => call<number>("reload_plugins"),
  setPluginEnabled: (id: string, on: boolean) => call<void>("set_plugin_enabled", { id, on }),
  openPluginsFolder: () => call<string>("open_plugins_folder"),
  schedules: () => call<ScheduleView[]>("list_schedules"),
  systemProfile: () => call<SystemProfile>("system_profile"),
  speakClip: (text: string, speed: number) => call<string>("speak_clip", { text, speed }),
  voiceStatus: () => call<{ tamil_voice: boolean; reason?: string | null }>("voice_status"),
  setupTamilVoice: () => call<void>("setup_tamil_voice"),
  localModelStatus: () => call<LocalModelStatus>("local_model_status"),
  setupLocalModel: (model: string) => call<void>("setup_local_model", { model }),
  cancelLocalModel: () => call<void>("cancel_local_model"),
  ollamaStatus: () => call<{ running: boolean; models: string[]; error?: string }>("ollama_status"),
  everydayPlan: () => call<EverydayReport>("everyday_plan"),
  setEverydayControls: (on: boolean, digest?: string, place?: string) => call<EverydayReport>("set_everyday_controls", { on, digest, place }),
  overlayDrag: () => call<[string, number, number] | null>("overlay_drag"),
  overlaySize: (mode: "mini" | "normal" | "expanded") => call<void>("overlay_size", { mode }),
  overlayResetPosition: () => call<void>("overlay_reset_position"),
  overlayMic: () => call<void>("overlay_mic"),
  dbBackupNow: () => call<DbBackup>("db_backup_now"),
};

export interface LocalModelStatus {
  installed: boolean;
  running: boolean;
  models: string[];
  recommended: string | null;
  recommended_gb: number | null;
  busy: boolean;
}

export interface SystemProfile {
  hardware: { cpu: string; cores: number; threads: number; ram_gb: number; gpus: { name: string; vendor: string; vram_gb: number | null }[]; os: string; build: number; arch: string; battery: boolean; free_disk_gb: number };
  recommendation: { speech_model: string; speech_device: string; gpu_libraries: boolean; conversation_model: string | null; notes: string[]; supported: boolean };
  capabilities: { id: string; name: string; ok: boolean; detail: string }[];
}

export interface PluginView {
  id: string;
  name: string;
  version: string;
  zeno: string;
  description: string | null;
  author: string | null;
  folder: string;
  enabled: boolean;
  healthy: boolean;
  errors: string[];
  warnings: string[];
  permissions: { scope: string; granted: boolean }[];
  commands: { phrases: string[]; steps: string[] }[];
  last_run: string | null;
  last_result: string | null;
}

export interface ScheduleView {
  id: string;
  routine: string;
  rule_json: string;
  next_run: string | null;
  last_run: string | null;
  last_result: string | null;
  active: boolean;
}

export interface EverydayReport {
  enabled: boolean;
  apps: string[];
  connectors: string[];
  folders: string[];
  sensitive_skipped: string[];
  excluded: string[];
  /** Found since the preset was turned on; not allowed until the owner adds them. */
  new_apps: string[];
  /** Grants an older preset made that today's doesn't cover. */
  kept_from_older: string[];
  chosen: string | null;
  digest: string;
}

export interface DbBackup {
  path: string;
  schema: number;
  user_rows: number;
  ok: boolean;
  modified_unix: number;
}

export interface DbHealth {
  path: string;
  integrity: string;
  schema: number;
  user_rows: number;
  main_bytes: number;
  wal_bytes: number;
  backups: DbBackup[];
  open_report: { damaged?: string | null; restored_from: string | null; moved_aside: string[]; migrated: [number, number] | null; checkpointed: boolean };
}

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

export async function onOverlayMic(cb: () => void): Promise<() => void> {
  if (!inTauri) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  return listen("zeno://overlay-mic", () => cb());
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
  /** The plan with what is done, and the last reply (expanded panel). */
  steps?: { text: string; status: string | null }[];
  reply?: string | null;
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
