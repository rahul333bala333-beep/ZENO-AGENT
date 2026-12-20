// Compact floating assistant (SOP p. 13): app name, current step, Pause and
// Stop, in a small always-on-top window that never takes focus. It mirrors
// the main window's state; it can't approve reviews (only open ZENO).
import { Pause, Play, Square, ShieldAlert } from "lucide-react";
import { useEffect, useState } from "react";
import emblem from "@/assets/brand/zeno-emblem.png";
import { onOverlayState, zeno, type OverlayState } from "@/lib/zeno";
import { cn } from "@/lib/utils";

const DOT: Record<string, string> = {
  idle: "bg-muted",
  listening: "bg-gold animate-pulse",
  thinking: "bg-gold/70",
  executing: "bg-gold",
  speaking: "bg-gold animate-pulse",
};

export function Overlay() {
  const [s, setS] = useState<OverlayState | null>(null);
  useEffect(() => {
    document.documentElement.classList.add("overlay-root");
    const p = onOverlayState(setS);
    return () => {
      p.then((f) => f());
    };
  }, []);

  return (
    <div className="flex h-full select-none items-center gap-3 border border-line-strong bg-bg px-3 text-text" data-tauri-drag-region>
      <img src={emblem} alt="ZENO" className="brand-raster h-8 w-8" draggable={false} data-tauri-drag-region />
      <div className="min-w-0 flex-1" data-tauri-drag-region>
        <div className="flex items-center gap-2 text-sm font-semibold" aria-live="polite">
          <span className={cn("h-2 w-2 rounded-full", DOT[s?.robot ?? "idle"])} aria-hidden />
          {s?.label ?? "Idle"}
          {s?.app && <span className="truncate font-normal text-muted">· {s.app}</span>}
        </div>
        {s?.review ? (
          <button className="mt-1 flex items-center gap-1 text-xs text-gold-ink underline" onClick={() => void zeno.showMain()}>
            <ShieldAlert className="h-3.5 w-3.5" aria-hidden /> Review needed: {s.review}
          </button>
        ) : (
          <div className="mt-0.5 truncate text-xs text-muted">{s?.step ?? (s?.listening ? "Listening…" : "Ready")}</div>
        )}
      </div>
      {s?.busy && (
        <button
          aria-label={s.paused ? "Resume" : "Pause"}
          title={s.paused ? "Resume" : "Pause"}
          className="grid h-9 w-9 place-items-center rounded-full border border-line-strong hover:bg-surface-2"
          onClick={() => void (s.paused ? zeno.resume() : zeno.pause())}
        >
          {s.paused ? <Play className="h-4 w-4" /> : <Pause className="h-4 w-4" />}
        </button>
      )}
      <button
        aria-label="Stop everything"
        title="Stop everything"
        className="grid h-9 w-9 place-items-center rounded-full border border-gold/60 hover:bg-gold hover:text-on-gold"
        onClick={() => void zeno.stopAll()}
      >
        <Square className="h-4 w-4 fill-current" />
      </button>
    </div>
  );
}
