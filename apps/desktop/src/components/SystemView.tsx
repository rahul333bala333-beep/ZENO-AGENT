import { useEffect, useState } from "react";
import type { AppStatus, ToolSpecView } from "@zeno/contracts";
import { Badge, Card, SectionTitle } from "@/components/ui/primitives";
import { SubTabs } from "@/components/ui/SubTabs";
import { DevicesView, PerformanceView } from "@/components/PerformanceView";
import { zeno } from "@/lib/zeno";
import { localVoices } from "@/lib/speech";
import { all as allLatency, clear as clearLatency, ignoredCounts, onLatency, reportText, summarize } from "@/lib/latency";

function LatencyCard() {
  const [, setN] = useState(0);
  useEffect(() => onLatency(() => setN((n) => n + 1)), []);
  const rows: Array<[string, Parameters<typeof summarize>[0], number | null]> = [
    ["Speech end → acknowledgement", "ackMs", 1500],
    ["Speech end → transcript", "transcriptMs", null],
    ["End-of-speech wait", "endpointMs", null],
    ["Engine decode", "decodeMs", null],
  ];
  const n = allLatency().length;
  return (
    <Card className="mb-6 p-4">
      <div className="mb-2 flex items-center justify-between">
        <h3 className="font-semibold">Voice latency (this session)</h3>
        <div className="flex gap-2 text-sm">
          <button className="rounded-lg border border-line-strong px-2 py-1 hover:bg-surface-2" onClick={() => void navigator.clipboard.writeText(reportText())}>
            Copy report
          </button>
          <button className="rounded-lg border border-line-strong px-2 py-1 hover:bg-surface-2" onClick={clearLatency}>
            Reset
          </button>
        </div>
      </div>
      {n === 0 ? (
        <p className="text-sm text-muted">No spoken commands measured yet. Timings start at the end of your speech (last voiced audio).</p>
      ) : (
        <table className="w-full text-left text-sm">
          <thead className="text-muted">
            <tr>
              <th className="py-1">Measure</th>
              <th>n</th>
              <th>Median</th>
              <th>p95</th>
              <th>Target</th>
            </tr>
          </thead>
          <tbody>
            {rows.map(([label, key, target]) => {
              const sm = summarize(key);
              const met = target !== null && sm.p95 !== null ? sm.p95 <= target : null;
              return (
                <tr key={key} className="border-t border-line">
                  <td className="py-1">{label}</td>
                  <td>{sm.n}</td>
                  <td className="tabular-nums">{sm.median ?? "–"} ms</td>
                  <td className="tabular-nums">{sm.p95 ?? "–"} ms</td>
                  <td>{target === null ? "" : <Badge tone={met ? "ok" : met === false ? "bad" : "warn"}>{`p95 < ${target / 1000} s`}</Badge>}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      <p className="mt-2 text-sm text-muted">
        Ignored without acting:{" "}
        {Object.entries(ignoredCounts())
          .map(([k, v]) => `${k} ${v}`)
          .join(" · ") || "none"}
      </p>
      <p className="mt-1 text-xs text-muted">Only timings and counts are kept, in memory. No audio or text.</p>
    </Card>
  );
}

const RISK: Record<string, string> = {
  act_within_grant: "Runs on a clear request inside a grant",
  review_locally: "Needs your review in ZENO; voice cannot approve",
  hand_back: "You complete it yourself",
};

export function SystemView({ status, refreshKey }: { status: AppStatus | null; refreshKey: number }) {
  const [tab, setTab] = useState<"overview" | "performance" | "devices">("overview");
  return (
    <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-10 py-8">
      <SectionTitle hint="What this build can do, live performance from Windows telemetry, and device status. Nothing is estimated.">System</SectionTitle>
      <SubTabs
        label="System sections"
        value={tab}
        onChange={setTab}
        tabs={[
          { id: "overview", label: "Overview" },
          { id: "performance", label: "Performance" },
          { id: "devices", label: "Devices" },
        ]}
      />
      {tab === "overview" && <SystemOverview status={status} refreshKey={refreshKey} />}
      {tab === "performance" && <PerformanceView />}
      {tab === "devices" && <DevicesView />}
    </div>
  );
}

function SystemOverview({ status, refreshKey }: { status: AppStatus | null; refreshKey: number }) {
  const [tools, setTools] = useState<ToolSpecView[]>([]);
  useEffect(() => {
    zeno.tools().then(setTools).catch(() => setTools([]));
  }, [refreshKey]);
  const voices = localVoices();

  return (
    <div>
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
          {status?.speech.device && (
            <p className="mt-2 text-xs">
              Device: <strong>{status.speech.device}</strong>
              {status.speech.warm_ms ? ` · loaded and warmed in ${(status.speech.warm_ms / 1000).toFixed(1)} s` : ""}
            </p>
          )}
          {status?.speech.warm_up === "pending" && <p className="mt-2 text-xs text-muted">Loading the model…</p>}
          {status?.speech.gpu_fallback && <p className="mt-2 text-xs text-warn">GPU not used: {status.speech.gpu_fallback}</p>}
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

      <LatencyCard />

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
