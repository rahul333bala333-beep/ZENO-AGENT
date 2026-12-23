// Waveform rendered from real analyser data. When the mic is closed it draws
// a flat dotted baseline: it never implies an active microphone.
import { useEffect, useRef } from "react";

export function Waveform({ analyser, active }: { analyser: AnalyserNode | null; active: boolean }) {
  const ref = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const c = ref.current;
    if (!c) return;
    const g = c.getContext("2d");
    if (!g) return;
    const gold = getComputedStyle(c).getPropertyValue("--gold").trim() || "#ffc400";
    const BARS = 72;
    const data = new Uint8Array(analyser ? analyser.fftSize : 256);
    const levels = new Float32Array(BARS);
    let raf = 0;

    const draw = () => {
      const dpr = window.devicePixelRatio || 1;
      const w = c.clientWidth;
      const h = c.clientHeight;
      if (c.width !== Math.round(w * dpr) || c.height !== Math.round(h * dpr)) {
        c.width = Math.round(w * dpr);
        c.height = Math.round(h * dpr);
      }
      g.setTransform(dpr, 0, 0, dpr, 0, 0);
      g.clearRect(0, 0, w, h);
      if (analyser && active) {
        analyser.getByteTimeDomainData(data);
        const per = Math.floor(data.length / BARS);
        for (let i = 0; i < BARS; i++) {
          let peak = 0;
          for (let j = 0; j < per; j++) peak = Math.max(peak, Math.abs(data[i * per + j] - 128) / 128);
          levels[i] = levels[i] * 0.6 + peak * 0.4;
        }
      } else {
        levels.fill(0);
      }
      const gap = w / BARS;
      for (let i = 0; i < BARS; i++) {
        // Fade the edges like the concept.
        const edge = Math.sin((Math.PI * (i + 0.5)) / BARS);
        const amp = Math.min(1, levels[i] * 3.2) * edge;
        const bh = Math.max(2, amp * h * 0.92);
        const bw = Math.max(1.5, gap * 0.46);
        const x = i * gap + (gap - bw) / 2;
        const y = (h - bh) / 2;
        const metal = g.createLinearGradient(0, y, 0, y + bh);
        metal.addColorStop(0, "#d4a85b");
        metal.addColorStop(0.3, gold);
        metal.addColorStop(0.7, gold);
        metal.addColorStop(1, "#d4a85b");
        g.globalAlpha = 0.25 + 0.75 * edge;
        g.fillStyle = metal;
        g.beginPath();
        g.roundRect(x, y, bw, bh, bw / 2);
        g.fill();
      }
      g.globalAlpha = 1;
      if (analyser && active) raf = requestAnimationFrame(draw);
    };
    draw();
    // The still baseline follows the window size too.
    const size = new ResizeObserver(() => {
      if (!raf) draw();
    });
    size.observe(c);
    return () => {
      cancelAnimationFrame(raf);
      size.disconnect();
    };
  }, [analyser, active]);

  return <canvas ref={ref} className="zeno-wave" role="img" aria-label={active ? "Live microphone level" : "Microphone off"} />;
}
