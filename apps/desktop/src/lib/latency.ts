// In-memory latency record for the voice path (SOP p. 14 performance record).
// No audio or text is kept: only timings and the device.
import { percentile } from "./vad";

export interface LatencySample {
  at: number;
  mode: string;
  device: string;
  /** Speech end (last voiced audio) -> transcript shown. */
  transcriptMs: number | null;
  /** Speech end -> ZENO's first visible response (plan or reply). */
  ackMs: number | null;
  /** Engine decode time only. */
  decodeMs: number;
  /** Broker <-> engine round trip (pipe + queue + decode). */
  roundTripMs: number;
  /** End-of-speech wait (silence needed to decide the user finished). */
  endpointMs: number;
  audioMs: number;
}

const MAX = 500;
const samples: LatencySample[] = [];
const listeners = new Set<() => void>();

export function record(s: LatencySample) {
  samples.push(s);
  if (samples.length > MAX) samples.shift();
  listeners.forEach((f) => f());
}

export function onLatency(f: () => void): () => void {
  listeners.add(f);
  return () => listeners.delete(f);
}

export function all(): LatencySample[] {
  return [...samples];
}

/** Segments discarded without acting, counted by reason only (T02 false
 * triggers): "no speech", "unclear", "no wake word", "own voice", "too short",
 * "silence". No text or audio is kept. */
const ignored: Record<string, number> = {};

export function recordIgnored(reason: string) {
  ignored[reason] = (ignored[reason] ?? 0) + 1;
  listeners.forEach((f) => f());
}

export function ignoredCounts(): Record<string, number> {
  return { ...ignored };
}

export function clear() {
  samples.length = 0;
  for (const k of Object.keys(ignored)) delete ignored[k];
  listeners.forEach((f) => f());
}

export interface Summary {
  n: number;
  median: number | null;
  p95: number | null;
}

export function summarize(key: keyof Pick<LatencySample, "transcriptMs" | "ackMs" | "decodeMs" | "roundTripMs" | "endpointMs">): Summary {
  const xs = samples.map((s) => s[key]).filter((x): x is number => typeof x === "number");
  return { n: xs.length, median: percentile(xs, 0.5), p95: percentile(xs, 0.95) };
}

export function reportText(): string {
  const row = (label: string, k: Parameters<typeof summarize>[0]) => {
    const s = summarize(k);
    return `${label}: n=${s.n} median=${s.median ?? "-"} ms p95=${s.p95 ?? "-"} ms`;
  };
  const devices = [...new Set(samples.map((s) => s.device))].join(", ") || "-";
  return [
    `ZENO voice latency (this session, ${samples.length} utterances, device ${devices})`,
    row("Speech end -> acknowledgement", "ackMs"),
    row("Speech end -> transcript", "transcriptMs"),
    row("End-of-speech wait", "endpointMs"),
    row("Engine decode", "decodeMs"),
    row("Engine round trip", "roundTripMs"),
    `Ignored without acting: ${Object.entries(ignored).map(([k, v]) => `${k} ${v}`).join(", ") || "none"}`,
  ].join("\n");
}
