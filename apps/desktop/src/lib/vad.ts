// Voice activity detection and automatic end-of-speech.
//
// Energy-based detector with an adaptive noise floor. It is fed short audio
// chunks (~20-40 ms) with their capture time and reports:
//   * "start": speech onset (after `onsetMs` of consecutive voiced audio),
//   * "pause": a short silence after speech (a hint to start decoding early),
//   * "end":   end of speech after `hangoverMs` of silence; `speechEndAt` is
//              the time of the *last voiced chunk*, which is where latency is
//              measured from (SOP p. 14: speech end -> acknowledgement),
//   * "timeout": no speech at all within `noSpeechMs`,
//   * "max":   the utterance reached `maxMs` and was cut.
// Pure logic, no Web Audio: unit-tested with synthetic signals.

export interface VadOptions {
  /** Voiced audio needed to call it speech (rejects clicks). */
  onsetMs: number;
  /** Silence after speech that ends the utterance. */
  hangoverMs: number;
  /** Silence after speech that suggests an early decode. */
  pauseMs: number;
  /** Give up if nobody speaks (push-to-talk only; 0 = never). */
  noSpeechMs: number;
  /** Longest utterance (the speech engine accepts ~20 s per request). */
  maxMs: number;
  /** Speech must be this many dB above the noise floor. */
  marginDb: number;
  /** Never call anything quieter than this speech (dBFS). */
  minSpeechDb: number;
}

export const DEFAULT_VAD: VadOptions = {
  onsetMs: 90,
  hangoverMs: 650,
  pauseMs: 300,
  noSpeechMs: 7000,
  maxMs: 19000,
  marginDb: 11,
  minSpeechDb: -48,
};

export type VadEvent =
  | { type: "start"; at: number }
  | { type: "pause"; at: number; speechEndAt: number }
  | { type: "resume"; at: number }
  | { type: "end"; at: number; speechEndAt: number; speechStartAt: number }
  | { type: "timeout"; at: number }
  | { type: "max"; at: number; speechEndAt: number; speechStartAt: number };

export function rmsDb(x: Float32Array): number {
  let s = 0;
  for (let i = 0; i < x.length; i++) s += x[i] * x[i];
  const rms = Math.sqrt(s / Math.max(1, x.length));
  return rms > 0 ? 20 * Math.log10(rms) : -120;
}

export class EndpointDetector {
  readonly o: VadOptions;
  private floorDb = -60;
  private floorInit = false;
  private state: "waiting" | "speech" | "trailing" | "done" = "waiting";
  private voicedRun = 0;
  private runStartAt = 0;
  private speechStartAt = 0;
  private lastVoicedAt = 0;
  private pausedSent = false;
  private openedAt: number;

  constructor(openedAt: number, opts: Partial<VadOptions> = {}) {
    this.o = { ...DEFAULT_VAD, ...opts };
    this.openedAt = openedAt;
  }

  get inSpeech(): boolean {
    return this.state === "speech" || this.state === "trailing";
  }

  get noiseFloorDb(): number {
    return this.floorDb;
  }

  threshold(): number {
    return Math.max(this.floorDb + this.o.marginDb, this.o.minSpeechDb);
  }

  /** Feed one chunk captured over [at - durMs, at]. Returns 0..n events. */
  push(chunk: Float32Array, at: number, durMs: number): VadEvent[] {
    if (this.state === "done") return [];
    const ev: VadEvent[] = [];
    const db = rmsDb(chunk);
    // Noise floor: initialise on the first chunk, then track slowly upward
    // and quickly downward, only from non-speech chunks.
    if (!this.floorInit) {
      this.floorDb = Math.min(db, -35);
      this.floorInit = true;
    }
    const voiced = db > this.threshold();
    if (!voiced) {
      const k = db < this.floorDb ? 0.3 : 0.04;
      this.floorDb = Math.max(-90, Math.min(-30, this.floorDb + k * (db - this.floorDb)));
    }

    if (voiced) {
      if (this.voicedRun === 0) this.runStartAt = at - durMs;
      this.voicedRun += durMs;
      this.lastVoicedAt = at;
    } else {
      this.voicedRun = 0;
    }

    switch (this.state) {
      case "waiting":
        if (this.voicedRun >= this.o.onsetMs) {
          this.state = "speech";
          this.speechStartAt = this.runStartAt;
          ev.push({ type: "start", at: this.speechStartAt });
        } else if (this.o.noSpeechMs > 0 && at - this.openedAt >= this.o.noSpeechMs) {
          this.state = "done";
          ev.push({ type: "timeout", at });
        }
        break;
      case "speech":
      case "trailing": {
        if (voiced && this.state === "trailing" && this.voicedRun >= Math.min(this.o.onsetMs, 60)) {
          this.state = "speech";
          if (this.pausedSent) ev.push({ type: "resume", at });
          this.pausedSent = false;
        } else if (!voiced) {
          this.state = "trailing";
        }
        const silence = at - this.lastVoicedAt;
        if (this.state === "trailing" && !this.pausedSent && silence >= this.o.pauseMs) {
          this.pausedSent = true;
          ev.push({ type: "pause", at, speechEndAt: this.lastVoicedAt });
        }
        if (this.state === "trailing" && silence >= this.o.hangoverMs) {
          this.state = "done";
          ev.push({ type: "end", at, speechEndAt: this.lastVoicedAt, speechStartAt: this.speechStartAt });
        } else if (at - this.speechStartAt >= this.o.maxMs) {
          this.state = "done";
          ev.push({ type: "max", at, speechEndAt: this.lastVoicedAt, speechStartAt: this.speechStartAt });
        }
        break;
      }
    }
    return ev;
  }

  /** Start listening for a new utterance (continuous / hands-free use). */
  reset(openedAt: number) {
    this.state = "waiting";
    this.voicedRun = 0;
    this.pausedSent = false;
    this.openedAt = openedAt;
  }
}

/** Shortest voiced span sent to the speech engine. A bare "stop" is about
 * 300-400 ms; clicks, door knocks and coughs are shorter and only make
 * Whisper invent text. */
export const MIN_UTTERANCE_MS = 200;

export function tooShort(speechStartAt: number, speechEndAt: number, minMs = MIN_UTTERANCE_MS): boolean {
  return speechEndAt - speechStartAt < minMs;
}

/** Latency statistics for the System view and the test report. */
export function percentile(xs: number[], p: number): number | null {
  if (!xs.length) return null;
  const s = [...xs].sort((a, b) => a - b);
  const k = Math.max(0, Math.min(s.length - 1, Math.round(p * (s.length - 1))));
  return s[k];
}
