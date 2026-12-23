// First-run setup (SOP p. 1): choose the microphone and language, set up the
// local voice engine (downloads only after a click), grant Notepad only, and
// try the first command. Can be reopened from Settings > Setup.
import { modelName } from "@/lib/models";
import { useEffect, useRef, useState } from "react";
import { Check, Mic } from "lucide-react";
import { EverydayCard } from "@/components/EverydayCard";
import { Badge, Button, Card, Switch } from "@/components/ui/primitives";
import { inTauri, zeno, type SystemProfile } from "@/lib/zeno";
import type { Prefs } from "@/components/SettingsPanel";

interface SetupInfo {
  version: string;
  python: string | null;
  nvidia_gpu: string | null;
  engine_provisioned: boolean;
  dev_engine: boolean;
  model_present: boolean;
  source_bundled: boolean;
  autostart: boolean;
}

async function setupInfo(): Promise<SetupInfo> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<SetupInfo>("setup_info");
}

function MicLevel({ deviceId }: { deviceId: string }) {
  const [level, setLevel] = useState(0);
  const [err, setErr] = useState<string | null>(null);
  const raf = useRef(0);
  useEffect(() => {
    let stream: MediaStream | null = null;
    let ctx: AudioContext | null = null;
    let stop = false;
    (async () => {
      try {
        stream = await navigator.mediaDevices.getUserMedia({ audio: deviceId ? { deviceId: { exact: deviceId } } : true });
        if (stop) return;
        ctx = new AudioContext();
        const an = ctx.createAnalyser();
        an.fftSize = 512;
        ctx.createMediaStreamSource(stream).connect(an);
        const buf = new Float32Array(an.fftSize);
        const tick = () => {
          an.getFloatTimeDomainData(buf);
          let s = 0;
          for (const v of buf) s += v * v;
          setLevel(Math.min(1, Math.sqrt(s / buf.length) * 8));
          raf.current = requestAnimationFrame(tick);
        };
        tick();
      } catch (e) {
        setErr((e as DOMException)?.name === "NotAllowedError" ? "Microphone access is blocked in Windows privacy settings." : "This microphone couldn't be opened.");
      }
    })();
    return () => {
      stop = true;
      cancelAnimationFrame(raf.current);
      stream?.getTracks().forEach((t) => t.stop());
      void ctx?.close();
    };
  }, [deviceId]);
  if (err) return <p className="text-sm text-bad">{err}</p>;
  return (
    <div className="flex items-center gap-2 text-sm">
      <Mic className="h-4 w-4 text-gold" aria-hidden />
      <div className="h-2 flex-1 overflow-hidden rounded-full bg-surface-2" role="meter" aria-label="Microphone level" aria-valuenow={Math.round(level * 100)} aria-valuemin={0} aria-valuemax={100}>
        <div className="h-full bg-gold transition-[width] duration-75" style={{ width: `${level * 100}%` }} />
      </div>
      <span className="w-24 text-xs text-muted">Speak to test</span>
    </div>
  );
}

export function FirstRun({ prefs, onPrefs, onDone }: { prefs: Prefs; onPrefs: (p: Prefs) => void; onDone: () => void }) {
  const [step, setStep] = useState(0);
  const [info, setInfo] = useState<SetupInfo | null>(null);
  const [mics, setMics] = useState<MediaDeviceInfo[]>([]);
  const [gpu, setGpu] = useState(true);
  const [model, setModel] = useState(true);
  const [lines, setLines] = useState<string[]>([]);
  const [running, setRunning] = useState(false);
  const [result, setResult] = useState<string | null>(null);
  const [granted, setGranted] = useState(false);
  const [tryOut, setTryOut] = useState<string | null>(null);
  const [profile, setProfile] = useState<SystemProfile | null>(null);
  // Nothing is chosen for the owner: no option adds a permission by itself.
  const [choice, setChoice] = useState<"talk" | "everyday" | "custom">("talk");
  const [existing, setExisting] = useState(0);

  // Show what is really allowed, not what this wizard assumes.
  const refreshGrants = () => {
    if (!inTauri) return;
    zeno
      .grants()
      .then((g) => {
        setExisting(g.length);
        setGranted(g.some((x) => x.scope_kind === "app" && x.scope_value === "notepad"));
      })
      .catch(() => {});
  };

  const refresh = () => {
    if (inTauri) setupInfo().then(setInfo).catch(() => setInfo(null));
  };
  useEffect(() => {
    refresh();
    refreshGrants();
    if (inTauri)
      zeno
        .everydayPlan()
        .then((p) => p.enabled && setChoice("everyday"))
        .catch(() => {});
    if (inTauri)
      zeno
        .systemProfile()
        .then((p) => {
          setProfile(p);
          setGpu(p.recommendation.gpu_libraries);
        })
        .catch(() => setProfile(null));
    navigator.mediaDevices
      ?.enumerateDevices()
      .then((d) => setMics(d.filter((x) => x.kind === "audioinput")))
      .catch(() => setMics([]));
    let un: (() => void) | undefined;
    if (inTauri)
      void import("@tauri-apps/api/event").then(({ listen }) =>
        listen<{ line?: string; done?: boolean; ok?: boolean; error?: string }>("zeno://setup", (e) => {
          if (e.payload.line) setLines((l) => [...l.slice(-12), e.payload.line!]);
          if (e.payload.done) {
            setRunning(false);
            setResult(e.payload.ok ? "Voice engine ready." : `Setup stopped: ${e.payload.error ?? "unknown error"}`);
            refresh();
          }
        }).then((f) => (un = f)),
      );
    return () => un?.();
  }, []);

  const setPref = async <K extends keyof Prefs>(k: K, v: Prefs[K]) => {
    onPrefs({ ...prefs, [k]: v });
    await zeno.setPref(k, String(v)).catch(() => {});
  };

  const engineReady = !!info && (info.engine_provisioned || info.dev_engine);
  const steps = ["Welcome", "Microphone", "Voice engine", "Permissions", "Try it"];

  return (
    <div role="dialog" aria-modal="true" aria-label="ZENO setup" className="absolute inset-0 z-50 grid place-items-center bg-black/70 backdrop-blur-sm">
      <Card className="w-[640px] max-w-[92vw] bg-surface p-6 shadow-2xl">
        <ol className="mb-5 flex gap-2 text-xs" aria-label="Setup steps">
          {steps.map((s, i) => (
            <li key={s} className={`flex items-center gap-1 rounded-full border px-2.5 py-1 ${i === step ? "border-gold text-text" : i < step ? "border-line text-ok" : "border-line text-muted"}`}>
              {i < step && <Check className="h-3 w-3" aria-hidden />}
              {s}
            </li>
          ))}
        </ol>

        {step === 0 && (
          <div>
            <h2 className="font-display text-2xl font-semibold">Welcome to ZENO</h2>
            <p className="mt-2 text-sm text-muted">
              ZENO controls only the apps, folders and sites you allow. Speech is processed on this PC. Consequential steps (moving files,
              running code, restarting) always wait for your click here; voice alone can't approve them. Esc, the Stop button, the tray and
              Ctrl+Alt+Q stop everything.
            </p>
            <p className="mt-3 text-xs text-muted">Version {info?.version ?? "—"}</p>
          </div>
        )}

        {step === 1 && (
          <div>
            <h2 className="font-display text-xl font-semibold">Microphone and language</h2>
            <label className="mb-1 mt-3 block text-sm" htmlFor="fr-mic">
              Microphone
            </label>
            <select id="fr-mic" value={prefs.microphone} onChange={(e) => void setPref("microphone", e.target.value)} className="mb-3 h-10 w-full rounded-lg border border-line-strong bg-bg px-2">
              <option value="">Windows default</option>
              {mics.map((m) => (
                <option key={m.deviceId} value={m.deviceId}>
                  {m.label || "Microphone"}
                </option>
              ))}
            </select>
            <MicLevel deviceId={prefs.microphone} />
            <fieldset className="mt-4">
              <legend className="mb-1 text-sm">Speech language</legend>
              {(
                [
                  ["auto", "Detect (English, Tamil, Tanglish)"],
                  ["en", "English only"],
                  ["ta", "Tamil only"],
                ] as const
              ).map(([v, l]) => (
                <label key={v} className="mr-4 inline-flex items-center gap-2 text-sm">
                  <input type="radio" name="fr-lang" checked={prefs.language === v} onChange={() => void setPref("language", v)} /> {l}
                </label>
              ))}
            </fieldset>
          </div>
        )}

        {step === 2 && (
          <div>
            <h2 className="font-display text-xl font-semibold">Local voice engine</h2>
            {engineReady ? (
              <p className="mt-2 flex items-center gap-2 text-sm">
                <Badge tone="ok">Installed</Badge> {info?.model_present ? "Speech model present." : "Speech model missing: set up again with the model option."}
              </p>
            ) : (
              <p className="mt-2 text-sm text-muted">
                ZENO uses Faster-Whisper on this PC. Setting it up downloads Python packages (about 200 MB, or 1.3 GB with GPU support) and
                the multilingual speech model (about 480 MB) into your user folder. Typed commands work without it.
              </p>
            )}
            {profile && (
              <div className="mt-3 rounded-xl border border-line p-3 text-xs">
                <div className="font-semibold">This PC</div>
                <div className="text-muted">
                  {profile.hardware.cpu} · {profile.hardware.threads} threads · {profile.hardware.ram_gb.toFixed(1)} GB RAM ·{" "}
                  {profile.hardware.gpus.map((g) => `${g.name}${g.vram_gb ? ` ${g.vram_gb.toFixed(0)} GB` : ""}`).join(", ") || "no GPU"} · {profile.hardware.os}
                </div>
                <div className="mt-1">
                  Recommended: speech “{profile.recommendation.speech_model}” on the {profile.recommendation.speech_device === "cuda" ? "GPU" : "CPU"}
                  {profile.recommendation.conversation_model ? `; conversation model ${modelName(profile.recommendation.conversation_model)} (Ollama, optional)` : ""}.
                </div>
                {profile.recommendation.notes.map((n) => (
                  <div key={n} className="text-warn">
                    {n}
                  </div>
                ))}
              </div>
            )}
            <ul className="mt-3 space-y-1 text-sm">
              <li>Python 3.11+: {info?.python ? <Badge tone="ok">{info.python}</Badge> : <Badge tone="warn">Not found: ZENO installs its own copy (~15 MB, in ZENO's folder only)</Badge>}</li>
              <li>NVIDIA GPU: {info?.nvidia_gpu ? <Badge tone="ok">{info.nvidia_gpu}</Badge> : <Badge tone="neutral">None (CPU, slower)</Badge>}</li>
            </ul>
            <div className="mt-3 space-y-2">
              {info?.nvidia_gpu && (
                <label className="flex items-center justify-between text-sm">
                  GPU acceleration (CUDA libraries, ~1.1 GB)
                  <Switch label="GPU acceleration" checked={gpu} onCheckedChange={setGpu} />
                </label>
              )}
              <label className="flex items-center justify-between text-sm">
                Download the speech model
                <Switch label="Download the speech model" checked={model} onCheckedChange={setModel} />
              </label>
            </div>
            <div className="mt-4 flex items-center gap-2">
              <Button
                variant="gold"
                disabled={running || !info?.source_bundled}
                onClick={async () => {
                  setRunning(true);
                  setLines([]);
                  setResult(null);
                  try {
                    const { invoke } = await import("@tauri-apps/api/core");
                    await invoke("provision_assistant", {
                      gpu: gpu && !!info?.nvidia_gpu,
                      downloadModel: model,
                      model: profile?.recommendation.speech_model ?? "small",
                      installPython: !info?.python,
                    });
                  } catch (e) {
                    setRunning(false);
                    setResult(String(e));
                  }
                }}
              >
                {running ? "Setting up…" : engineReady ? "Repair voice engine" : "Set up voice"}
              </Button>
              {!info?.source_bundled && <span className="text-xs text-muted">Developer build: use scripts\setup-assistant.ps1.</span>}
            </div>
            {lines.length > 0 && (
              <pre className="scroll-thin mt-3 max-h-36 overflow-y-auto rounded-lg bg-bg p-2 text-xs text-muted" aria-live="polite">
                {lines.join("\n")}
              </pre>
            )}
            {result && <p className="mt-2 text-sm">{result}</p>}
          </div>
        )}

        {step === 3 && (
          <div>
            <h2 className="font-display text-xl font-semibold">What may ZENO do?</h2>
            <fieldset className="mt-3 space-y-2 text-sm">
              <legend className="sr-only">Starting permissions</legend>
              {(
                [
                  ["talk", "Conversation only", "Answers questions. Controls nothing on this PC."],
                  ["everyday", "Everyday PC controls", "Opens and arranges everyday apps, sound, media and status. You see the list before anything is allowed."],
                  ["custom", "Custom", "Start with Notepad, then choose apps, folders and capabilities one by one in Permissions."],
                ] as const
              ).map(([v, name, note]) => (
                <label key={v} className={`flex cursor-pointer items-start gap-3 rounded-xl border p-3 ${choice === v ? "border-gold" : "border-line"}`}>
                  <input type="radio" name="fr-choice" className="mt-1" checked={choice === v} onChange={() => setChoice(v)} />
                  <span>
                    <span className="font-semibold">{name}</span>
                    <span className="block text-muted">{note}</span>
                  </span>
                </label>
              ))}
            </fieldset>
            {choice === "everyday" && (
              <div className="mt-3">
                <EverydayCard place="setup" onChanged={refreshGrants} />
              </div>
            )}
            {choice === "custom" && (
              <label className="mt-3 flex items-center justify-between rounded-xl border border-line p-3 text-sm">
                Allow ZENO to use Notepad (new notes, typing with exact read-back)
                <Switch
                  label="Allow Notepad"
                  checked={granted}
                  onCheckedChange={async (v) => {
                    await zeno.setGrant("app", "notepad", v).catch(() => {});
                    refreshGrants();
                  }}
                />
              </label>
            )}
            {existing > 0 && choice === "talk" && (
              <p className="mt-3 text-xs text-warn">{existing} permissions from earlier are still on. Choosing this doesn&apos;t remove them; review them in Permissions.</p>
            )}
            <label className="mt-3 flex items-center justify-between rounded-xl border border-line p-3 text-sm">
              Start ZENO minimized when I sign in to Windows
              <Switch
                label="Launch at sign-in"
                checked={!!info?.autostart}
                onCheckedChange={async (v) => {
                  try {
                    const { invoke } = await import("@tauri-apps/api/core");
                    await invoke("set_autostart", { on: v });
                  } catch {
                    /* shown by refresh */
                  }
                  refresh();
                }}
              />
            </label>
          </div>
        )}

        {step === 4 && (
          <div>
            <h2 className="font-display text-xl font-semibold">Try the first command</h2>
            <p className="mt-2 text-sm text-muted">ZENO opens a fresh note, types the text once, reads it back and leaves it unsaved.</p>
            <Button
              className="mt-3"
              variant="gold"
              disabled={!granted}
              onClick={async () => {
                setTryOut("Working…");
                try {
                  const o = await zeno.submit("Open Notepad and type project review at four", "typed");
                  setTryOut(`${o.label ?? ""} ${o.reply}`.trim());
                } catch (e) {
                  setTryOut(String(e));
                }
              }}
            >
              “Open Notepad and type project review at four”
            </Button>
            {!granted && <p className="mt-2 text-xs text-warn">Allow Notepad in the previous step first.</p>}
            {tryOut && <p className="mt-3 text-sm">{tryOut}</p>}
          </div>
        )}

        <div className="mt-6 flex items-center">
          {step < steps.length - 1 && (
            <Button variant="ghost" onClick={() => void setPref("setup_done", "on").then(onDone)}>
              Skip setup
            </Button>
          )}
          <div className="ml-auto flex gap-2">
            {step > 0 && (
              <Button onClick={() => setStep((s) => s - 1)} disabled={running}>
                Back
              </Button>
            )}
            {step < steps.length - 1 ? (
              <Button variant="gold" onClick={() => setStep((s) => s + 1)} disabled={running}>
                Next
              </Button>
            ) : (
              <Button variant="gold" onClick={() => void setPref("setup_done", "on").then(onDone)}>
                Finish
              </Button>
            )}
          </div>
        </div>
      </Card>
    </div>
  );
}
