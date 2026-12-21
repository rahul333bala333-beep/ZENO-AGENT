// Notification center, opt-in alert rules and reminders (SOP p. 9).
// Every notice shows what changed, which rule sent it and when it was
// measured. Alert rules only notify: a notice never counts as permission.
import { useEffect, useState } from "react";
import { BellOff, Trash2 } from "lucide-react";
import { Badge, Button, Card, Switch } from "@/components/ui/primitives";
import { zeno, type AlertConfig, type NotificationRow, type ReminderRow } from "@/lib/zeno";

const RULES: { key: keyof AlertConfig; name: string; note: (c: AlertConfig) => string }[] = [
  { key: "battery_low", name: "Low battery", note: (c) => `On battery power below ${c.battery_threshold}%. Once, re-armed after charging above ${c.battery_rearm}%.` },
  { key: "cpu_high", name: "High CPU", note: (c) => `Two readings in a row at or above ${c.cpu_threshold}%. Names the busiest app.` },
  { key: "memory_high", name: "High memory", note: (c) => `Two readings in a row at or above ${c.memory_threshold}%.` },
  { key: "disk_low", name: "Low disk space", note: (c) => `A fixed drive below ${c.disk_free_gb} GB free. Never deletes anything.` },
  { key: "network_down", name: "Network disconnected", note: () => "Two failed connectivity checks after being online." },
  { key: "app_not_responding", name: "App not responding", note: () => "Two failed checks a few seconds apart with the same process. Never closes it." },
];

function NumberField({ label, value, min, max, step = 1, onChange }: { label: string; value: number; min: number; max: number; step?: number; onChange: (v: number) => void }) {
  return (
    <label className="flex items-center justify-between gap-3 text-sm">
      <span>{label}</span>
      <input
        type="number"
        min={min}
        max={max}
        step={step}
        value={value}
        onChange={(e) => onChange(Number(e.target.value))}
        className="h-9 w-24 rounded-lg border border-line-strong bg-bg px-2 text-right tabular-nums"
      />
    </label>
  );
}

function when(iso: string) {
  const d = new Date(iso);
  return isNaN(d.getTime()) ? iso : d.toLocaleString([], { dateStyle: "medium", timeStyle: "short" });
}

export function NotificationsView({ refreshKey }: { refreshKey: number }) {
  const [items, setItems] = useState<NotificationRow[]>([]);
  const [cfg, setCfg] = useState<AlertConfig | null>(null);
  const [reminders, setReminders] = useState<ReminderRow[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  const [text, setText] = useState("");
  const [due, setDue] = useState("");

  const load = () => {
    zeno.notifications(200).then(setItems).catch((e) => setError(String(e)));
    zeno.reminders(false).then(setReminders).catch(() => setReminders([]));
  };
  useEffect(() => {
    load();
    zeno.alerts().then(setCfg).catch((e) => setError(String(e)));
  }, [refreshKey]);
  useEffect(() => {
    // Reading the center marks notices read (after a moment on screen).
    const t = setTimeout(() => void zeno.markNotificationsRead().catch(() => {}), 1500);
    return () => clearTimeout(t);
  }, [items.length]);

  const save = async (next: AlertConfig) => {
    setError(null);
    setCfg(next);
    try {
      const back = await zeno.setAlerts(next);
      setCfg(back);
      setSaved("Saved.");
      setTimeout(() => setSaved(null), 1500);
    } catch (e) {
      setError(String(e));
    }
  };

  const pending = reminders.filter((r) => r.state === "pending").sort((a, b) => a.due_at.localeCompare(b.due_at));
  const past = reminders.filter((r) => r.state !== "pending").slice(0, 10);
  const quietOn = cfg?.quiet_start != null && cfg?.quiet_end != null;

  return (
    <div>
      {error && (
        <p role="alert" className="mb-3 text-sm text-bad">
          {error}
        </p>
      )}
      <div className="grid grid-cols-[1.3fr_1fr] gap-6">
        <section aria-label="Notification center">
          <div className="mb-2 flex items-center">
            <h3 className="font-semibold">Notification center</h3>
            <Button
              size="sm"
              variant="ghost"
              className="ml-auto"
              disabled={!items.length}
              onClick={async () => {
                await zeno.clearNotifications().catch((e) => setError(String(e)));
                load();
              }}
            >
              <Trash2 className="h-4 w-4" /> Clear
            </Button>
          </div>
          {items.length === 0 ? (
            <Card className="p-4 text-sm text-muted">
              No notifications yet. Reminders, finished background jobs and the alert rules you turn on appear here, with the rule and the
              measurement time.
            </Card>
          ) : (
            <ul className="space-y-2">
              {items.map((n) => (
                <li key={n.id}>
                  <Card className={`p-3 ${n.read ? "" : "border-gold/50"}`}>
                    <div className="flex items-center gap-2">
                      <span className="font-semibold">{n.title}</span>
                      {!n.read && <Badge tone="gold">New</Badge>}
                      {n.queued && <Badge tone="neutral">Held for quiet hours</Badge>}
                      <span className="ml-auto text-xs text-muted">{when(n.created_at)}</span>
                    </div>
                    <p className="mt-1 text-sm">{n.body}</p>
                    <p className="mt-1 text-xs text-muted">
                      Why: {n.source} · measured {when(n.measured_at)}
                    </p>
                  </Card>
                </li>
              ))}
            </ul>
          )}
        </section>

        <section aria-label="Alert rules and reminders" className="space-y-6">
          <div>
            <div className="mb-2 flex items-center">
              <h3 className="font-semibold">Alert rules</h3>
              {saved && <span className="ml-2 text-xs text-ok">{saved}</span>}
            </div>
            <Card className="divide-y divide-line">
              {cfg &&
                RULES.map((r) => (
                  <div key={r.key} className="flex items-start gap-3 p-3">
                    <div className="flex-1">
                      <div className="text-sm font-semibold">{r.name}</div>
                      <div className="text-xs text-muted">{r.note(cfg)}</div>
                    </div>
                    <Switch label={`${r.name} alerts`} checked={Boolean(cfg[r.key])} onCheckedChange={(v) => void save({ ...cfg, [r.key]: v })} />
                  </div>
                ))}
              {cfg && (
                <div className="space-y-2 p-3">
                  <NumberField label="Battery below (%)" value={cfg.battery_threshold} min={5} max={90} onChange={(v) => void save({ ...cfg, battery_threshold: v })} />
                  <NumberField label="CPU at or above (%)" value={cfg.cpu_threshold} min={50} max={100} onChange={(v) => void save({ ...cfg, cpu_threshold: v })} />
                  <NumberField label="Memory at or above (%)" value={cfg.memory_threshold} min={50} max={100} onChange={(v) => void save({ ...cfg, memory_threshold: v })} />
                  <NumberField label="Disk free below (GB)" value={cfg.disk_free_gb} min={1} max={500} onChange={(v) => void save({ ...cfg, disk_free_gb: v })} />
                  <NumberField label="Repeat warnings after (min)" value={cfg.cooldown_min} min={1} max={1440} onChange={(v) => void save({ ...cfg, cooldown_min: v })} />
                  <NumberField label="Check every (s)" value={cfg.interval_s} min={10} max={600} step={5} onChange={(v) => void save({ ...cfg, interval_s: v })} />
                  <div className="flex items-center justify-between gap-3 pt-1 text-sm">
                    <span className="flex items-center gap-2">
                      <BellOff className="h-4 w-4 text-muted" aria-hidden /> Quiet hours
                    </span>
                    <Switch
                      label="Quiet hours"
                      checked={quietOn}
                      onCheckedChange={(v) => void save({ ...cfg, quiet_start: v ? 22 : null, quiet_end: v ? 7 : null })}
                    />
                  </div>
                  {quietOn && (
                    <div className="flex gap-3">
                      <NumberField label="From (hour)" value={cfg.quiet_start ?? 22} min={0} max={23} onChange={(v) => void save({ ...cfg, quiet_start: v })} />
                      <NumberField label="To (hour)" value={cfg.quiet_end ?? 7} min={0} max={23} onChange={(v) => void save({ ...cfg, quiet_end: v })} />
                    </div>
                  )}
                  <p className="text-xs text-muted">
                    During quiet hours notices are recorded here without sound or a popup. Stop, capture and permission indicators stay
                    visible. Say “why did you tell me?” or “disable that alert” after any notice.
                  </p>
                </div>
              )}
            </Card>
          </div>

          <div>
            <h3 className="mb-2 font-semibold">Reminders</h3>
            <Card className="p-3">
              <form
                className="flex flex-wrap gap-2"
                onSubmit={async (e) => {
                  e.preventDefault();
                  setError(null);
                  if (!text.trim() || !due) return;
                  try {
                    await zeno.createReminder(text.trim(), new Date(due).toISOString());
                    setText("");
                    setDue("");
                    load();
                  } catch (err) {
                    setError(String(err));
                  }
                }}
              >
                <input value={text} onChange={(e) => setText(e.target.value)} placeholder="Reminder text" aria-label="Reminder text" className="h-9 min-w-0 flex-1 rounded-lg border border-line-strong bg-bg px-2 text-sm" />
                <input type="datetime-local" value={due} onChange={(e) => setDue(e.target.value)} aria-label="Reminder time" className="h-9 rounded-lg border border-line-strong bg-bg px-2 text-sm" />
                <Button size="sm" variant="gold" type="submit" disabled={!text.trim() || !due}>
                  Add
                </Button>
              </form>
              <p className="mt-2 text-xs text-muted">Or say “remind me in ten minutes to stretch” / “remind me at 5 pm to call the client”.</p>
              <ul className="mt-3 space-y-1 text-sm">
                {pending.length === 0 && <li className="text-muted">No pending reminders.</li>}
                {pending.map((r) => (
                  <li key={r.id} className="flex items-center gap-2">
                    <span className="tabular-nums text-gold-ink">{when(r.due_at)}</span>
                    <span className="min-w-0 flex-1 truncate">{r.text}</span>
                    <Button
                      size="iconSm"
                      variant="ghost"
                      aria-label={`Cancel reminder ${r.text}`}
                      onClick={async () => {
                        await zeno.cancelReminder(r.id).catch((e) => setError(String(e)));
                        load();
                      }}
                    >
                      <Trash2 className="h-4 w-4" />
                    </Button>
                  </li>
                ))}
              </ul>
              {past.length > 0 && (
                <ul className="mt-3 space-y-1 border-t border-line pt-2 text-xs text-muted">
                  {past.map((r) => (
                    <li key={r.id}>
                      {when(r.due_at)} · {r.text} · <Badge tone={r.state === "missed" ? "warn" : "neutral"}>{r.state}</Badge>
                    </li>
                  ))}
                </ul>
              )}
            </Card>
          </div>
        </section>
      </div>
    </div>
  );
}
