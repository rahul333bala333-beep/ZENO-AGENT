// Compact floating assistant (SOP p. 13): app name, current step, Pause and
// Stop, in a small always-on-top window that never takes focus. It mirrors
// the main window's state; it can't approve reviews (only open ZENO).
// Drag it by its body (a native move loop: it never takes focus); the place
// is remembered per display.
import { Check, ChevronDown, ChevronUp, Maximize2, Mic, MicOff, Minus, Pause, Play, Square, ShieldAlert, X } from "lucide-react";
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

type Size = "mini" | "normal" | "expanded";
const savedSize = (): Size => {
  const v = localStorage.getItem("zeno-overlay-size");
  return v === "mini" || v === "expanded" ? v : "normal";
};

export function Overlay() {
  const [s, setS] = useState<OverlayState | null>(null);
  const [size, setSize] = useState<Size>(savedSize);
  useEffect(() => {
    localStorage.setItem("zeno-overlay-size", size);
    void zeno.overlaySize(size).catch(() => {});
  }, [size]);
  useEffect(() => {
    document.documentElement.classList.add("overlay-root");
    const p = onOverlayState(setS);
    return () => {
      p.then((f) => f());
    };
  }, []);

  const small = "grid h-6 w-6 place-items-center rounded text-muted hover:bg-surface-2 hover:text-text";
  return (
    <div
      className="relative flex h-full cursor-grab select-none flex-col border border-line-strong bg-bg px-3 text-text active:cursor-grabbing"
      onMouseDown={(e) => {
        // Buttons keep their clicks; the rest of the panel moves it.
        if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
        e.preventDefault();
        void zeno.overlayDrag().catch(() => {});
      }}
      title="Drag to move"
    >
      <div className={cn("flex items-center gap-3", size === "normal" ? "flex-1" : "h-[58px] shrink-0")}>
      <img src={emblem} alt="ZENO" className="brand-raster h-8 w-8" draggable={false} />
      {size !== "mini" && (
      <div className="min-w-0 flex-1">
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
      )}
      <button
        aria-label={s?.listening ? "Stop listening" : "Listen"}
        title={s?.listening ? "Stop listening" : "Listen"}
        aria-pressed={!!s?.listening}
        className={cn("grid h-9 w-9 place-items-center rounded-full border border-line-strong hover:bg-surface-2", s?.listening && "border-gold bg-gold/15")}
        onClick={() => void zeno.overlayMic()}
      >
        {s?.listening ? <Mic className="h-4 w-4" /> : <MicOff className="h-4 w-4" />}
      </button>
      {s?.busy && size !== "mini" && (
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
      {size === "mini" ? (
        <button aria-label="Show more" title={s?.review ? `Review needed: ${s.review}` : "Show more"} className={cn(small, s?.review && "text-gold")} onClick={() => setSize("normal")}>
          {s?.review ? <ShieldAlert className="h-4 w-4" /> : <Maximize2 className="h-3.5 w-3.5" />}
        </button>
      ) : (
        <div className="flex flex-col">
          <button aria-label="Make it small" title="Make it small" className={small} onClick={() => setSize("mini")}>
            <Minus className="h-3.5 w-3.5" />
          </button>
          <button
            aria-label={size === "expanded" ? "Hide details" : "Show details"}
            title={size === "expanded" ? "Hide details" : "Show details"}
            aria-expanded={size === "expanded"}
            className={small}
            onClick={() => setSize(size === "expanded" ? "normal" : "expanded")}
          >
            {size === "expanded" ? <ChevronUp className="h-3.5 w-3.5" /> : <ChevronDown className="h-3.5 w-3.5" />}
          </button>
        </div>
      )}
      </div>
      {size === "expanded" && (
        <div className="scroll-thin min-h-0 flex-1 overflow-y-auto border-t border-line py-2 text-xs">
          {s?.steps && s.steps.length > 0 && (
            <ol className="mb-2 space-y-1">
              {s.steps.map((p, i) => (
                <li key={i} className={cn("flex items-start gap-2", p.status ? "text-muted" : "text-text")}>
                  <span className="mt-0.5 w-3.5 shrink-0">
                    {p.status === "verified" ? <Check className="h-3.5 w-3.5 text-ok" aria-label="done" /> : p.status ? <X className="h-3.5 w-3.5 text-warn" aria-label={p.status} /> : `${i + 1}.`}
                  </span>
                  {p.text}
                </li>
              ))}
            </ol>
          )}
          <p className="whitespace-pre-wrap text-sm">{s?.reply ?? "Nothing yet."}</p>
        </div>
      )}
    </div>
  );
}
