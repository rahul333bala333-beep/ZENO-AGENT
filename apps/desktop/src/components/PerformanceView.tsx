// Live performance and device status from real Windows telemetry only.
// Nothing is estimated: a missing reading is shown as "not reported". Polling
// stops while this page is hidden or ZENO is minimized (no background cost).
import { useEffect, useRef, useState } from "react";
import { BatteryMedium, Bluetooth, Cpu, MemoryStick, MonitorCog, Wifi } from "lucide-react";
import { Badge, Button, Card } from "@/components/ui/primitives";
import { zeno, type DeviceStatus, type SystemSnapshot } from "@/lib/zeno";

function Meter({ label, value, max = 100, unit = "%", icon }: { label: string; value: number | null; max?: number; unit?: string; icon: React.ReactNode }) {
  const pct = value === null ? 0 : Math.max(0, Math.min(100, (value / max) * 100));
  const tone = pct >= 90 ? "bg-bad" : pct >= 75 ? "bg-warn" : "bg-gold";
  return (
    <Card className="p-4">
      <div className="flex items-center gap-2 text-sm text-muted">
        {icon}
        {label}
      </div>
      <div className="mt-1 text-2xl font-semibold tabular-nums">{value === null ? "—" : `${value.toFixed(unit === "%" ? 0 : 1)}${unit === "%" ? "%" : ` ${unit}`}`}</div>
      <div className="mt-2 h-1.5 overflow-hidden rounded-full bg-surface-2" role="meter" aria-label={label} aria-valuenow={value ?? undefined} aria-valuemin={0} aria-valuemax={max}>
        <div className={`h-full ${tone} transition-[width] duration-500`} style={{ width: `${pct}%` }} />
      </div>
    </Card>
  );
}

function usePageVisible() {
  const [v, setV] = useState(!document.hidden);
  useEffect(() => {
    const on = () => setV(!document.hidden);
    document.addEventListener("visibilitychange", on);
    return () => document.removeEventListener("visibilitychange", on);
  }, []);
  return v;
}

export function PerformanceView() {
  const [snap, setSnap] = useState<SystemSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [baseline, setBaseline] = useState<{ at: number; s: SystemSnapshot } | null>(null);
  const [live, setLive] = useState(true);
  const visible = usePageVisible();
  const busy = useRef(false);

  useEffect(() => {
    if (!live || !visible) return;
    let stop = false;
    const tick = async () => {
      if (busy.current) return;
      busy.current = true;
      try {
        const s = await zeno.snapshot(1000);
        if (!stop) {
          setSnap(s);
          setError(null);
        }
      } catch (e) {
        if (!stop) setError(String(e));
      } finally {
        busy.current = false;
      }
    };
    void tick();
    const t = setInterval(tick, 3000);
    return () => {
      stop = true;
      clearInterval(t);
    };
  }, [live, visible]);

  const memPct = snap && snap.memory_total_mb ? (snap.memory_used_mb * 100) / snap.memory_total_mb : null;
  const fixed = (snap?.disks ?? []).filter((d) => d.total_gb > 0);
  const delta = (a: number, b: number, unit: string) => {
    const d = b - a;
    return `${d >= 0 ? "+" : ""}${d.toFixed(unit === "%" ? 0 : 0)}${unit}`;
  };

  return (
    <div>
      <div className="mb-3 flex items-center gap-2">
        <h3 className="font-semibold">Performance</h3>
        <Badge tone={live && visible ? "ok" : "neutral"}>{live && visible ? "Live, every 3 s" : "Paused"}</Badge>
        <div className="ml-auto flex gap-2">
          <Button size="sm" onClick={() => setLive((l) => !l)}>
            {live ? "Pause" : "Resume"}
          </Button>
          <Button size="sm" disabled={!snap} onClick={() => snap && setBaseline({ at: Date.now(), s: snap })}>
            Take baseline
          </Button>
        </div>
      </div>
      {error && <p className="mb-3 text-sm text-bad">{error}</p>}
      <div className="mb-4 grid grid-cols-4 gap-3">
        <Meter label="CPU" value={snap ? snap.cpu : null} icon={<Cpu className="h-4 w-4" />} />
        <Meter label={`Memory${snap ? ` (${(snap.memory_total_mb / 1024).toFixed(1)} GB)` : ""}`} value={memPct} icon={<MemoryStick className="h-4 w-4" />} />
        <Meter label={snap?.gpu ? `GPU · ${snap.gpu.name}` : "GPU"} value={snap?.gpu ? snap.gpu.utilization : null} icon={<MonitorCog className="h-4 w-4" />} />
        <Meter label={snap?.on_battery ? "Battery (on battery)" : "Battery"} value={snap?.battery_percent ?? null} icon={<BatteryMedium className="h-4 w-4" />} />
      </div>
      {snap && !snap.gpu && <p className="-mt-2 mb-3 text-xs text-muted">GPU: no telemetry reported (NVIDIA nvidia-smi only). Nothing is estimated.</p>}
      {snap?.gpu && (
        <p className="-mt-2 mb-3 text-xs text-muted">
          GPU memory {snap.gpu.memory_used_mb} / {snap.gpu.memory_total_mb} MB{snap.gpu.temperature_c != null ? ` · ${snap.gpu.temperature_c} °C` : " · temperature not reported"}
        </p>
      )}

      <div className="mb-4 grid grid-cols-2 gap-3">
        <Card className="p-4">
          <h4 className="mb-2 text-sm font-semibold">Busiest apps (CPU, last second)</h4>
          <table className="w-full text-sm">
            <tbody>
              {(snap?.top_cpu ?? []).slice(0, 6).map((p) => (
                <tr key={`c${p.pid}`} className="border-t border-line">
                  <td className="py-1">{p.name}</td>
                  <td className="text-right tabular-nums">{p.cpu.toFixed(1)}%</td>
                  <td className="text-right tabular-nums text-muted">{p.memory_mb} MB</td>
                </tr>
              ))}
            </tbody>
          </table>
        </Card>
        <Card className="p-4">
          <h4 className="mb-2 text-sm font-semibold">Most memory</h4>
          <table className="w-full text-sm">
            <tbody>
              {(snap?.top_memory ?? []).slice(0, 6).map((p) => (
                <tr key={`m${p.pid}`} className="border-t border-line">
                  <td className="py-1">{p.name}</td>
                  <td className="text-right tabular-nums">{p.memory_mb} MB</td>
                </tr>
              ))}
            </tbody>
          </table>
        </Card>
      </div>

      <Card className="mb-4 p-4">
        <h4 className="mb-2 text-sm font-semibold">Storage</h4>
        <ul className="grid grid-cols-3 gap-3 text-sm">
          {fixed.map((d) => {
            const used = d.total_gb - d.free_gb;
            const pct = (used * 100) / d.total_gb;
            return (
              <li key={d.drive}>
                <div className="flex justify-between">
                  <span className="font-semibold">{d.drive}</span>
                  <span className="tabular-nums text-muted">{d.free_gb.toFixed(1)} GB free of {d.total_gb.toFixed(0)} GB</span>
                </div>
                <div className="mt-1 h-1.5 overflow-hidden rounded-full bg-surface-2">
                  <div className={`h-full ${pct > 90 ? "bg-bad" : "bg-gold"}`} style={{ width: `${pct}%` }} />
                </div>
              </li>
            );
          })}
        </ul>
        {snap && <p className="mt-2 text-xs text-muted">Uptime {snap.uptime_h.toFixed(1)} h · {snap.logical_cpus} logical CPUs</p>}
      </Card>

      {baseline && snap && (
        <Card className="mb-4 p-4">
          <h4 className="mb-1 text-sm font-semibold">Before and after</h4>
          <p className="mb-2 text-xs text-muted">Baseline taken {new Date(baseline.at).toLocaleTimeString()}. Both columns are measurements; differences may be normal variation.</p>
          <table className="w-full text-sm">
            <thead className="text-muted">
              <tr>
                <th className="text-left">Measure</th>
                <th className="text-right">Baseline</th>
                <th className="text-right">Now</th>
                <th className="text-right">Change</th>
              </tr>
            </thead>
            <tbody>
              <tr className="border-t border-line">
                <td>CPU</td>
                <td className="text-right tabular-nums">{baseline.s.cpu.toFixed(0)}%</td>
                <td className="text-right tabular-nums">{snap.cpu.toFixed(0)}%</td>
                <td className="text-right tabular-nums">{delta(baseline.s.cpu, snap.cpu, "%")}</td>
              </tr>
              <tr className="border-t border-line">
                <td>Memory used</td>
                <td className="text-right tabular-nums">{baseline.s.memory_used_mb} MB</td>
                <td className="text-right tabular-nums">{snap.memory_used_mb} MB</td>
                <td className="text-right tabular-nums">{delta(baseline.s.memory_used_mb, snap.memory_used_mb, " MB")}</td>
              </tr>
            </tbody>
          </table>
        </Card>
      )}
    </div>
  );
}

export function DevicesView() {
  const [d, setD] = useState<DeviceStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [at, setAt] = useState<number | null>(null);
  const [msg, setMsg] = useState<string | null>(null);
  const load = () => {
    setError(null);
    zeno
      .devices()
      .then((x) => {
        setD(x);
        setAt(Date.now());
      })
      .catch((e) => setError(String(e)));
  };
  useEffect(load, []);
  const settings = async (page: string) => {
    setMsg(null);
    try {
      const o = await zeno.submit(`open ${page} settings`, "typed");
      setMsg(o.reply);
    } catch (e) {
      setMsg(String(e));
    }
  };
  const yn = (v: boolean | null | undefined, yes: string, no: string) => (v == null ? "not reported" : v ? yes : no);

  return (
    <div>
      <div className="mb-3 flex items-center gap-2">
        <h3 className="font-semibold">Devices and network</h3>
        {at && <span className="text-xs text-muted">read {new Date(at).toLocaleTimeString()}</span>}
        <Button size="sm" className="ml-auto" onClick={load}>
          Refresh
        </Button>
      </div>
      {error && <p className="mb-3 text-sm text-bad">{error}</p>}
      {msg && <p className="mb-3 text-sm">{msg}</p>}
      <div className="grid grid-cols-2 gap-3">
        <Card className="p-4">
          <div className="flex items-center gap-2 font-semibold">
            <Wifi className="h-4 w-4" /> Wi-Fi
            <Badge tone={d?.wifi?.connected ? "ok" : "neutral"} className="ml-auto">
              {d?.wifi ? (d.wifi.radio_on === false ? "Off" : d.wifi.connected ? "Connected" : "Not connected") : "No adapter"}
            </Badge>
          </div>
          {d?.wifi?.connected && (
            <p className="mt-2 text-sm">
              {d.wifi.ssid} · {d.wifi.signal ?? "?"}% signal
            </p>
          )}
          {d?.wifi && <p className="mt-1 text-xs text-muted">{d.wifi.adapter}</p>}
          <p className="mt-1 text-sm">Internet: {yn(d?.internet, "reachable", "not reachable")}</p>
          <Button size="sm" className="mt-3" onClick={() => void settings("wifi")}>
            Open Wi-Fi settings
          </Button>
        </Card>
        <Card className="p-4">
          <div className="flex items-center gap-2 font-semibold">
            <Bluetooth className="h-4 w-4" /> Bluetooth
            <Badge tone={d?.bluetooth_on ? "ok" : "neutral"} className="ml-auto">
              {d?.bluetooth_on == null ? "No radio" : d.bluetooth_on ? "On" : "Off"}
            </Badge>
          </div>
          <p className="mt-2 text-sm">{d?.bluetooth_connected.length ? `Connected: ${d.bluetooth_connected.join(", ")}` : "No connected devices reported."}</p>
          <p className="mt-1 text-xs text-muted">Switching devices or the radio happens in Settings; ZENO never claims it changed.</p>
          <Button size="sm" className="mt-3" onClick={() => void settings("bluetooth")}>
            Open Bluetooth settings
          </Button>
        </Card>
        <Card className="p-4">
          <div className="font-semibold">Battery and power</div>
          <p className="mt-2 text-sm">
            {d?.battery_percent == null
              ? "This PC reports no battery."
              : `${d.battery_percent}% · ${d.on_battery ? "on battery" : d.charging ? "plugged in, charging" : "plugged in"}`}
          </p>
          <p className="mt-1 text-sm">Power plan: {d?.power_plan ?? "not reported"}</p>
          <p className="mt-1 text-xs text-muted">Say “switch to the power saver plan”: ZENO shows a review here and can undo it.</p>
          <Button size="sm" className="mt-3" onClick={() => void settings("power")}>
            Open power settings
          </Button>
        </Card>
        <Card className="p-4">
          <div className="font-semibold">Network</div>
          <p className="mt-2 text-sm">Connected to a network: {yn(d?.network_connected, "yes", "no")}</p>
          <p className="mt-1 text-xs text-muted">From Windows' Network List Manager. ZENO's own features keep working offline.</p>
          <Button size="sm" className="mt-3" onClick={() => void settings("network")}>
            Open network settings
          </Button>
        </Card>
      </div>
    </div>
  );
}
