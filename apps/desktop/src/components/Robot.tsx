// The ZENO robot: realistic, expressionless (blank visor), black/white/gold.
//
// The approved artwork is one raster. The head is cut out along its outline
// into a second layer that turns a fraction of a degree around the neck,
// over a body layer with that region masked out, so the head can move without
// a ghost of the original behind it.
//
// States (SOP p. 13 motion rule):
//   idle       slow, small servo drift; dim light
//   listening  head turns slightly toward the controls and holds; the ear
//              light follows the real microphone level
//   thinking   small scanning steps; slow light sweep
//   executing  head steady, square to the task; light steady and brighter
//   speaking   tiny nod per spoken word; light pulses on each word boundary
// The visor stays blank throughout. Reduced motion disables movement and
// keeps a static light per state. Nothing renders while the window is hidden.
import { useEffect, useRef } from "react";
import robot from "@/assets/brand/zeno-robot.png";
import type { RobotState } from "@/lib/store";
import { cn } from "@/lib/utils";

const W = 806;
const H = 918;
// Head outline in image pixels (helmet, visor, ear unit, upper neck).
const HEAD: Array<[number, number]> = [
  [200, 80], [330, 42], [470, 55], [545, 130], [572, 230], [568, 330], [545, 395], [480, 440],
  [440, 500], [400, 540], [330, 548], [250, 540], [170, 480], [125, 380], [112, 280], [135, 170],
];
const pct = HEAD.map(([x, y]) => `${((x / W) * 100).toFixed(2)}% ${((y / H) * 100).toFixed(2)}%`).join(", ");
const headClip = `polygon(${pct})`;
const bodyMask =
  `url("data:image/svg+xml;utf8,${encodeURIComponent(
    `<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 ${W} ${H}' preserveAspectRatio='none'>` +
      `<rect width='${W}' height='${H}' fill='white'/>` +
      `<polygon points='${HEAD.map(([x, y]) => `${x},${y}`).join(" ")}' fill='black'/></svg>`,
  )}")`;
// Ear ring centre (the gold status light) and neck pivot, in % of the art.
const EAR = { x: (515 / W) * 100, y: (320 / H) * 100 };
const PIVOT = `${((400 / W) * 100).toFixed(1)}% ${((530 / H) * 100).toFixed(1)}%`;

const LABEL: Record<RobotState, string> = {
  idle: "Idle",
  listening: "Listening",
  thinking: "Thinking",
  executing: "Executing",
  speaking: "Speaking",
};

export function Robot({
  state,
  analyser,
  speechWord,
  reducedMotion,
}: {
  state: RobotState;
  analyser: AnalyserNode | null;
  /** Increments on every spoken word boundary. */
  speechWord: number;
  reducedMotion: boolean;
}) {
  const lightRef = useRef<HTMLSpanElement>(null);
  const headRef = useRef<HTMLDivElement>(null);

  // Listening: light follows the real input level (no simulated levels).
  useEffect(() => {
    const el = lightRef.current;
    if (!el) return;
    if (state !== "listening" || !analyser || reducedMotion) {
      el.style.removeProperty("--lvl");
      return;
    }
    const data = new Uint8Array(analyser.fftSize);
    let raf = 0;
    const tick = () => {
      if (document.hidden) {
        raf = requestAnimationFrame(tick);
        return;
      }
      analyser.getByteTimeDomainData(data);
      let peak = 0;
      for (let i = 0; i < data.length; i++) peak = Math.max(peak, Math.abs(data[i] - 128));
      el.style.setProperty("--lvl", Math.min(1, peak / 64).toFixed(2));
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [state, analyser, reducedMotion]);

  // Speaking: one light pulse and a tiny mechanical nod per spoken word.
  useEffect(() => {
    if (state !== "speaking" || reducedMotion || speechWord === 0) return;
    const light = lightRef.current;
    const head = headRef.current;
    light?.animate([{ opacity: 1, transform: "scale(1.15)" }, { opacity: 0.55, transform: "scale(1)" }], {
      duration: 240,
      easing: "cubic-bezier(.2,.8,.2,1)",
    });
    head?.animate([{ translate: "0 0" }, { translate: "0 1.2px" }, { translate: "0 0" }], {
      duration: 180,
      easing: "steps(3, end)",
      composite: "add",
    });
  }, [speechWord, state, reducedMotion]);

  return (
    <div
      aria-hidden
      data-robot-state={state}
      className={cn("robot-rig pointer-events-none absolute bottom-0 right-0 top-0", reducedMotion && "robot-still")}
      style={{ aspectRatio: `${W} / ${H}` }}
    >
      {/* Body: the art with the head region masked out. */}
      <img
        src={robot}
        alt=""
        draggable={false}
        className="robot-layer absolute inset-0 h-full w-full"
        style={{ maskImage: bodyMask, WebkitMaskImage: bodyMask, maskSize: "100% 100%", WebkitMaskSize: "100% 100%" }}
      />
      {/* Head: the same art clipped to the head outline, turning at the neck. */}
      <div ref={headRef} className="robot-head absolute inset-0" style={{ transformOrigin: PIVOT }}>
        <img src={robot} alt="" draggable={false} className="absolute inset-0 h-full w-full" style={{ clipPath: headClip }} />
        {/* Status light on the ear ring. The visor is never drawn on. */}
        <span
          ref={lightRef}
          className="robot-ear-light absolute rounded-full"
          style={{ left: `${EAR.x}%`, top: `${EAR.y}%` }}
        />
      </div>
      <span className="sr-only">Assistant state: {LABEL[state]}</span>
    </div>
  );
}
