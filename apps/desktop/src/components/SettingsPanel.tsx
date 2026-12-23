import { modelName } from "@/lib/models";
import { X } from "lucide-react";
import { useEffect, useState } from "react";
import { Badge, Button, Switch } from "@/components/ui/primitives";
import { inTauri, zeno, type LocalModelStatus } from "@/lib/zeno";
import { localVoices } from "@/lib/speech";

export interface Prefs {
  reply_style: "concise" | "conversational" | "silent";
  preferred_name: string;
  language: "auto" | "en" | "ta";
  reduced_motion: "on" | "off";
  theme: "dark" | "light";
  stop_shortcut: string;
  hands_free: "on" | "off";
  followups_enabled: "on" | "off";
  end_of_speech_ms: string;
  vocabulary: string;
  voice_name: string;
  overlay: "on" | "off" | "always";
  project_aliases: string;
  browser: string;
  search_site: string;
  response_speed: string;
  voice_volume: string;
  memory_enabled: "on" | "off";
  ai_provider: string;
  ai_model: string;
  calendar_file?: string;
  meeting_alerts?: string;
  email_host?: string;
  email_port?: string;
  email_user?: string;
  ai_endpoint: string;
  ai_cloud_consent: "ask" | "always";
  microphone: string;
  setup_done: string;
  launch_on_startup: string;
}

export const DEFAULT_PREFS: Prefs = {
  reply_style: "concise",
  preferred_name: "",
  language: "auto",
  reduced_motion: "off",
  theme: "dark",
  stop_shortcut: "Ctrl+Alt+Q",
  hands_free: "off",
  followups_enabled: "on",
  end_of_speech_ms: "650",
  vocabulary: "",
  voice_name: "",
  overlay: "on",
  project_aliases: "{}",
  browser: "edge",
  search_site: "duckduckgo.com",
  response_speed: "1.05",
  voice_volume: "1",
  memory_enabled: "on",
  ai_provider: "none",
  ai_model: "",
  ai_endpoint: "http://127.0.0.1:11434",
  ai_cloud_consent: "ask",
  microphone: "",
  setup_done: "",
  launch_on_startup: "off",
};

type SetPref = <K extends keyof Prefs>(k: K, v: Prefs[K]) => Promise<void>;

interface AiStatus {
  providers: { id: string; name: string; cloud: boolean; default_model: string }[];
  keys: Record<string, boolean>;
  sidecar: boolean;
}

function Connectors({ prefs, set }: { prefs: Prefs; set: SetPref }) {
  const [keys, setKeys] = useState<Record<string, boolean>>({});
  const [cal, setCal] = useState("");
  const [pass, setPass] = useState("");
  const [msg, setMsg] = useState<string | null>(null);
  const load = () => zeno.aiStatus().then((s) => setKeys(s.keys)).catch(() => {});
  useEffect(() => {
    void load();
  }, []);
  const save = async (name: string, value: string, done: () => void) => {
    try {
      await zeno.setAiKey(name, value.trim());
      done();
      setMsg("Saved in Windows Credential Manager. ZENO never shows it again.");
      await load();
    } catch (e) {
      setMsg(String(e));
    }
  };
  const input = "h-9 w-full rounded-lg border border-line-strong bg-bg px-2 text-xs";
  return (
    <fieldset className="mb-5 rounded-xl border border-line p-3">
      <legend className="px-1 text-sm font-semibold">Connectors (optional, read-only)</legend>
      <p className="mb-2 text-xs text-muted">
        ZENO reads your calendar and email only after you connect them here and allow “calendar” / “email” in Permissions. It never changes your
        calendar, never marks mail as read, and never sends: replies go to your mail app as drafts.
      </p>
      <div className="mb-1 flex items-center gap-2 text-sm font-semibold">
        Calendar {keys.calendar_ics ? <Badge tone="ok">Address saved</Badge> : prefs.calendar_file ? <Badge tone="ok">File chosen</Badge> : <Badge tone="warn">Not connected</Badge>}
      </div>
      <div className="mb-1 flex gap-2">
        <input type="password" autoComplete="off" className={input} placeholder="Private iCal address (https://… or webcal://…)" value={cal} onChange={(e) => setCal(e.target.value)} aria-label="Calendar address" />
        <Button size="sm" disabled={!cal.trim()} onClick={() => void save("calendar_ics", cal, () => setCal(""))}>
          Save
        </Button>
      </div>
      <input className={input + " mb-1"} placeholder="…or an .ics file in a granted folder (full path)" value={prefs.calendar_file ?? ""} onChange={(e) => void set("calendar_file", e.target.value.slice(0, 200))} aria-label="Calendar file" />
      <label className="mb-3 flex items-center gap-2 text-xs">
        <input type="checkbox" checked={prefs.meeting_alerts === "on"} onChange={(e) => void set("meeting_alerts", e.target.checked ? "on" : "off")} /> Tell me 10 minutes before each event
      </label>
      <div className="mb-1 flex items-center gap-2 text-sm font-semibold">
        Email (IMAP) {keys.email_imap && prefs.email_host ? <Badge tone="ok">Connected</Badge> : <Badge tone="warn">Not connected</Badge>}
      </div>
      <div className="mb-1 grid grid-cols-3 gap-2">
        <input className={input + " col-span-2"} placeholder="IMAP server, e.g. imap.gmail.com" value={prefs.email_host ?? ""} onChange={(e) => void set("email_host", e.target.value.trim().slice(0, 120))} aria-label="IMAP server" />
        <input className={input} placeholder="993" value={prefs.email_port ?? ""} onChange={(e) => void set("email_port", e.target.value.replace(/\D/g, "").slice(0, 5))} aria-label="IMAP port" />
      </div>
      <input className={input + " mb-1"} placeholder="Email address" value={prefs.email_user ?? ""} onChange={(e) => void set("email_user", e.target.value.trim().slice(0, 120))} aria-label="Email address" />
      <div className="mb-1 flex gap-2">
        <input type="password" autoComplete="off" className={input} placeholder="App password (not your main password)" value={pass} onChange={(e) => setPass(e.target.value)} aria-label="App password" />
        <Button size="sm" disabled={!pass.trim()} onClick={() => void save("email_imap", pass, () => setPass(""))}>
          Save
        </Button>
      </div>
      {msg && <p className="mt-1 text-xs">{msg}</p>}
    </fieldset>
  );
}

/** Set up Ollama and a model that fits this PC, with visible size and progress. */
function LocalModel({ prefs, set }: { prefs: Prefs; set: SetPref }) {
  const [st, setSt] = useState<LocalModelStatus | null>(null);
  const [progress, setProgress] = useState<{ line: string; percent?: number | null } | null>(null);
  const [msg, setMsg] = useState<string | null>(null);
  const load = () => zeno.localModelStatus().then(setSt).catch(() => setSt(null));
  useEffect(() => {
    void load();
    if (!inTauri) return;
    let un: (() => void) | undefined;
    void import("@tauri-apps/api/event").then(({ listen }) =>
      listen<{ line?: string; percent?: number | null; done?: boolean; ok?: boolean; error?: string; model?: string }>("zeno://model", (e) => {
        if (!e.payload.done) return setProgress({ line: e.payload.line ?? "", percent: e.payload.percent });
        setProgress(null);
        setMsg(e.payload.ok ? "Ready. Ask me anything." : (e.payload.error ?? "It didn't finish."));
        if (e.payload.ok && e.payload.model) {
          void set("ai_provider", "ollama");
          void set("ai_model", e.payload.model);
        }
        void load();
      }).then((f) => (un = f)),
    );
    return () => un?.();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  if (!st) return null;
  const model = prefs.ai_model && prefs.ai_provider === "ollama" ? prefs.ai_model : (st.recommended ?? "");
  const have = st.models.some((m) => m === model || m === `${model}:latest`);
  const start = async () => {
    setMsg(null);
    setProgress({ line: "Starting" });
    try {
      await zeno.setupLocalModel(model);
    } catch (e) {
      setProgress(null);
      setMsg(String(e));
    }
  };
  return (
    <div className="mb-2 rounded-lg border border-line p-2 text-xs">
      <div className="font-semibold">On this PC (private, works offline)</div>
      {have && prefs.ai_provider === "ollama" ? (
        <p className="text-muted">Using {modelName(model)}. Good for talking and explaining; a model this small can be wrong about facts.</p>
      ) : model ? (
        <p className="text-muted">
          {modelName(model)}
          {st.recommended_gb && model === st.recommended ? `, about ${(st.recommended_gb + (st.installed ? 0 : 0.04)).toFixed(1)} GB to download` : ""}. Nothing you say leaves this PC.
        </p>
      ) : (
        <p className="text-muted">This PC has too little memory for a local model.</p>
      )}
      {progress && (
        <div className="mt-2" aria-live="polite">
          <div className="h-2 overflow-hidden rounded-full bg-surface-2" role="progressbar" aria-valuenow={progress.percent ?? undefined} aria-valuemin={0} aria-valuemax={100} aria-label="Model setup">
            <div className="h-full bg-gold" style={{ width: `${progress.percent ?? 3}%` }} />
          </div>
          <div className="mt-1 text-muted">{progress.line}</div>
        </div>
      )}
      <div className="mt-2 flex gap-2">
        {progress ? (
          <Button size="sm" onClick={() => void zeno.cancelLocalModel()}>
            Pause
          </Button>
        ) : (
          model && !(have && prefs.ai_provider === "ollama") && (
            <Button size="sm" variant="gold" onClick={() => void start()}>
              {have ? "Use it" : "Set up"}
            </Button>
          )
        )}
      </div>
      {msg && <p className="mt-1">{msg}</p>}
    </div>
  );
}

/** ZENO's own Tamil voice (Windows has none unless its language pack is installed). */
function TamilVoice() {
  const [has, setHas] = useState<boolean | null>(null);
  const [msg, setMsg] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const load = () => zeno.voiceStatus().then((v) => setHas(!!v?.tamil_voice)).catch(() => setHas(null));
  useEffect(() => {
    void load();
  }, []);
  if (has === null || localVoices().some((v) => v.lang.toLowerCase().startsWith("ta"))) return null;
  return (
    <div className="mt-3 flex items-center justify-between gap-3">
      <span className="text-sm">
        Tamil voice
        <span className="block text-xs text-muted">
          {has ? "Installed. Tamil and Tanglish replies are spoken on this PC." : "Not installed: Tamil replies are shown as text. About 100 MB to download, then it works offline."}
        </span>
        {msg && <span className="block text-xs">{msg}</span>}
      </span>
      {!has && (
        <Button
          size="sm"
          disabled={busy}
          onClick={async () => {
            setBusy(true);
            setMsg("Downloading…");
            try {
              await zeno.setupTamilVoice();
              setMsg("Ready.");
              setHas(true);
            } catch (e) {
              setMsg(String(e));
            }
            setBusy(false);
          }}
        >
          Add
        </Button>
      )}
    </div>
  );
}

function AiProvider({ prefs, set }: { prefs: Prefs; set: SetPref }) {
  const [st, setSt] = useState<AiStatus | null>(null);
  const [key, setKey] = useState("");
  const [msg, setMsg] = useState<string | null>(null);
  const [ollama, setOllama] = useState<{ running: boolean; models: string[]; error?: string } | null>(null);
  const load = () => zeno.aiStatus().then(setSt).catch((e) => setMsg(String(e)));
  useEffect(() => {
    void load();
    zeno.ollamaStatus().then(setOllama).catch(() => setOllama(null));
  }, []);
  const p = st?.providers.find((x) => x.id === prefs.ai_provider);
  return (
    <fieldset className="mb-5 rounded-xl border border-line p-3">
      <legend className="px-1 text-sm font-semibold">Conversation model (optional)</legend>
      <p className="mb-2 text-xs text-muted">
        Answers questions and chats in English, Tamil or Tanglish, with replies streamed as they're written. Windows commands always work offline
        without it. A model never acts by itself: it can only suggest ZENO commands, which are then checked like spoken ones; text you want typed
        must be in your own words.
      </p>
      <LocalModel prefs={prefs} set={set} />
      <select
        aria-label="AI provider"
        value={prefs.ai_provider}
        onChange={(e) => void set("ai_provider", e.target.value)}
        className="mb-2 h-10 w-full rounded-lg border border-line-strong bg-bg px-2"
      >
        <option value="none">None (local commands only)</option>
        {st?.providers.map((x) => (
          <option key={x.id} value={x.id}>
            {x.name}
          </option>
        ))}
      </select>
      {p && (
        <>
          <label className="mb-1 block text-sm" htmlFor="aimodel">
            Model
          </label>
          <input
            id="aimodel"
            value={prefs.ai_model}
            placeholder={p.default_model}
            onChange={(e) => void set("ai_model", e.target.value.slice(0, 100))}
            className="mb-2 h-9 w-full rounded-lg border border-line-strong bg-bg px-2 font-mono text-xs"
          />
          {!p.cloud ? (
            <>
              <label className="mb-1 block text-sm" htmlFor="aiep">
                Ollama address (this PC only)
              </label>
              <input id="aiep" value={prefs.ai_endpoint} onChange={(e) => void set("ai_endpoint", e.target.value.slice(0, 200))} className="mb-2 h-9 w-full rounded-lg border border-line-strong bg-bg px-2 font-mono text-xs" />
              <p className="text-xs text-muted">
                {ollama?.running
                  ? `Ollama is running with ${ollama.models.length} model(s)${ollama.models.length ? `: ${ollama.models.slice(0, 6).join(", ")}` : ""}.`
                  : "The local model server isn't running yet; ZENO starts it with the first question. Use “Set up” above if there is none."}{" "}
                Requests stay on this PC.
              </p>
              {ollama?.running && ollama.models.length > 0 && !ollama.models.some((m) => m.startsWith(prefs.ai_model || p.default_model)) && (
                <p className="text-xs text-warn">The model “{prefs.ai_model || p.default_model}” isn't installed in Ollama. Choose one of the installed models above.</p>
              )}
            </>
          ) : (
            <>
              <div className="mb-1 flex items-center gap-2 text-sm">
                API key: {st?.keys[p.id] ? <Badge tone="ok">Saved in Windows Credential Manager</Badge> : <Badge tone="warn">Not saved</Badge>}
              </div>
              <div className="mb-2 flex gap-2">
                <input type="password" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)} placeholder="Paste a key" aria-label={`${p.name} API key`} className="h-9 min-w-0 flex-1 rounded-lg border border-line-strong bg-bg px-2 text-xs" />
                <Button
                  size="sm"
                  disabled={!key.trim()}
                  onClick={async () => {
                    try {
                      await zeno.setAiKey(p.id, key.trim());
                      setKey("");
                      setMsg("Key saved. ZENO never shows or exports it.");
                      await load();
                    } catch (e) {
                      setMsg(String(e));
                    }
                  }}
                >
                  Save
                </Button>
                {st?.keys[p.id] && (
                  <Button
                    size="sm"
                    variant="danger"
                    onClick={async () => {
                      await zeno.deleteAiKey(p.id).catch((e) => setMsg(String(e)));
                      await load();
                    }}
                  >
                    Remove
                  </Button>
                )}
              </div>
              <fieldset>
                <legend className="mb-1 text-sm">Before sending a request to {p.name}</legend>
                <label className="mr-4 inline-flex items-center gap-2 text-sm">
                  <input type="radio" name="consent" checked={prefs.ai_cloud_consent !== "always"} onChange={() => void set("ai_cloud_consent", "ask")} /> Show me the text and ask
                </label>
                <label className="inline-flex items-center gap-2 text-sm">
                  <input type="radio" name="consent" checked={prefs.ai_cloud_consent === "always"} onChange={() => void set("ai_cloud_consent", "always")} /> Always allow
                </label>
              </fieldset>
              <p className="mt-1 text-xs text-muted">Only the words of that one request are sent: never screen content, files, clipboard or history. Offline, ZENO never switches to the cloud by itself.</p>
            </>
          )}
          {st && !st.sidecar && <p className="mt-2 text-xs text-warn">The assistant engine isn't running, so the provider can't be reached yet.</p>}
        </>
      )}
      {msg && <p className="mt-2 text-xs">{msg}</p>}
    </fieldset>
  );
}

const MEMORY_LABELS: Record<string, string> = {
  preferred_name: "Preferred name",
  project_aliases: "Project names and folders",
  vocabulary: "Names to recognise",
  voice_name: "Reply voice",
  folder_use: "Folders you open most",
  about_me: "What you asked me to remember",
};

function MemoryPanel({ prefs, onChange }: { prefs: Prefs; onChange: (p: Prefs) => void }) {
  const [msg, setMsg] = useState<string | null>(null);
  const [confirm, setConfirm] = useState(false);
  const entries = Object.entries(MEMORY_LABELS).filter(([k]) => (prefs[k as keyof Prefs] ?? "") !== "" && prefs[k as keyof Prefs] !== "{}");
  const on = prefs.memory_enabled !== "off";
  return (
    <fieldset className="mb-5 rounded-xl border border-line p-3">
      <legend className="px-1 text-sm font-semibold">Memory</legend>
      <div className="mb-2 flex items-center justify-between gap-3">
        <span className="text-sm">
          Remember personal preferences
          <span className="block text-xs text-muted">Turning this off removes them. Follow-up references (“it”, “that”) always last 2 minutes, in memory only.</span>
        </span>
        <Switch
          label="Remember personal preferences"
          checked={on}
          onCheckedChange={async (v) => {
            try {
              await zeno.setPref("memory_enabled", v ? "on" : "off");
              const p = { ...prefs, memory_enabled: v ? "on" : "off" } as Prefs;
              if (!v) Object.keys(MEMORY_LABELS).forEach((k) => ((p as unknown as Record<string, string>)[k] = k === "project_aliases" ? "{}" : ""));
              onChange(p);
            } catch (e) {
              setMsg(String(e));
            }
          }}
        />
      </div>
      <p className="mb-1 text-xs font-semibold text-muted">What ZENO remembers</p>
      <ul className="mb-2 space-y-1 text-sm">
        {entries.length === 0 && <li className="text-muted">Nothing personal.</li>}
        {entries.map(([k, label]) => (
          <li key={k} className="flex items-center gap-2">
            <span className="min-w-0 flex-1 truncate">
              {label}: <span className="text-muted">{String(prefs[k as keyof Prefs]).slice(0, 60)}</span>
            </span>
            <Button
              size="iconSm"
              variant="ghost"
              aria-label={`Forget ${label}`}
              onClick={async () => {
                try {
                  await zeno.forgetPreference(k);
                  onChange({ ...prefs, [k]: k === "project_aliases" ? "{}" : "" });
                } catch (e) {
                  setMsg(String(e));
                }
              }}
            >
              <X className="h-4 w-4" />
            </Button>
          </li>
        ))}
      </ul>
      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          onClick={async () => {
            try {
              const data = await zeno.exportMemory();
              const blob = new Blob([JSON.stringify(data, null, 2)], { type: "application/json" });
              const a = document.createElement("a");
              a.href = URL.createObjectURL(blob);
              a.download = `zeno-memory-${new Date().toISOString().slice(0, 10)}.json`;
              a.click();
              URL.revokeObjectURL(a.href);
              setMsg("Exported (preferences, grants, routines, reminders, alert rules; never keys).");
            } catch (e) {
              setMsg(String(e));
            }
          }}
        >
          Export
        </Button>
        {!confirm ? (
          <Button size="sm" variant="danger" onClick={() => setConfirm(true)}>
            Clear memory…
          </Button>
        ) : (
          <>
            <Button
              size="sm"
              variant="danger"
              onClick={async () => {
                try {
                  const n = await zeno.clearMemory();
                  onChange({ ...prefs, preferred_name: "", project_aliases: "{}", vocabulary: "", voice_name: "" });
                  setMsg(`Cleared personal preferences, notifications and ${n} task record(s). Undo data for those tasks is gone. Grants, routines and reminders stay.`);
                } catch (e) {
                  setMsg(String(e));
                }
                setConfirm(false);
              }}
            >
              Yes, clear it
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setConfirm(false)}>
              Keep
            </Button>
          </>
        )}
      </div>
      {msg && <p className="mt-2 text-xs">{msg}</p>}
    </fieldset>
  );
}

function Projects({ value, onSave }: { value: string; onSave: (json: string) => void }) {
  let map: Record<string, string> = {};
  try {
    map = JSON.parse(value || "{}");
  } catch {
    map = {};
  }
  const [name, setName] = useState("");
  const [folder, setFolder] = useState("");
  return (
    <fieldset className="mb-5 rounded-xl border border-line p-3">
      <legend className="px-1 text-sm font-semibold">Projects</legend>
      <p className="mb-2 text-xs text-muted">
        “Open Stayzy in VS Code”, “run dev in Stayzy”. The folder must also be allowed in Permissions. Names are matched even when
        speech recognition spells them slightly differently.
      </p>
      <ul className="mb-2 space-y-1 text-sm">
        {Object.entries(map).map(([n, f]) => (
          <li key={n} className="flex items-center gap-2">
            <span className="font-semibold">{n}</span>
            <span className="min-w-0 flex-1 truncate font-mono text-xs text-muted">{f}</span>
            <button
              className="text-muted hover:text-text"
              aria-label={`Remove project ${n}`}
              onClick={() => {
                const next = { ...map };
                delete next[n];
                onSave(JSON.stringify(next));
              }}
            >
              ×
            </button>
          </li>
        ))}
      </ul>
      <div className="flex gap-2">
        <input value={name} onChange={(e) => setName(e.target.value)} placeholder="Name" aria-label="Project name" className="h-9 w-28 rounded-lg border border-line-strong bg-bg px-2 text-sm" />
        <input value={folder} onChange={(e) => setFolder(e.target.value)} placeholder="D:\projects\stayzy" aria-label="Project folder" className="h-9 min-w-0 flex-1 rounded-lg border border-line-strong bg-bg px-2 font-mono text-xs" />
        <Button
          size="sm"
          onClick={() => {
            if (!name.trim() || !folder.trim()) return;
            onSave(JSON.stringify({ ...map, [name.trim()]: folder.trim() }));
            setName("");
            setFolder("");
          }}
        >
          Add
        </Button>
      </div>
    </fieldset>
  );
}

function MicrophonePicker({ value, onPick }: { value: string; onPick: (id: string) => void }) {
  const [mics, setMics] = useState<MediaDeviceInfo[]>([]);
  useEffect(() => {
    const load = () =>
      navigator.mediaDevices
        ?.enumerateDevices()
        .then((d) => setMics(d.filter((x) => x.kind === "audioinput")))
        .catch(() => setMics([]));
    void load();
    navigator.mediaDevices?.addEventListener("devicechange", load);
    return () => navigator.mediaDevices?.removeEventListener("devicechange", load);
  }, []);
  return (
    <>
      <label className="mb-1 block text-sm" htmlFor="micsel">
        Microphone
      </label>
      <select id="micsel" value={value} onChange={(e) => onPick(e.target.value)} className="mb-3 h-10 w-full rounded-lg border border-line-strong bg-bg px-2">
        <option value="">Windows default</option>
        {mics.map((m) => (
          <option key={m.deviceId} value={m.deviceId}>
            {m.label || "Microphone (name shown after first use)"}
          </option>
        ))}
      </select>
    </>
  );
}

export function SettingsPanel({ prefs, onChange, onClose, onSetup }: { prefs: Prefs; onChange: (p: Prefs) => void; onClose: () => void; onSetup?: () => void }) {
  const [shortcut, setShortcut] = useState(prefs.stop_shortcut);
  const [msg, setMsg] = useState<string | null>(null);

  const set = async <K extends keyof Prefs>(k: K, v: Prefs[K]) => {
    onChange({ ...prefs, [k]: v });
    try {
      await zeno.setPref(k, String(v));
    } catch (e) {
      setMsg(String(e));
    }
  };

  return (
    <div role="dialog" aria-modal="true" aria-label="Settings" className="absolute inset-0 z-40 flex justify-end bg-black/40" onClick={onClose}>
      <div className="scroll-thin h-full w-[420px] overflow-y-auto border-l border-line bg-surface p-6" onClick={(e) => e.stopPropagation()}>
        <div className="mb-6 flex items-center justify-between">
          <h2 className="font-display text-2xl font-semibold">Settings</h2>
          <Button size="iconSm" variant="ghost" aria-label="Close settings" onClick={onClose}>
            <X className="h-4 w-4" />
          </Button>
        </div>

        <label className="mb-1 block text-sm font-semibold">Preferred name</label>
        <input
          value={prefs.preferred_name}
          onChange={(e) => onChange({ ...prefs, preferred_name: e.target.value })}
          onBlur={(e) => set("preferred_name", e.target.value.slice(0, 40))}
          className="mb-5 h-10 w-full rounded-lg border border-line-strong bg-bg px-3"
        />

        <fieldset className="mb-5">
          <legend className="mb-2 text-sm font-semibold">Replies</legend>
          {(["concise", "conversational", "silent"] as const).map((r) => (
            <label key={r} className="mr-4 inline-flex items-center gap-2 text-sm capitalize">
              <input type="radio" name="reply" checked={prefs.reply_style === r} onChange={() => set("reply_style", r)} /> {r}
            </label>
          ))}
        </fieldset>

        <fieldset className="mb-5">
          <legend className="mb-2 text-sm font-semibold">Speech language</legend>
          {(
            [
              ["auto", "Detect"],
              ["en", "English only"],
              ["ta", "Tamil only"],
            ] as const
          ).map(([v, l]) => (
            <label key={v} className="mr-4 inline-flex items-center gap-2 text-sm">
              <input type="radio" name="lang" checked={prefs.language === v} onChange={() => set("language", v)} /> {l}
            </label>
          ))}
          <p className="mt-1 text-xs text-muted">Lock the language when detection is unreliable. Mixed Tamil-English is experimental.</p>
        </fieldset>

        <fieldset className="mb-5 rounded-xl border border-line p-3">
          <legend className="px-1 text-sm font-semibold">Voice</legend>
          <div className="mb-3 flex items-center justify-between gap-3">
            <span className="text-sm">
              Hands-free “Hey Zeno”
              <span className="block text-xs text-muted">
                Experimental. The microphone stays open; speech without the wake word is transcribed on this PC and discarded.
              </span>
            </span>
            <Switch label="Hands-free wake word" checked={prefs.hands_free === "on"} onCheckedChange={(v) => set("hands_free", v ? "on" : "off")} />
          </div>
          <div className="mb-3 flex items-center justify-between gap-3">
            <span className="text-sm">
              Follow-up window
              <span className="block text-xs text-muted">Listen for 8 s after a reply, with a visible countdown.</span>
            </span>
            <Switch label="Follow-up window" checked={prefs.followups_enabled === "on"} onCheckedChange={(v) => set("followups_enabled", v ? "on" : "off")} />
          </div>
          <MicrophonePicker value={prefs.microphone} onPick={(id) => void set("microphone", id)} />
          <label className="mb-1 block text-sm" htmlFor="eos">
            End of speech after {(Number(prefs.end_of_speech_ms) / 1000).toFixed(2)} s of silence
          </label>
          <input
            id="eos"
            type="range"
            min={400}
            max={1500}
            step={50}
            value={prefs.end_of_speech_ms}
            onChange={(e) => set("end_of_speech_ms", e.target.value)}
            className="mb-3 w-full accent-[var(--gold)]"
          />
          <label className="mb-1 block text-sm" htmlFor="vocab">
            Names to recognise
          </label>
          <input
            id="vocab"
            value={prefs.vocabulary}
            placeholder="Stayzy, Rahul, …"
            onChange={(e) => onChange({ ...prefs, vocabulary: e.target.value })}
            onBlur={(e) => set("vocabulary", e.target.value.slice(0, 180))}
            className="mb-3 h-10 w-full rounded-lg border border-line-strong bg-bg px-3"
          />
          <label className="mb-1 block text-sm" htmlFor="voice">
            Reply voice (on-device only)
          </label>
          <select
            id="voice"
            value={prefs.voice_name}
            onChange={(e) => set("voice_name", e.target.value)}
            className="h-10 w-full rounded-lg border border-line-strong bg-bg px-2"
          >
            <option value="">Automatic</option>
            {localVoices().map((v) => (
              <option key={v.name} value={v.name}>
                {v.name} ({v.lang})
              </option>
            ))}
          </select>
          <TamilVoice />
        </fieldset>

        <label className="mb-1 block text-sm" htmlFor="rate">
          Speaking speed {Number(prefs.response_speed).toFixed(2)}×
        </label>
        <input id="rate" type="range" min={0.7} max={1.6} step={0.05} value={prefs.response_speed} onChange={(e) => set("response_speed", e.target.value)} className="mb-3 w-full accent-[var(--gold)]" />
        <label className="mb-1 block text-sm" htmlFor="vvol">
          Reply volume {Math.round(Number(prefs.voice_volume) * 100)}%
        </label>
        <input id="vvol" type="range" min={0.1} max={1} step={0.05} value={prefs.voice_volume} onChange={(e) => set("voice_volume", e.target.value)} className="mb-5 w-full accent-[var(--gold)]" />

        <Projects value={prefs.project_aliases} onSave={(json) => set("project_aliases", json)} />

        <AiProvider prefs={prefs} set={set} />
        <Connectors prefs={prefs} set={set} />

        <MemoryPanel prefs={prefs} onChange={onChange} />

        <fieldset className="mb-5">
          <legend className="mb-2 text-sm font-semibold">Web</legend>
          <label className="mr-3 text-sm">
            Browser{" "}
            <select value={prefs.browser} onChange={(e) => set("browser", e.target.value)} className="ml-1 h-9 rounded-lg border border-line-strong bg-bg px-2">
              <option value="edge">Microsoft Edge</option>
              <option value="chrome">Google Chrome</option>
            </select>
          </label>
          <label className="text-sm">
            Search with{" "}
            <select value={prefs.search_site} onChange={(e) => set("search_site", e.target.value)} className="ml-1 h-9 rounded-lg border border-line-strong bg-bg px-2">
              <option value="duckduckgo.com">DuckDuckGo</option>
              <option value="bing.com">Bing</option>
              <option value="google.com">Google</option>
            </select>
          </label>
          <p className="mt-1 text-xs text-muted">The browser and the search site must also be allowed in Permissions.</p>
        </fieldset>

        <div className="mb-5">
          <label className="block text-sm font-semibold">
            Floating assistant
            <span className="block text-xs font-normal text-muted">Small always-on-top panel with mic, Pause and Stop. Drag it anywhere; its place is remembered per display.</span>
            <select
              className="mt-1 w-full rounded-lg border border-line-strong bg-surface px-2 py-1 text-sm font-normal"
              value={prefs.overlay}
              onChange={(e) => set("overlay", e.target.value as Prefs["overlay"])}
            >
              <option value="off">Off</option>
              <option value="on">While ZENO works</option>
              <option value="always">Always (when ZENO is in the background)</option>
            </select>
          </label>
          <button className="mt-1 text-xs text-muted underline" onClick={() => void zeno.overlayResetPosition().catch(() => {})}>
            Reset its position
          </button>
        </div>

        <div className="mb-5 flex items-center justify-between">
          <span className="text-sm font-semibold">Light mode</span>
          <Switch label="Light mode" checked={prefs.theme === "light"} onCheckedChange={(v) => set("theme", v ? "light" : "dark")} />
        </div>
        <div className="mb-5 flex items-center justify-between">
          <span className="text-sm font-semibold">Reduce motion</span>
          <Switch label="Reduce motion" checked={prefs.reduced_motion === "on"} onCheckedChange={(v) => set("reduced_motion", v ? "on" : "off")} />
        </div>

        <div className="mb-5 flex items-center justify-between">
          <span className="text-sm font-semibold">
            Setup
            <span className="block text-xs font-normal text-muted">Microphone test, voice engine install or repair, first permissions.</span>
          </span>
          <Button size="sm" onClick={onSetup}>
            Run setup
          </Button>
        </div>

        <label className="mb-1 block text-sm font-semibold">Global stop shortcut</label>
        <div className="flex gap-2">
          <input
            value={shortcut}
            onChange={(e) => setShortcut(e.target.value)}
            className="h-10 flex-1 rounded-lg border border-line-strong bg-bg px-3"
            aria-describedby="stop-help"
          />
          <Button
            size="md"
            onClick={async () => {
              try {
                await zeno.setStopShortcut(shortcut.trim());
                onChange({ ...prefs, stop_shortcut: shortcut.trim() });
                setMsg("Stop shortcut registered.");
              } catch (e) {
                setMsg(String(e));
              }
            }}
          >
            Apply
          </Button>
        </div>
        <p id="stop-help" className="mt-1 text-xs text-muted">
          For example Ctrl+Alt+Q. If a shortcut can't be registered, automation stays disabled until one works.
        </p>
        {msg && <p className="mt-3 text-sm">{msg}</p>}
      </div>
    </div>
  );
}
