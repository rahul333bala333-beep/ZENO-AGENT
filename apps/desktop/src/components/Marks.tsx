// Numbered targets and the restricted grid (SOP p. 6), drawn in a
// transparent, click-through, topmost window placed exactly over the target
// window. It shows what the broker bound; it cannot act or take focus.
import { useEffect, useState } from "react";
import type { MarkView, ScreenRect } from "@zeno/contracts";
import { onBrokerEvent } from "@/lib/zeno";

interface Layer {
  app: string | null;
  window: ScreenRect;
  marks: MarkView[];
  grid: ScreenRect | null;
}

/** Physical screen pixels -> CSS pixels inside the layer window. */
export function toCss(r: ScreenRect, origin: ScreenRect, dpr: number) {
  return {
    left: (r.left - origin.left) / dpr,
    top: (r.top - origin.top) / dpr,
    width: (r.right - r.left) / dpr,
    height: (r.bottom - r.top) / dpr,
  };
}

export function Marks() {
  const [layer, setLayer] = useState<Layer | null>(null);
  useEffect(() => {
    document.documentElement.classList.add("marks-root");
    const p = onBrokerEvent((e) => {
      if (e.type !== "marks") return;
      setLayer(e.window ? { app: e.app, window: e.window, marks: e.marks, grid: e.grid } : null);
    });
    return () => {
      p.then((f) => f());
    };
  }, []);
  if (!layer) return null;
  const dpr = window.devicePixelRatio || 1;
  const g = layer.grid ? toCss(layer.grid, layer.window, dpr) : null;
  return (
    <div className="relative h-full w-full" role="region" aria-label={`Numbers on ${layer.app ?? "the window"}`}>
      {g && (
        <div className="absolute grid grid-cols-3 grid-rows-3 border-2 border-gold" style={g}>
          {Array.from({ length: 9 }, (_, i) => (
            <div key={i} className="flex items-center justify-center border border-gold/80" aria-label={`cell ${i + 1}`}>
              <span className="rounded bg-black/80 px-2 text-lg font-bold text-gold tabular-nums">{i + 1}</span>
            </div>
          ))}
        </div>
      )}
      {layer.marks.map((m) => {
        const r = toCss(m.rect, layer.window, dpr);
        return (
          <span
            key={m.n}
            aria-label={`${m.n}: ${m.label}`}
            className="absolute rounded-sm bg-gold px-1 text-xs font-bold leading-4 text-black tabular-nums shadow"
            style={{ left: Math.max(0, r.left), top: Math.max(0, r.top) }}
          >
            {m.n}
          </span>
        );
      })}
    </div>
  );
}
