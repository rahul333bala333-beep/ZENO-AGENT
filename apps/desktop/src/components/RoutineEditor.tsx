// Routine editor (SOP p. 8): write each step as you would say it. The
// preview comes from ZENO's real parser and current grants; nothing runs.
// Saving here (a click in ZENO's window) creates a new version; earlier
// versions can be rolled back. Every step is checked again when it runs.
import { useEffect, useState } from "react";
import type { RoutineRow } from "@zeno/contracts";
import { Badge, Button, Card } from "@/components/ui/primitives";
import { zeno, type RoutinePreview } from "@/lib/zeno";

const TEMPLATES: Record<string, string[]> = {
  "Work mode": ["open VS Code", "open Edge", "open Notepad"],
  "Study mode": ["open Notepad", "set the volume to 20", "turn on high cpu alerts"],
  "Meeting mode": ["mute", "pause the music"],
  "Gaming mode": ["switch to the high performance plan", "set the volume to 60"],
  "Developer mode": ["open project Stayzy in VS Code", "open Edge"],
};

export function RoutineEditor({ onSaved }: { onSaved: () => void }) {
  const [name, setName] = useState("");
  const [text, setText] = useState("");
  const [preview, setPreview] = useState<RoutinePreview | null>(null);
  const [msg, setMsg] = useState<string | null>(null);
  const [routines, setRoutines] = useState<RoutineRow[]>([]);
  const [versions, setVersions] = useState<{ version: number; steps_json: string; saved_at: string }[]>([]);
  const lines = text.split("\n").map((l) => l.trim()).filter(Boolean);

  useEffect(() => {
    zeno.routines().then(setRoutines).catch(() => setRoutines([]));
  }, []);
  useEffect(() => {
    if (!lines.length) {
      setPreview(null);
      return;
    }
    const t = setTimeout(() => zeno.previewRoutine(lines).then(setPreview).catch((e) => setMsg(String(e))), 300);
    return () => clearTimeout(t);
  }, [text]);
  useEffect(() => {
    const n = name.trim().toLowerCase();
    if (!n) return setVersions([]);
    zeno.routineVersions(n).then(setVersions).catch(() => setVersions([]));
  }, [name, routines.length]);

  const load = (r: RoutineRow) => {
    setName(r.name);
    try {
      const steps = JSON.parse(r.steps_json) as { action: string }[];
      // Saved steps are structured; show their summaries as editable lines.
      setText(steps.map((s) => stepToText(s)).join("\n"));
    } catch {
      setText("");
    }
  };

  return (
    <div className="grid grid-cols-[1.2fr_1fr] gap-6">
      <Card className="p-4">
        <label className="mb-1 block text-sm font-semibold" htmlFor="rname">
          Routine name (what you'll say after “start”)
        </label>
        <input id="rname" value={name} onChange={(e) => setName(e.target.value)} placeholder="work mode" className="mb-3 h-10 w-full rounded-lg border border-line-strong bg-bg px-3" />
        <label className="mb-1 block text-sm font-semibold" htmlFor="rsteps">
          Steps, one per line, as you would say them
        </label>
        <textarea id="rsteps" value={text} onChange={(e) => setText(e.target.value)} rows={8} className="w-full rounded-lg border border-line-strong bg-bg p-3 font-mono text-sm" placeholder={"open VS Code\nopen Edge\nset the volume to 30"} />
        <div className="mt-2 flex flex-wrap gap-2">
          {Object.entries(TEMPLATES).map(([n, l]) => (
            <Button
              key={n}
              size="sm"
              variant="ghost"
              onClick={() => {
                setName(n.toLowerCase());
                setText(l.join("\n"));
              }}
            >
              {n}
            </Button>
          ))}
        </div>
        <div className="mt-4 flex items-center gap-2">
          <Button
            variant="gold"
            disabled={!preview?.ok || !name.trim()}
            onClick={async () => {
              setMsg(null);
              try {
                const v = await zeno.saveRoutine(name, lines);
                setMsg(`Saved “${name.trim().toLowerCase()}” as version ${v}. Say “start ${name.trim().toLowerCase()}”.`);
                setRoutines(await zeno.routines());
                onSaved();
              } catch (e) {
                setMsg(String(e));
              }
            }}
          >
            Save routine
          </Button>
          {msg && <span className="text-sm">{msg}</span>}
        </div>
        {routines.length > 0 && (
          <div className="mt-4 border-t border-line pt-3 text-sm">
            <span className="text-muted">Edit an existing routine: </span>
            {routines.map((r) => (
              <button key={r.name} className="mr-2 underline decoration-gold/60 underline-offset-4 hover:text-gold" onClick={() => load(r)}>
                {r.name}
              </button>
            ))}
          </div>
        )}
      </Card>

      <div className="space-y-4">
        <Card className="p-4">
          <h4 className="mb-2 text-sm font-semibold">Dry run (nothing runs)</h4>
          {!preview ? (
            <p className="text-sm text-muted">Type steps to see what ZENO would do.</p>
          ) : (
            <ol className="space-y-1.5 text-sm">
              {preview.steps.map((s, i) => (
                <li key={i} className="flex items-start gap-2">
                  <span className="tabular-nums text-gold-ink">{i + 1}.</span>
                  <span className="min-w-0 flex-1">
                    {s.error ? (
                      <span className="text-bad">
                        “{s.line}”: {s.error}
                      </span>
                    ) : (
                      <>
                        {s.summary}
                        <span className="ml-1 font-mono text-[11px] text-muted">{s.tool}</span>
                      </>
                    )}
                  </span>
                  {!s.error && s.granted === false && <Badge tone="warn">Not granted</Badge>}
                  {!s.error && s.review && <Badge tone="gold">Needs review</Badge>}
                </li>
              ))}
            </ol>
          )}
          <p className="mt-3 text-xs text-muted">A routine never expands its permissions: a step without a grant is refused when it runs, and reviewed steps still ask in ZENO.</p>
        </Card>
        {versions.length > 0 && (
          <Card className="p-4">
            <h4 className="mb-2 text-sm font-semibold">Versions of “{name.trim().toLowerCase()}”</h4>
            <ul className="space-y-1 text-sm">
              {versions.map((v, i) => (
                <li key={v.version} className="flex items-center gap-2">
                  <span>version {v.version}</span>
                  <span className="text-xs text-muted">{new Date(v.saved_at).toLocaleString()}</span>
                  {i === 0 ? (
                    <Badge tone="ok" className="ml-auto">
                      Current
                    </Badge>
                  ) : (
                    <Button
                      size="sm"
                      className="ml-auto"
                      onClick={async () => {
                        try {
                          const nv = await zeno.rollbackRoutine(name.trim().toLowerCase(), v.version);
                          setMsg(`Restored version ${v.version} as version ${nv}.`);
                          setRoutines(await zeno.routines());
                        } catch (e) {
                          setMsg(String(e));
                        }
                      }}
                    >
                      Roll back
                    </Button>
                  )}
                </li>
              ))}
            </ul>
          </Card>
        )}
      </div>
    </div>
  );
}

/** Best-effort spoken form of a saved step for editing (the preview re-parses it). */
function stepToText(s: { action: string; [k: string]: unknown }): string {
  const v = (k: string) => (s[k] == null ? "" : String(s[k]));
  switch (s.action) {
    case "open_app":
      return `open ${v("app")}`;
    case "switch_app":
      return `switch to ${v("app")}`;
    case "open_site":
      return `open ${v("site")}`;
    case "open_project":
      return `open project ${v("name")}`;
    case "volume":
      return s.set != null ? `set the volume to ${v("set")}` : s.mute === true ? "mute" : s.mute === false ? "unmute" : "volume up";
    case "media":
      return `${v("op")} the music`;
    case "set_power_plan":
      return `switch to the ${v("name")} plan`;
    case "alert_rule": {
      const names: Record<string, string> = { battery_low: "low battery", cpu_high: "high cpu", memory_high: "high memory", disk_low: "low disk space", network_down: "network", app_not_responding: "app not responding" };
      return `turn ${s.on ? "on" : "off"} ${names[v("rule")] ?? v("rule")} alerts`;
    }
    default:
      return s.action.replace(/_/g, " ");
  }
}
