// The Everyday PC Controls switch. Turning it on takes two steps: see what it
// covers, then confirm that list. The confirmation carries the list's digest,
// so it can't approve anything the owner didn't see.
import { useEffect, useState } from "react";
import { Button, Switch } from "@/components/ui/primitives";
import { zeno, type EverydayReport } from "@/lib/zeno";

const pretty = (id: string) => id.replace(/-/g, " ").replace(/\b\w/g, (c) => c.toUpperCase());

export function EverydayCard({ place, onChanged }: { place: "setup" | "permissions"; onChanged: () => void }) {
  const [plan, setPlan] = useState<EverydayReport | null>(null);
  const [asking, setAsking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const load = () => zeno.everydayPlan().then(setPlan).catch((e) => setError(String(e)));
  useEffect(() => {
    void load();
  }, []);

  const apply = async (on: boolean) => {
    setError(null);
    try {
      setPlan(await zeno.setEverydayControls(on, plan?.digest, place));
      setAsking(false);
      onChanged();
    } catch (e) {
      setError(String(e));
      await load();
    }
  };

  const enabled = !!plan?.enabled;
  return (
    <div className="rounded-xl border border-line p-4 text-sm">
      <div className="flex items-center gap-4">
        <div className="flex-1">
          <div className="font-semibold">Everyday PC Controls</div>
          <p className="text-muted">
            Lets ZENO open and arrange {plan ? `${plan.apps.length} everyday apps` : "everyday apps"} on this PC and use sound, media, brightness, device and
            system status without asking each time.
          </p>
        </div>
        <Switch
          label="Everyday PC Controls"
          checked={enabled}
          disabled={!plan}
          onCheckedChange={(v) => {
            if (v) setAsking(true);
            else void apply(false);
          }}
        />
      </div>

      {(asking || (enabled && plan && plan.new_apps.length > 0)) && plan && (
        <div className="mt-3 rounded-lg border border-gold/60 p-3" role="group" aria-label="Confirm Everyday PC Controls">
          {enabled ? (
            <p>
              New since you turned this on: {plan.new_apps.map(pretty).join(", ")}. They stay off until you add them.
            </p>
          ) : (
            <>
              <p className="font-semibold">Turn on for these {plan.apps.length} apps?</p>
              <p className="scroll-thin mt-1 max-h-24 overflow-y-auto text-xs text-muted">{plan.apps.map(pretty).join(", ")}</p>
            </>
          )}
          <p className="mt-2 text-xs text-muted">
            Not included: your folders, screen reading, clipboard, websites, calendar, email, microphone and cloud AI. Each has its own switch. Moving or deleting
            files, running code, sending and restarting still ask you every time.
          </p>
          <div className="mt-3 flex gap-2">
            <Button size="sm" variant="gold" onClick={() => void apply(true)}>
              {enabled ? `Allow ${plan.new_apps.length} new app${plan.new_apps.length === 1 ? "" : "s"}` : "Turn on"}
            </Button>
            {!enabled && (
              <Button size="sm" variant="ghost" onClick={() => setAsking(false)}>
                Cancel
              </Button>
            )}
          </div>
        </div>
      )}

      {plan && plan.excluded.length > 0 && <p className="mt-2 text-xs text-muted">Left out because you removed them: {plan.excluded.map(pretty).join(", ")}.</p>}
      {plan && plan.sensitive_skipped.length > 0 && (
        <p className="mt-1 text-xs text-muted">Left out as sensitive: {plan.sensitive_skipped.length} apps. You can allow them one by one in Permissions.</p>
      )}
      {plan && plan.kept_from_older.length > 0 && (
        <p className="mt-1 text-xs text-warn">
          Also still allowed from version 0.3.0: {plan.kept_from_older.map((k) => k.replace(/^(folder|connector):/, "").replace("screen_reading", "screen reading")).join(", ")}. Remove any you don&apos;t want in
          Permissions.
        </p>
      )}
      {plan?.chosen && <p className="mt-1 text-xs text-muted">Turned on {plan.chosen.replace(/T(\d\d:\d\d).*Z, /, " at $1 UTC, from ")}.</p>}
      {error && (
        <p role="alert" className="mt-2 text-bad">
          {error}
        </p>
      )}
    </div>
  );
}
