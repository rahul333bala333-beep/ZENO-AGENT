import { useEffect, useState } from "react";
import type { Grant } from "@zeno/contracts";
import { Badge, Button, Card, SectionTitle, Switch } from "@/components/ui/primitives";
import { zeno } from "@/lib/zeno";

const APPS = [
  { id: "notepad", name: "Notepad", adapter: true, note: "Open a new note, type into it, verify, arrange its window." },
  { id: "calculator", name: "Calculator", adapter: false, note: "No qualified adapter in this build." },
  { id: "vscode", name: "VS Code", adapter: false, note: "No qualified adapter in this build." },
];

export function PermissionsView({ onChanged }: { onChanged: () => void }) {
  const [grants, setGrants] = useState<Grant[]>([]);
  const [memory, setMemory] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = () => zeno.grants().then(setGrants).catch((e) => setError(String(e)));
  useEffect(() => {
    load();
  }, []);

  const has = (id: string) => grants.some((g) => g.scope_kind === "app" && g.scope_value === id);

  return (
    <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-10 py-8">
      <SectionTitle hint="ZENO acts only inside apps and folders you select here. Changes take effect immediately and cancel pending approvals.">
        Permissions
      </SectionTitle>
      {error && <p className="mb-3 text-sm text-bad">{error}</p>}
      <h3 className="mb-2 font-semibold">Apps</h3>
      <ul className="mb-8 space-y-2">
        {APPS.map((a) => (
          <li key={a.id}>
            <Card className="flex items-center gap-4 p-4">
              <div className="flex-1">
                <div className="font-semibold">{a.name}</div>
                <div className="text-sm text-muted">{a.note}</div>
              </div>
              {!a.adapter && <Badge tone="warn">Unavailable</Badge>}
              <Switch
                label={`Allow ZENO to use ${a.name}`}
                checked={has(a.id)}
                disabled={!a.adapter}
                onCheckedChange={async (v) => {
                  try {
                    await zeno.setGrant("app", a.id, v);
                    await load();
                    onChanged();
                  } catch (e) {
                    setError(String(e));
                  }
                }}
              />
            </Card>
          </li>
        ))}
      </ul>

      <h3 className="mb-2 font-semibold">Always requires you</h3>
      <Card className="mb-8 p-4 text-sm text-muted">
        Overwriting, deleting or moving files, changing settings, installing software, running project code, submitting forms, sending
        messages and restarting need your review in this window. Voice alone can never approve them. Passwords, one-time codes,
        payments, Windows elevation and security prompts are always handed back to you.
      </Card>

      <h3 className="mb-2 font-semibold">What do you remember?</h3>
      <Card className="p-4 text-sm">
        <div className="flex gap-2">
          <Button size="sm" onClick={async () => setMemory(JSON.stringify(await zeno.exportMemory(), null, 2))}>
            Show and export
          </Button>
          {memory && (
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                const blob = new Blob([memory], { type: "application/json" });
                const a = document.createElement("a");
                a.href = URL.createObjectURL(blob);
                a.download = "zeno-memory.json";
                a.click();
                URL.revokeObjectURL(a.href);
              }}
            >
              Save as file
            </Button>
          )}
        </div>
        {memory && <pre className="mt-3 max-h-72 overflow-auto rounded-lg bg-bg p-3 text-xs text-muted">{memory}</pre>}
      </Card>
    </div>
  );
}
