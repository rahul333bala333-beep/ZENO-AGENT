import { X } from "lucide-react";
import { useState } from "react";
import { Button, Switch } from "@/components/ui/primitives";
import { zeno } from "@/lib/zeno";

export interface Prefs {
  reply_style: "concise" | "conversational" | "silent";
  preferred_name: string;
  language: "auto" | "en" | "ta";
  reduced_motion: "on" | "off";
  theme: "dark" | "light";
  stop_shortcut: string;
}

export const DEFAULT_PREFS: Prefs = {
  reply_style: "concise",
  preferred_name: "",
  language: "auto",
  reduced_motion: "off",
  theme: "dark",
  stop_shortcut: "Ctrl+Alt+Q",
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
