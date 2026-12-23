// @vitest-environment jsdom
// Renders the real app against a fake broker that answers with real-shaped,
// non-empty data. 0.3.0 shipped a Permissions page that crashed the window as
// soon as the app list arrived; nothing rendered the pages with data then.
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";

const now = "2026-12-23T04:00:00Z";
let prefs: Record<string, string> = { setup_done: "on" };
const calls: string[] = [];
let broken: string | null = null;
const media: string[] = [];

const ANSWERS: Record<string, () => unknown> = {
  get_status: () => ({
    automation_enabled: true, stop_shortcut: "Ctrl+Alt+Q", stop_shortcut_registered: true, stop_shortcut_error: null, paused: false,
    speech: { available: true, engine: "faster-whisper", reason: null, languages: ["en", "ta"], warm_up: "ready", device: "cpu/int8", warm_ms: 900 },
    tts_available: true, dictation: false, recovery: { interrupted_tasks: 0, unknown_intents: 0, expired_grants: 0, purged_tasks: 0 },
    parser_version: "1.3.0", registry_version: "1", db_path: "C:\\x\\zeno.db",
  }),
  get_preferences: () => prefs,
  list_grants: () => [
    { id: "g1", scope_kind: "app", scope_value: "notepad", expires_at: null },
    { id: "g2", scope_kind: "folder", scope_value: "c:\\work", expires_at: null },
    { id: "g3", scope_kind: "site", scope_value: "example.com", expires_at: null },
    { id: "g4", scope_kind: "connector", scope_value: "audio", expires_at: null },
  ],
  catalog: () => (broken === "catalog" ? { apps: [null], connectors: [] } : {
    apps: [
      { id: "notepad", name: "Notepad", installed: true, browser: false },
      { id: "steam-demo", name: "Found App", installed: true, browser: false, discovered: true },
    ],
    connectors: ["audio", "screen_reading"],
  }),
  everyday_plan: () => ({ enabled: true, apps: ["Notepad"], connectors: ["audio"], folders: [], sensitive_skipped: [], excluded: ["discord"], new_apps: ["Found App"], kept_from_older: ["folder:c:\\work"], chosen: now, digest: "d" }),
  list_plugins: () => [{ id: "focus", name: "Focus time", version: "1.0.0", zeno: ">=0.3.0", description: null, author: null, folder: "focus", enabled: false, healthy: true, errors: [], warnings: [], permissions: [{ scope: "app:notepad", granted: true }], commands: [{ phrases: ["focus time"], steps: ["open notepad"] }], last_run: null, last_result: null }],
  list_tasks: () => [{ id: "t1", state: "succeeded", revision: 1, summary: "Open Notepad", source: "typed", started_at: now, ended_at: now, result_text: "Opened Notepad." }],
  task_steps: () => [],
  list_tools: () => [{ name: "app.open", version: "1", risk: "act_within_grant", timeout_ms: 5000, effects: ["window"], evidence: "window", rollback: null, adapter_available: true }],
  list_routines: () => [{ name: "morning", version: 2, steps_json: '[{"action":"open_app","app":"notepad"},{"action":"volume","set":30,"delta":null,"mute":null}]', active: true, updated_at: now }],
  list_schedules: () => [],
  list_jobs: () => [{ id: "j1", kind: "watcher", title: "Watch Downloads", state: "running", last_signal: null, started_at: now, ended_at: null }],
  list_notifications: () => [{ id: "n1", rule: "reminder", title: "Reminder", body: "tea", source: "you", measured_at: now, queued: false, read: false, created_at: now }],
  list_reminders: () => [{ id: "r1", text: "tea", due_at: now, created_at: now, state: "pending", fired_at: null }],
  get_alerts: () => ({ battery_low: true, battery_threshold: 20, battery_rearm: 25, cpu_high: false, cpu_threshold: 90, memory_high: false, memory_threshold: 90, disk_low: false, disk_free_gb: 10, network_down: false, app_not_responding: false, cooldown_min: 15, quiet_start: null, quiet_end: null, interval_s: 60 }),
  device_status: () => ({ wifi: { adapter: "Wi-Fi", connected: true, ssid: "net", signal: 80, radio_on: true }, bluetooth_on: true, bluetooth_connected: [], network_connected: true, internet: true, power_plan: "Balanced", battery_percent: 80, on_battery: false, charging: true }),
  system_snapshot: () => ({ sample_ms: 1000, cpu: 12, logical_cpus: 16, memory_used_mb: 4000, memory_total_mb: 8000, top_cpu: [{ name: "a.exe", pid: 1, cpu: 3, memory_mb: 50 }], top_memory: [{ name: "a.exe", pid: 1, cpu: 3, memory_mb: 50 }], disks: [{ drive: "C:", free_gb: 100, total_gb: 400 }], gpu: null, battery_percent: 80, on_battery: false, uptime_h: 3 }),
  system_profile: () => ({ hardware: { cpu: "CPU", cores: 8, threads: 16, ram_gb: 8, gpus: [], os: "Windows 11", build: 22631, arch: "x64", battery: true, free_disk_gb: 100 }, recommendation: { speech_model: "small", speech_device: "cpu", gpu_libraries: false, conversation_model: "qwen2.5:3b", notes: [], supported: true }, capabilities: [{ id: "voice", name: "Voice", ok: true, detail: "" }] }),
  db_health: () => ({ path: "C:\\x\\zeno.db", integrity: "ok", schema: 6, user_rows: 4, main_bytes: 1000, wal_bytes: 0, backups: [], open_report: { restored_from: null, moved_aside: [], migrated: null, checkpointed: true } }),
  ai_status: () => ({ providers: [{ id: "ollama", name: "Ollama", cloud: false, default_model: "m" }], keys: {}, sidecar: true }),
  ollama_status: () => ({ running: false, models: [] }),
  local_model_status: () => ({ installed: false, running: false, models: [], recommended: "qwen2.5:3b", recommended_gb: 1.9, busy: false }),
  voice_status: () => ({ tamil_voice: false, reason: null }),
  setup_info: () => ({ engine_provisioned: false, dev_engine: false }),
};

let root: Root;
let host: HTMLElement;
const settle = () => act(async () => { for (let i = 0; i < 12; i++) await new Promise((r) => setTimeout(r, 5)); });
const text = () => host.textContent ?? "";
const press = async (label: string) => {
  const b = [...host.querySelectorAll("button")].find((x) => (x.textContent ?? "").trim() === label || x.getAttribute("aria-label") === label);
  if (!b) throw new Error(`no button "${label}"`);
  await act(async () => b.click());
  await settle();
};

beforeAll(() => {
  let id = 0;
  Object.assign(window, {
    __TAURI_INTERNALS__: {
      metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
      transformCallback: () => ++id,
      unregisterCallback: () => {},
      invoke: async (cmd: string) => {
        calls.push(cmd);
        if (cmd.startsWith("plugin:")) return ++id;
        if (!(cmd in ANSWERS)) throw new Error(`no fake answer for ${cmd}`);
        return ANSWERS[cmd]!();
      },
    },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
    matchMedia: () => ({ matches: false, addEventListener: () => {}, removeEventListener: () => {} }),
    speechSynthesis: { getVoices: () => [], cancel: () => {}, speak: () => {}, addEventListener: () => {}, removeEventListener: () => {} },
    ResizeObserver: class { observe() {} unobserve() {} disconnect() {} },
  });
  Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
  HTMLCanvasElement.prototype.getContext = (() => null) as never;
  Element.prototype.scrollIntoView = () => {};
  HTMLMediaElement.prototype.play = function () {
    media.push(`play ${this.className}`);
    Object.defineProperty(this, "paused", { value: false, configurable: true });
    return Promise.resolve();
  };
  HTMLMediaElement.prototype.pause = function () {
    media.push(`pause ${this.className}`);
  };
});

beforeEach(() => {
  prefs = { setup_done: "on" };
  broken = null;
  host = document.body.appendChild(document.createElement("div"));
});
afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
});

async function open() {
  const { default: App } = await import("./App");
  root = createRoot(host);
  await act(async () => root.render(<App />));
  await settle();
}

describe("every page renders with real-shaped data", () => {
  it.each([
    ["Task history", "Open Notepad"],
    ["Automations", "morning"],
    ["System", "Integrity ok"],
    ["Permissions", "Volume"],
  ])("%s", async (page, shows) => {
    await open();
    await press(page);
    expect(text()).not.toContain("couldn't be shown");
    expect(text()).toContain(shows);
  });

  it("Settings", async () => {
    await open();
    await press("Settings");
    expect(text()).not.toContain("couldn't be shown");
    expect(calls).toContain("ai_status");
  });

  it("Settings shows what was remembered by voice since the start", async () => {
    await open();
    prefs = { setup_done: "on", about_me: '["I prefer short answers"]' };
    await press("Settings");
    expect(text()).toContain("I prefer short answers");
  });

  it("setup walks through every step without granting anything", async () => {
    prefs = {};
    await open();
    calls.length = 0;
    for (let i = 0; i < 4; i++) await press("Next");
    expect(text()).not.toContain("couldn't be shown");
    expect(calls).not.toContain("set_grant");
    expect(calls).not.toContain("set_everyday_controls");
  });

  it("the chest core turns on the Assistant page in every state, muted and looping", async () => {
    await open();
    const core = () => host.querySelector<HTMLVideoElement>(".zeno-ivory__rotor");
    expect(core()).toMatchObject({ muted: true, loop: true });
    expect(core()!.dataset.playing).toBe("true");
    expect(host.querySelector("h1")!.textContent).toBe("Ready");
    await press("System");
    expect(core()).toBeNull();
    await press("Assistant");
    expect(core()!.dataset.playing).toBe("true");
  });

  it("reduced motion shows the still robot", async () => {
    prefs = { setup_done: "on", reduced_motion: "on" };
    await open();
    expect(host.querySelector<HTMLElement>(".zeno-ivory__rotor")!.dataset.playing).toBeUndefined();
    expect(media.at(-1)).toContain("pause");
  });

  it("a page that fails leaves the rest of the window usable", async () => {
    const quiet = vi.spyOn(console, "error").mockImplementation(() => {});
    broken = "catalog";
    await open();
    await press("Permissions");
    expect(text()).toContain("Permissions couldn't be shown");
    await press("Assistant");
    expect(text()).toContain("Stop everything");
    quiet.mockRestore();
  });
});
