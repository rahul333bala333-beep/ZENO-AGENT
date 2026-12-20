import { useEffect, useState } from "react";
import type { StepRow, TaskRow } from "@zeno/contracts";
import { Badge, Button, Card, SectionTitle } from "@/components/ui/primitives";
import { zeno } from "@/lib/zeno";
import { timeAgo } from "@/lib/utils";

const LABEL: Record<string, { word: string; tone: "ok" | "warn" | "bad" | "neutral" | "gold" }> = {
  succeeded: { word: "Verified", tone: "ok" },
  partial: { word: "Partial", tone: "warn" },
  unverified: { word: "Unverified", tone: "warn" },
  interrupted: { word: "Interrupted", tone: "warn" },
  failed: { word: "Failed", tone: "bad" },
  cancelled: { word: "Cancelled", tone: "neutral" },
};

export function HistoryView({ refreshKey }: { refreshKey: number }) {
  const [tasks, setTasks] = useState<TaskRow[]>([]);
  const [open, setOpen] = useState<string | null>(null);
  const [steps, setSteps] = useState<StepRow[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);

  useEffect(() => {
    zeno.tasks(200).then(setTasks).catch((e) => setError(String(e)));
  }, [refreshKey]);

  useEffect(() => {
    if (open) zeno.steps(open).then(setSteps).catch(() => setSteps([]));
  }, [open, refreshKey]);

  return (
    <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-10 py-8">
      <div className="flex items-start justify-between">
        <SectionTitle hint="Redacted summaries kept for 7 days. Typed text and audio are never stored.">Task history</SectionTitle>
        {confirmClear ? (
          <div className="flex items-center gap-2 text-sm">
            <span className="text-muted">Delete all history and its undo data?</span>
            <Button
              size="sm"
              variant="danger"
              onClick={async () => {
                await zeno.clearHistory();
                setConfirmClear(false);
                setTasks([]);
              }}
            >
              Delete
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setConfirmClear(false)}>
              Keep
            </Button>
          </div>
        ) : (
          <Button size="sm" variant="outline" onClick={() => setConfirmClear(true)} disabled={!tasks.length}>
            Clear history
          </Button>
        )}
      </div>
      {error && <p className="text-sm text-bad">{error}</p>}
      {!tasks.length && !error && <p className="text-muted">No tasks yet.</p>}
      <ul className="space-y-2">
        {tasks.map((t) => {
          const l = LABEL[t.state] ?? { word: t.state, tone: "neutral" as const };
          return (
            <li key={t.id}>
              <Card className="p-0">
                <button className="flex w-full items-center gap-4 px-4 py-3 text-left" onClick={() => setOpen(open === t.id ? null : t.id)} aria-expanded={open === t.id}>
                  <Badge tone={l.tone}>{l.word}</Badge>
                  <div className="min-w-0 flex-1">
                    <div className="truncate">{t.summary}</div>
                    <div className="truncate text-sm text-muted">{t.result_text}</div>
                  </div>
                  <span className="text-xs text-muted">{t.source}</span>
                  <span className="w-24 text-right text-xs text-muted">{timeAgo(t.started_at)}</span>
                </button>
                {open === t.id && (
                  <ol className="space-y-1 border-t border-line px-4 py-3 text-sm">
                    {steps.map((s) => (
                      <li key={s.id} className="grid grid-cols-[2rem_15rem_7rem_1fr] gap-2">
                        <span className="text-muted">{s.ordinal}.</span>
                        <code className="text-xs text-text">{s.tool}</code>
                        <span className={s.status === "verified" ? "text-ok" : "text-warn"}>{s.status}</span>
                        <span className="text-muted">
                          {s.evidence}
                          {s.error_code ? ` (${s.error_code})` : ""}
                        </span>
                      </li>
                    ))}
                  </ol>
                )}
              </Card>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
