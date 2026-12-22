import { useEffect, useState } from "react";
import type { Catalog, Grant } from "@zeno/contracts";
import { Trash2 } from "lucide-react";
import { Badge, Button, Card, SectionTitle, Switch } from "@/components/ui/primitives";
import { zeno, type EverydayReport, type PluginView } from "@/lib/zeno";

const APP_NOTES: Record<string, string> = {
  notepad: "New notes, typing with exact read-back, dictation, window arrangement.",
  calculator: "Open, switch, press its buttons, read its display.",
  explorer: "Open granted folders.",
  vscode: "Open approved projects; keyboard shortcuts in the editor.",
  antigravity: "Open approved projects (VS Code-based editor).",
  edge: "Open granted sites, web search, back/forward/reload, find on page.",
  chrome: "Open granted sites, web search, back/forward/reload, find on page.",
  paint: "Open and switch.",
};

const CONNECTORS: Record<string, { name: string; note: string }> = {
  audio: { name: "Volume", note: "Read and change the default speaker volume and mute. Undo restores the previous level." },
  media: { name: "Media", note: "Play, pause and skip in the current media session (Spotify, browser, Media Player)." },
  display: { name: "Brightness", note: "Read and change the built-in display's brightness (laptop panels)." },
  system: { name: "System diagnostics", note: "CPU, memory, disk, battery and GPU (only if NVIDIA telemetry exists)." },
  screen_reading: { name: "Screen reading (OCR)", note: "Read the text of an approved app's window, on request, in memory only." },
  clipboard: { name: "Clipboard reading", note: "Read copied text once when you ask. Passwords, codes and app-marked private content are never read out. Nothing is kept." },
  devices: { name: "Devices and network", note: "Read Wi-Fi, Bluetooth, connectivity, battery and the power plan. Changing the power plan always asks in ZENO first and can be undone." },
  power: { name: "Power and session", note: "Lock, sleep, restart or shut down on request. Every request needs your click in ZENO's review panel; apps are never force-closed." },
};

export function PermissionsView({ onChanged }: { onChanged: () => void }) {
  const [grants, setGrants] = useState<Grant[]>([]);
  const [catalog, setCatalog] = useState<Catalog | null>(null);
  const [memory, setMemory] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [folder, setFolder] = useState("");
  const [site, setSite] = useState("");

  const [everyday, setEveryday] = useState<EverydayReport | null>(null);
  const [showAll, setShowAll] = useState(false);
  const load = () => zeno.grants().then(setGrants).catch((e) => setError(String(e)));
  const loadCatalog = () => zeno.catalog().then(setCatalog).catch((e) => setError(String(e)));
  useEffect(() => {
    load();
    loadCatalog();
    zeno.everydayPlan().then(setEveryday).catch(() => {});
  }, []);
  const setPreset = async (on: boolean) => {
    setError(null);
    try {
      setEveryday(await zeno.setEverydayControls(on));
      await load();
      onChanged();
    } catch (e) {
      setError(String(e));
    }
  };
  const apps = (catalog?.apps ?? []).filter((a) => showAll || !a.discovered || has("app", a.id));

  const has = (kind: string, id: string) => grants.some((g) => g.scope_kind === kind && g.scope_value === id);
  const toggle = async (kind: string, value: string, v: boolean) => {
    setError(null);
    try {
      await zeno.setGrant(kind, value, v);
      await load();
      onChanged();
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-10 py-8">
      <SectionTitle hint="ZENO acts only inside apps, folders, sites and capabilities you select here. Changes take effect immediately and cancel pending approvals.">
        Permissions
      </SectionTitle>
      {error && (
        <p role="alert" className="mb-3 text-sm text-bad">
          {error}
        </p>
      )}
      <Card className="mb-8 p-4">
        <div className="flex items-center gap-4">
          <div className="flex-1">
            <div className="font-semibold">Everyday PC Controls</div>
            <p className="text-sm text-muted">
              One switch for routine use: {everyday ? `${everyday.apps.length} everyday apps on this PC` : "everyday apps"}, sound, media, display, devices, system
              status, reading approved windows, and your Desktop, Documents, Downloads, Pictures, Music and Videos. Moving, deleting, running code, sending,
              settings and power still ask you to review each time; passwords and payments are always yours. The clipboard and websites stay manual.
            </p>
            {everyday && everyday.sensitive_skipped.length > 0 && (
              <p className="mt-1 text-xs text-muted">Left out as sensitive (allow them one by one below if you want): {everyday.sensitive_skipped.length} apps.</p>
            )}
          </div>
          <Switch label="Everyday PC Controls" checked={!!everyday?.enabled} onCheckedChange={(v) => void setPreset(v)} />
        </div>
      </Card>

      <div className="mb-2 flex items-center gap-3">
        <h3 className="font-semibold">Apps</h3>
        <button className="text-xs text-muted underline" onClick={() => setShowAll((v) => !v)}>
          {showAll ? "Show allowed and built-in only" : `Show all ${catalog?.apps.length ?? 0} apps on this PC`}
        </button>
        <button
          className="text-xs text-muted underline"
          onClick={() =>
            void zeno
              .refreshApps()
              .then(() => loadCatalog())
              .catch((e) => setError(String(e)))
          }
        >
          Look for new apps
        </button>
      </div>
      <ul className="mb-8 grid grid-cols-2 gap-2">
        {apps.map((a) => (
          <li key={a.id}>
            <Card className="flex h-full items-center gap-4 p-4">
              <div className="flex-1">
                <div className="font-semibold">{a.name}</div>
                <div className="text-sm text-muted">{APP_NOTES[a.id] ?? (a.sensitive ? "Sensitive: never part of Everyday PC Controls" : a.discovered ? "Found on this PC" : "")}</div>
              </div>
              {!a.installed && <Badge tone="warn">Not installed</Badge>}
              <Switch label={`Allow ZENO to use ${a.name}`} checked={has("app", a.id)} disabled={!a.installed && !has("app", a.id)} onCheckedChange={(v) => toggle("app", a.id, v)} />
            </Card>
          </li>
        ))}
      </ul>

      <PluginsSection onChanged={onChanged} />

      <h3 className="mb-2 font-semibold">Capabilities</h3>
      <ul className="mb-8 grid grid-cols-2 gap-2">
        {(catalog?.connectors ?? []).map((c) => (
          <li key={c}>
            <Card className="flex h-full items-center gap-4 p-4">
              <div className="flex-1">
                <div className="font-semibold">{CONNECTORS[c]?.name ?? c}</div>
                <div className="text-sm text-muted">{CONNECTORS[c]?.note}</div>
              </div>
              <Switch label={`Allow ${CONNECTORS[c]?.name ?? c}`} checked={has("connector", c)} onCheckedChange={(v) => toggle("connector", c, v)} />
            </Card>
          </li>
        ))}
      </ul>

      <h3 className="mb-2 font-semibold">Folders</h3>
      <Card className="mb-8 p-4">
        <p className="mb-3 text-sm text-muted">
          ZENO searches, opens and creates folders only inside these. Moving, renaming and deleting always need your review here.
        </p>
        <ul className="mb-3 space-y-1 text-sm">
          {grants
            .filter((g) => g.scope_kind === "folder")
            .map((g) => (
              <li key={g.id} className="flex items-center gap-2">
                <span className="flex-1 truncate font-mono text-xs">{g.scope_value}</span>
                <Button size="iconSm" variant="ghost" aria-label={`Remove ${g.scope_value}`} onClick={() => toggle("folder", g.scope_value, false)}>
                  <Trash2 className="h-4 w-4" />
                </Button>
              </li>
            ))}
        </ul>
        <form
          className="flex gap-2"
          onSubmit={async (e) => {
            e.preventDefault();
            if (!folder.trim()) return;
            await toggle("folder", folder.trim(), true);
            setFolder("");
          }}
        >
          <input value={folder} onChange={(e) => setFolder(e.target.value)} placeholder="C:\Users\you\Documents" aria-label="Folder path to allow" className="h-10 flex-1 rounded-lg border border-line-strong bg-bg px-3 font-mono text-sm" />
          <Button type="submit">Allow folder</Button>
        </form>
      </Card>

      <h3 className="mb-2 font-semibold">Websites</h3>
      <Card className="mb-8 p-4">
        <p className="mb-3 text-sm text-muted">ZENO opens only these sites (and web searches on the search site you allow), in an approved browser. Sign-in is always handed back to you.</p>
        <ul className="mb-3 flex flex-wrap gap-2 text-sm">
          {grants
            .filter((g) => g.scope_kind === "site")
            .map((g) => (
              <li key={g.id} className="flex items-center gap-1 rounded-full border border-line px-3 py-1">
                {g.scope_value}
                <button aria-label={`Remove ${g.scope_value}`} className="text-muted hover:text-text" onClick={() => toggle("site", g.scope_value, false)}>
                  ×
                </button>
              </li>
            ))}
        </ul>
        <form
          className="flex gap-2"
          onSubmit={async (e) => {
            e.preventDefault();
            if (!site.trim()) return;
            await toggle("site", site.trim(), true);
            setSite("");
          }}
        >
          <input value={site} onChange={(e) => setSite(e.target.value)} placeholder="github.com" aria-label="Site to allow" className="h-10 flex-1 rounded-lg border border-line-strong bg-bg px-3 text-sm" />
          <Button type="submit">Allow site</Button>
        </form>
      </Card>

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

function PluginsSection({ onChanged }: { onChanged: () => void }) {
  const [plugins, setPlugins] = useState<PluginView[]>([]);
  const [error, setError] = useState<string | null>(null);
  const load = () => zeno.plugins().then(setPlugins).catch((e) => setError(String(e)));
  useEffect(() => {
    void load();
  }, []);
  return (
    <section className="mb-8">
      <div className="mb-2 flex items-center gap-3">
        <h3 className="font-semibold">Plugins</h3>
        <button className="text-xs text-muted underline" onClick={() => void zeno.openPluginsFolder().catch((e) => setError(String(e)))}>
          Open plugins folder
        </button>
        <button className="text-xs text-muted underline" onClick={() => void zeno.reloadPlugins().then(load).catch((e) => setError(String(e)))}>
          Reload
        </button>
      </div>
      <p className="mb-2 text-xs text-muted">
        Plugins add spoken commands made of ZENO&apos;s own steps. They contain no code, can&apos;t grant themselves anything, and every step still needs your
        permissions and reviews. They stay off until you turn them on.
      </p>
      {error && <p className="mb-2 text-sm text-bad">{error}</p>}
      {plugins.length === 0 && <p className="text-sm text-muted">No plugins installed. Put a folder with a plugin.json in the plugins folder.</p>}
      <ul className="grid grid-cols-2 gap-2">
        {plugins.map((p) => (
          <li key={p.id}>
            <Card className="h-full p-4 text-sm">
              <div className="flex items-center gap-3">
                <div className="flex-1">
                  <div className="font-semibold">
                    {p.name} <span className="font-normal text-muted">{p.version}</span>
                  </div>
                  {p.description && <div className="text-muted">{p.description}</div>}
                </div>
                {!p.healthy && <Badge tone="bad">Problem</Badge>}
                <Switch
                  label={`Enable ${p.name}`}
                  checked={p.enabled}
                  disabled={!p.healthy}
                  onCheckedChange={(v) =>
                    void zeno
                      .setPluginEnabled(p.id, v)
                      .then(() => {
                        void load();
                        onChanged();
                      })
                      .catch((e) => setError(String(e)))
                  }
                />
              </div>
              <ul className="mt-2 space-y-1 text-xs text-muted">
                {p.commands.map((c, i) => (
                  <li key={i}>
                    “{c.phrases[0]}” → {c.steps.join(" · ")}
                  </li>
                ))}
              </ul>
              {p.permissions.length > 0 && (
                <p className="mt-2 text-xs">
                  Needs:{" "}
                  {p.permissions.map((x) => (
                    <span key={x.scope} className={x.granted ? "mr-2 text-ok" : "mr-2 text-warn"}>
                      {x.scope}
                      {x.granted ? " ✓" : " (not allowed)"}
                    </span>
                  ))}
                </p>
              )}
              {p.errors.map((e) => (
                <p key={e} className="mt-1 text-xs text-bad">
                  {e}
                </p>
              ))}
              {p.warnings.map((w) => (
                <p key={w} className="mt-1 text-xs text-warn">
                  {w}
                </p>
              ))}
              {p.last_result && <p className="mt-1 text-xs text-muted">Last run: {p.last_result}</p>}
            </Card>
          </li>
        ))}
      </ul>
    </section>
  );
}
