import { AlertTriangle, Ban, CheckCircle2, Circle, Hand, Loader2, Pause, Play, Square, XCircle } from "lucide-react";
import type { StepStatus } from "@zeno/contracts";
import type { ActiveTask } from "@/lib/store";
import { Badge, Button } from "@/components/ui/primitives";
import { cn } from "@/lib/utils";

const STEP_ICON: Record<StepStatus, { icon: typeof Circle; tone: string; word: string }> = {
  verified: { icon: CheckCircle2, tone: "text-ok", word: "Verified" },
  unverified: { icon: AlertTriangle, tone: "text-warn", word: "Unverified" },
  failed: { icon: XCircle, tone: "text-bad", word: "Failed" },
  refused: { icon: Ban, tone: "text-bad", word: "Refused" },
  cancelled: { icon: Ban, tone: "text-muted", word: "Cancelled" },
  handed_back: { icon: Hand, tone: "text-warn", word: "Your turn" },
  skipped: { icon: Circle, tone: "text-muted", word: "Skipped" },
};

const FINAL_TONE: Record<string, "ok" | "warn" | "bad" | "neutral" | "gold"> = {
  Verified: "ok",
  Partial: "warn",
  Unverified: "warn",
  Failed: "bad",
  Cancelled: "neutral",
};

export function TaskCard({
  task,
  busy,
  paused,
  onPause,
  onResume,
  onStop,
}: {
  task: ActiveTask;
  busy: boolean;
  paused: boolean;
  onPause: () => void;
  onResume: () => void;
  onStop: () => void;
}) {
  const done = Object.keys(task.steps).length;
  const total = Math.max(task.plan.length, done);
  return (
    <section aria-label="Current task" className="rounded-2xl border border-line bg-surface/70 p-4 backdrop-blur">
      <div className="flex items-center gap-3">
        <div className="min-w-0 flex-1">
          <div className="text-xs uppercase tracking-wider text-muted">
            {task.target ? `${task.target.app} · current target` : "Current task"}
          </div>
          <div className="truncate text-sm text-text">
            {busy ? `Step ${Math.min(done + 1, total)} of ${total}` : `${done} of ${total} steps`}
          </div>
        </div>
        {!busy && <Badge tone={FINAL_TONE[task.label] ?? "neutral"}>{task.label}</Badge>}
        {busy && (
          <div className="flex gap-2">
            {paused ? (
              <Button size="sm" variant="outline" onClick={onResume}>
                <Play className="h-3.5 w-3.5" /> Resume
              </Button>
            ) : (
              <Button size="sm" variant="outline" onClick={onPause}>
                <Pause className="h-3.5 w-3.5" /> Pause
              </Button>
            )}
            <Button size="sm" variant="stop" onClick={onStop}>
              <Square className="h-3 w-3 fill-current" /> Stop
            </Button>
          </div>
        )}
      </div>
      <ol className="mt-3 space-y-1.5">
        {task.plan.map((p) => {
          const r = task.steps[p.ordinal];
          const meta = r ? STEP_ICON[r.status] : null;
          const running = !r && busy && p.ordinal === done + 1 && !paused;
          const Icon = meta ? meta.icon : running ? Loader2 : Circle;
          return (
            <li key={p.ordinal} className="flex items-start gap-2.5 text-sm">
              <Icon
                aria-hidden
                className={cn("mt-0.5 h-4 w-4 shrink-0", meta ? meta.tone : running ? "animate-spin text-gold-ink" : "text-muted/60")}
              />
              <div className="min-w-0">
                <span className={cn(r ? "text-text" : "text-muted")}>{p.summary}</span>
                <span className="sr-only">{meta ? ` — ${meta.word}` : running ? " — in progress" : " — queued"}</span>
                {r && r.status !== "verified" && <div className="text-xs text-muted">{r.observation}</div>}
                {r?.diff && (
                  <div className="text-xs text-warn">
                    Expected {r.diff.expected_len} characters, found {r.diff.actual_len}; first difference at {r.diff.first_difference_at + 1}.
                  </div>
                )}
              </div>
            </li>
          );
        })}
      </ol>
    </section>
  );
}
