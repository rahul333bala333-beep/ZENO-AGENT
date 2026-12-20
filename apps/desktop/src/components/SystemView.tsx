import { useEffect, useState } from "react";
import type { AppStatus, ToolSpecView } from "@zeno/contracts";
import { Badge, Card, SectionTitle } from "@/components/ui/primitives";
import { zeno } from "@/lib/zeno";
import { localVoices } from "@/lib/speech";

const RISK: Record<string, string> = {
  act_within_grant: "Runs on a clear request inside a grant",
  review_locally: "Needs your review in ZENO; voice cannot approve",
  hand_back: "You complete it yourself",
};

export function SystemView({ status, refreshKey }: { status: AppStatus | null; refreshKey: number }) {
  const [tools, setTools] = useState<ToolSpecView[]>([]);
  useEffect(() => {
    zeno.tools().then(setTools).catch(() => setTools([]));
  }, [refreshKey]);
  const voices = localVoices();

  return (
    <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-10 py-8">
      <SectionTitle hint="What this build can do, how each action is verified, and what is missing.">System</SectionTitle>
      <div className="mb-6 grid grid-cols-3 gap-3">
        <Card className="p-4">
          <div className="text-sm text-muted">Emergency stop</div>
          <div className="mt-1 flex items-center gap-2">
            <Badge tone={status?.stop_shortcut_registered ? "ok" : "bad"}>{status?.stop_shortcut_registered ? "Registered" : "Not registered"}</Badge>
            <span className="font-semibold">{status?.stop_shortcut}</span>
          </div>
          {!status?.automation_enabled && <p className="mt-2 text-sm text-bad">Automation is disabled until the stop shortcut works.</p>}
          <p className="mt-2 text-xs text-muted">Also: Esc in this window, Stop in the tray, and “Zeno, stop”.</p>
        </Card>
        <Card className="p-4">
          <div className="text-sm text-muted">Speech recognition</div>
          <div className="mt-1 flex items-center gap-2">
            <Badge tone={status?.speech.available ? "ok" : "warn"}>{status?.speech.available ? "On device" : "Unavailable"}</Badge>
            <span className="text-sm">{status?.speech.engine ?? "Faster-Whisper (local)"}</span>
          </div>
          {status?.speech.reason && <p className="mt-2 text-xs text-muted">{status.speech.reason}</p>}
        </Card>
        <Card className="p-4">
          <div className="text-sm text-muted">Spoken replies</div>
          <div className="mt-1 flex items-center gap-2">
            <Badge tone={voices.length ? "ok" : "warn"}>{voices.length ? `${voices.length} local voice(s)` : "Text only"}</Badge>
          </div>
          <p className="mt-2 text-xs text-muted">Only on-device Windows voices are used. Piper voice: not installed.</p>
        </Card>
      </div>

      {status && (status.recovery.interrupted_tasks > 0 || status.recovery.unknown_intents > 0) && (
        <Card className="mb-6 border-warn/50 p-4 text-sm">
          <Badge tone="warn">After restart</Badge>
          <p className="mt-2">
            {status.recovery.interrupted_tasks} task(s) were marked interrupted and {status.recovery.unknown_intents} write(s) have an
            unknown outcome. Nothing was replayed. Check the affected windows before asking again.
          </p>
        </Card>
      )}

      <h3 className="mb-2 font-semibold">Capabilities (tool registry {status?.registry_version}, parser {status?.parser_version})</h3>
      <div className="overflow-hidden rounded-2xl border border-line">
        <table className="w-full text-left text-sm">
          <thead className="bg-surface-2 text-muted">
            <tr>
              <th className="px-3 py-2">Tool</th>
              <th className="px-3 py-2">Policy</th>
              <th className="px-3 py-2">Evidence</th>
              <th className="px-3 py-2">Undo</th>
              <th className="px-3 py-2">Status</th>
            </tr>
          </thead>
          <tbody>
            {tools.map((t) => (
              <tr key={t.name} className="border-t border-line align-top">
                <td className="px-3 py-2 font-mono text-xs">{t.name}</td>
                <td className="px-3 py-2 text-muted">{RISK[t.risk]}</td>
                <td className="px-3 py-2 text-muted">{t.evidence}</td>
                <td className="px-3 py-2 text-muted">{t.rollback ?? "None"}</td>
                <td className="px-3 py-2">
                  <Badge tone={t.adapter_available ? "ok" : "warn"}>{t.adapter_available ? "Available" : "Not in this build"}</Badge>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="mt-4 text-xs text-muted">Database: {status?.db_path}</p>
    </div>
  );
}
