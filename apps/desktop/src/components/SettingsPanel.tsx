import { X } from "lucide-react";
import { useState } from "react";
import { Button, Switch } from "@/components/ui/primitives";
import { zeno } from "@/lib/zeno";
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
  overlay: "on" | "off";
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
};

export function SettingsPanel({ prefs, onChange, onClose }: { prefs: Prefs; onChange: (p: Prefs) => void; onClose: () => void }) {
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
        </fieldset>

        <div className="mb-5 flex items-center justify-between">
          <span className="text-sm font-semibold">
            Compact overlay
            <span className="block text-xs font-normal text-muted">Small always-on-top panel while ZENO works in another app.</span>
          </span>
          <Switch label="Compact overlay" checked={prefs.overlay === "on"} onCheckedChange={(v) => set("overlay", v ? "on" : "off")} />
        </div>

        <div className="mb-5 flex items-center justify-between">
          <span className="text-sm font-semibold">Light mode</span>
          <Switch label="Light mode" checked={prefs.theme === "light"} onCheckedChange={(v) => set("theme", v ? "light" : "dark")} />
        </div>
        <div className="mb-5 flex items-center justify-between">
          <span className="text-sm font-semibold">Reduce motion</span>
          <Switch label="Reduce motion" checked={prefs.reduced_motion === "on"} onCheckedChange={(v) => set("reduced_motion", v ? "on" : "off")} />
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
