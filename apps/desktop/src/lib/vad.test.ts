import { describe, expect, it } from "vitest";
import { EndpointDetector, MIN_UTTERANCE_MS, percentile, rmsDb, tooShort, type VadEvent } from "./vad";

const RATE = 16000;
const CHUNK_MS = 20;
const N = (RATE * CHUNK_MS) / 1000;

function noise(amp: number, seed = 1): Float32Array {
  let x = seed;
  const out = new Float32Array(N);
  for (let i = 0; i < N; i++) {
    x = (x * 1103515245 + 12345) & 0x7fffffff;
    out[i] = ((x / 0x7fffffff) * 2 - 1) * amp;
  }
  return out;
}

function tone(amp: number, phase0 = 0): Float32Array {
  const out = new Float32Array(N);
  for (let i = 0; i < N; i++) out[i] = amp * Math.sin(2 * Math.PI * 220 * ((phase0 + i) / RATE));
  return out;
}

/** Run a script of [kind, ms] segments; returns events with chunk times. */
function run(script: Array<["sil" | "voice", number]>, opts = {}) {
  const d = new EndpointDetector(0, opts);
  const events: VadEvent[] = [];
  let t = 0;
  let k = 0;
  for (const [kind, ms] of script) {
    for (let e = 0; e < ms; e += CHUNK_MS) {
      t += CHUNK_MS;
      k++;
      const c = kind === "sil" ? noise(0.002, k) : tone(0.2, k * N);
      events.push(...d.push(c, t, CHUNK_MS));
    }
  }
  return events;
}

describe("vad", () => {
  it("measures level", () => {
    expect(rmsDb(new Float32Array(10))).toBe(-120);
    expect(rmsDb(tone(1))).toBeCloseTo(-3, 0);
  });

  it("detects onset and end of speech, measured from the last voiced chunk", () => {
    const ev = run([["sil", 400], ["voice", 1200], ["sil", 1000]]);
    const start = ev.find((e) => e.type === "start")!;
    const end = ev.find((e) => e.type === "end");
    expect(start.at).toBe(400);
    expect(end).toBeDefined();
    if (end?.type === "end") {
      expect(end.speechEndAt).toBe(1600);
      expect(end.at - end.speechEndAt).toBeGreaterThanOrEqual(650);
      expect(end.at - end.speechEndAt).toBeLessThan(700);
    }
  });

  it("keeps a short mid-sentence pause inside the utterance", () => {
    const ev = run([["voice", 600], ["sil", 400], ["voice", 600], ["sil", 900]]);
    expect(ev.filter((e) => e.type === "end")).toHaveLength(1);
    expect(ev.some((e) => e.type === "pause")).toBe(true);
    expect(ev.some((e) => e.type === "resume")).toBe(true);
    const end = ev.find((e) => e.type === "end");
    if (end?.type === "end") expect(end.speechEndAt).toBe(1600);
  });

  it("ignores a click shorter than the onset time", () => {
    const ev = run([["sil", 300], ["voice", 40], ["sil", 1000]], { noSpeechMs: 0 });
    expect(ev).toHaveLength(0);
  });

  it("times out when nobody speaks", () => {
    const ev = run([["sil", 8000]]);
    expect(ev.map((e) => e.type)).toEqual(["timeout"]);
  });

  it("cuts very long speech", () => {
    const ev = run([["voice", 2000]], { maxMs: 1000 });
    expect(ev.some((e) => e.type === "max")).toBe(true);
  });

  it("adapts to a louder steady background", () => {
    // Steady fan noise at ~-34 dBFS must not count as speech.
    const d = new EndpointDetector(0, { noSpeechMs: 0 });
    let t = 0;
    const evs: VadEvent[] = [];
    for (let i = 0; i < 100; i++) evs.push(...d.push(noise(0.035, i + 7), (t += 20), 20));
    expect(evs).toHaveLength(0);
  });

  it("percentiles", () => {
    expect(percentile([], 0.95)).toBeNull();
    expect(percentile([1, 2, 3, 4, 5, 6, 7, 8, 9, 10], 0.5)).toBe(6);
    expect(percentile([1, 2, 3, 4, 5, 6, 7, 8, 9, 10], 0.95)).toBe(10);
  });
});

describe("too-short segments (clicks, knocks)", () => {
  it("drops voiced spans under the minimum and keeps a short spoken word", () => {
    expect(MIN_UTTERANCE_MS).toBe(200);
    expect(tooShort(1000, 1090)).toBe(true); // one 90 ms click passes onset but is not speech
    expect(tooShort(1000, 1199)).toBe(true);
    expect(tooShort(1000, 1350)).toBe(false); // "stop"
  });
});
