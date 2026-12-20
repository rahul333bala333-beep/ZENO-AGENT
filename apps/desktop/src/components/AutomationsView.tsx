import { Badge, Card, SectionTitle } from "@/components/ui/primitives";

const PLANNED = [
  { name: "Named routines", detail: "“When I say work mode, open my editor, browser and notes.” Dry run, review, versioned save." },
  { name: "Bounded watchers", detail: "“Tell me when this download finishes.” One target, visible expiry, cancel control." },
  { name: "Schedules", detail: "“Every weekday at nine.” Local time zone, end date, missed runs skipped and reported." },
  { name: "Proactive alerts", detail: "Build done, battery low, disk space, app not responding, meeting soon. Opt-in with cooldown." },
];

export function AutomationsView() {
  return (
    <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-10 py-8">
      <SectionTitle hint="Routines and watchers can never expand their own permissions.">Automations</SectionTitle>
      <Card className="mb-6 p-4 text-sm">
        <Badge tone="warn">Not available in this build</Badge>
        <p className="mt-2 text-muted">
          Routines, watchers, schedules and alerts are Stage 4 of the plan and have not been implemented yet. Nothing runs in the
          background today, and no passive rule can type, click or take focus.
        </p>
      </Card>
      <ul className="grid grid-cols-2 gap-3">
        {PLANNED.map((p) => (
          <li key={p.name}>
            <Card className="h-full p-4 opacity-80">
              <div className="font-semibold">{p.name}</div>
              <div className="mt-1 text-sm text-muted">{p.detail}</div>
            </Card>
          </li>
        ))}
      </ul>
    </div>
  );
}
