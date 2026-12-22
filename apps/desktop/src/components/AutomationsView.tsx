// Routines (saved after a reviewed dry run) and background jobs. A routine
// can never expand its own permissions: each step is checked again when it runs.
import { useEffect, useState } from "react";
import type { JobRow, RoutineRow } from "@zeno/contracts";
import { Trash2 } from "lucide-react";
import { Badge, Button, Card, SectionTitle, Switch } from "@/components/ui/primitives";
import { SubTabs } from "@/components/ui/SubTabs";
import { NotificationsView } from "@/components/NotificationsView";
import { RoutineEditor } from "@/components/RoutineEditor";
import type { JobView } from "@/lib/store";
import { zeno, type ScheduleView } from "@/lib/zeno";

interface Step {
  action: string;
  [k: string]: unknown;
}

function describeStep(s: Step): string {
  const v = (k: string) => (s[k] === undefined || s[k] === null ? "" : String(s[k]));
  switch (s.action) {
    case "open_app":
      return `Open ${v("app")}`;
    case "switch_app":
      return `Switch to ${v("app")}`;
    case "snap":
      return `Snap ${typeof s.target === "object" ? JSON.stringify(s.target) : v("target")} ${s.left ? "left" : "right"}`;
    case "open_site":
      return `Open ${v("site")}`;
    case "open_project":
      return `Open project ${v("name")}`;
    case "volume":
      return s.set != null ? `Volume ${v("set")}%` : "Volume";
    case "media":
      return `Media ${v("op")}`;
    default:
      return s.action.replace(/_/g, " ");
  }
}

const STATE_TONE: Record<string, "ok" | "warn" | "bad" | "neutral" | "gold"> = {
  running: "gold",
  succeeded: "ok",
  failed: "bad",
  cancelled: "neutral",
  interrupted: "warn",
  expired: "neutral",
};

export type AutomationsTab = "routines" | "editor" | "notifications";

export function AutomationsView({ liveJobs, refreshKey, tab, onTab, unread }: { liveJobs: Record<string, JobView>; refreshKey: number; tab: AutomationsTab; onTab: (t: AutomationsTab) => void; unread: number }) {
  return (
    <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-10 py-8">
      <SectionTitle hint="Routines, reminders, alerts and background jobs can never expand their own permissions.">Automations</SectionTitle>
      <SubTabs
        label="Automation sections"
        value={tab}
        onChange={onTab}
        tabs={[
          { id: "routines", label: "Routines and jobs" },
          { id: "editor", label: "Routine editor" },
          { id: "notifications", label: "Notifications and alerts", badge: unread },
        ]}
      />
      {tab === "routines" && <RoutinesAndJobs liveJobs={liveJobs} refreshKey={refreshKey} />}
      {tab === "editor" && <RoutineEditor onSaved={() => onTab("routines")} />}
      {tab === "notifications" && <NotificationsView refreshKey={refreshKey} />}
    </div>
  );
}

function RoutinesAndJobs({ liveJobs, refreshKey }: { liveJobs: Record<string, JobView>; refreshKey: number }) {
  const [routines, setRoutines] = useState<RoutineRow[]>([]);
  const [jobs, setJobs] = useState<JobRow[]>([]);
  const [error, setError] = useState<string | null>(null);

  const [schedules, setSchedules] = useState<ScheduleView[]>([]);
  const load = () => {
    zeno.routines().then(setRoutines).catch((e) => setError(String(e)));
    zeno.jobs().then(setJobs).catch(() => setJobs([]));
    zeno.schedules().then(setSchedules).catch(() => setSchedules([]));
  };
  useEffect(load, [refreshKey, Object.keys(liveJobs).length]);

  return (
    <div>
      {error && <p className="mb-3 text-sm text-bad">{error}</p>}

      <h3 className="mb-2 font-semibold">Schedules</h3>
      {schedules.length === 0 ? (
        <Card className="mb-8 p-4 text-sm text-muted">
          None yet. Say “Run work mode every weekday at 9 am”. You review it first; a run that is more than two minutes late (PC asleep, ZENO closed)
          is reported as missed and never run late. Stop one with “stop the work mode schedule”.
        </Card>
      ) : (
        <ul className="mb-8 space-y-2">
          {schedules.map((s) => (
            <li key={s.id}>
              <Card className="p-4 text-sm">
                <div className="font-semibold">“{s.routine}”</div>
                <div className="text-muted">{describeRule(s.rule_json)}</div>
                <div className="text-xs text-muted">
                  {s.active && s.next_run ? `Next: ${new Date(s.next_run).toLocaleString()}` : "Ended"}
                  {s.last_result ? ` · last ${s.last_result}${s.last_run ? ` (${new Date(s.last_run).toLocaleString()})` : ""}` : ""}
                </div>
              </Card>
            </li>
          ))}
        </ul>
      )}

      <h3 className="mb-2 font-semibold">Routines</h3>
      {routines.length === 0 ? (
        <Card className="mb-8 p-4 text-sm text-muted">
          None yet. Say “When I say work mode, open Notepad, Calculator and Edge”. ZENO shows a dry run and saves it only after you approve
          it here. Run it with “start work mode”.
        </Card>
      ) : (
        <ul className="mb-8 space-y-2">
          {routines.map((r) => {
            let steps: Step[] = [];
            try {
              steps = JSON.parse(r.steps_json);
            } catch {
              steps = [];
            }
            return (
              <li key={r.name}>
                <Card className="flex items-start gap-4 p-4">
                  <div className="flex-1">
                    <div className="font-semibold">
                      “{r.name}” <span className="text-xs font-normal text-muted">version {r.version}</span>
                    </div>
                    <ol className="mt-1 list-decimal pl-5 text-sm text-muted">
                      {steps.map((s, i) => (
                        <li key={i}>{describeStep(s)}</li>
                      ))}
                    </ol>
                  </div>
                  <Switch
                    label={`Routine ${r.name} active`}
                    checked={r.active}
                    onCheckedChange={async (v) => {
                      await zeno.setRoutineActive(r.name, v).catch((e) => setError(String(e)));
                      load();
                    }}
                  />
                  <Button
                    size="iconSm"
                    variant="ghost"
                    aria-label={`Delete routine ${r.name}`}
                    onClick={async () => {
                      await zeno.deleteRoutine(r.name).catch((e) => setError(String(e)));
                      load();
                    }}
                  >
                    <Trash2 className="h-4 w-4" />
                  </Button>
                </Card>
              </li>
            );
          })}
        </ul>
      )}

      <h3 className="mb-2 font-semibold">Background jobs</h3>
      <Card className="mb-8 p-4">
        {jobs.length === 0 ? (
          <p className="text-sm text-muted">
            No jobs yet. “Why is my PC slow?” measures for 30 s in the background; an approved “run dev in Stayzy” is tracked until it is
            ready or stops. Jobs never type, click or take focus, and they are marked interrupted after a restart instead of resuming.
          </p>
        ) : (
          <table className="w-full text-left text-sm">
            <thead className="text-muted">
              <tr>
                <th className="py-1">Job</th>
                <th>State</th>
                <th>Last signal</th>
                <th>Started</th>
              </tr>
            </thead>
            <tbody>
              {jobs.map((j) => {
                const live = liveJobs[j.id];
                const state = live?.state ?? j.state;
                return (
                  <tr key={j.id} className="border-t border-line align-top">
                    <td className="py-1.5">{j.title}</td>
                    <td>
                      <Badge tone={STATE_TONE[state] ?? "neutral"}>{state}</Badge>
                    </td>
                    <td className="text-muted">{live?.lastSignal ?? j.last_signal ?? ""}</td>
                    <td className="text-muted">{new Date(j.started_at).toLocaleTimeString()}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
      </Card>

      <h3 className="mb-2 font-semibold">Not in this build</h3>
      <Card className="p-4 text-sm text-muted">
        Recurring schedules for routines (“every weekday at nine”) and file or download watchers are not implemented yet. Reminders and
        opt-in alert rules are: see Notifications and alerts. Alerts only notify; they never act.
      </Card>
    </div>
  );
}

function describeRule(json: string): string {
  try {
    const r = JSON.parse(json) as { days: number[]; hour: number; minute: number; until?: string };
    const names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const d = r.days.length === 7 ? "Every day" : r.days.join() === "0,1,2,3,4" ? "Weekdays" : r.days.join() === "5,6" ? "Weekends" : r.days.map((x) => names[x]).join(", ");
    const t = `${String(r.hour).padStart(2, "0")}:${String(r.minute).padStart(2, "0")}`;
    return `${d} at ${t}${r.until ? ` until ${r.until}` : ""}`;
  } catch {
    return "";
  }
}
