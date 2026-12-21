// Conversation loop: push-to-talk, optional hands-free "Hey Zeno", follow-up
// window, interruption and latency measurement.
//
//   off ──click──▶ listening ──VAD end──▶ processing ──reply──▶ (follow-up 8 s) ──▶ off
//   hands-free: armed ──"Hey Zeno …"──▶ processing ──▶ armed (+ follow-up window)
//               armed ──"Hey Zeno"──▶ listening (cue, 7 s) ──speech──▶ processing
//
// Safety:
// * The wake phrase only means attention; commands still pass the broker.
// * Hands-free segments without the wake word are discarded (only a bare
//   "stop"/"quiet"/"pause" is accepted while ZENO speaks or works).
// * ZENO's own spoken reply picked up by the mic is ignored (broker check).
// * Any Stop closes the microphone, silences speech and ends hands-free.
import { useCallback, useEffect, useRef, useState } from "react";
import type { BrokerEvent } from "@zeno/contracts";
import type { MicApi, Segment } from "@/hooks/useMic";
import { record, recordIgnored } from "@/lib/latency";
import { cue, quiet, speakingText } from "@/lib/speech";
import type { Action } from "@/lib/store";
import { tooShort } from "@/lib/vad";
import { zeno, type VoiceResult } from "@/lib/zeno";

export type VoicePhase = "off" | "armed" | "listening" | "processing";

export const FOLLOWUP_MS = 8000;
const LISTEN_AFTER_WAKE_MS = 7000;
const WAKE_RE = /^\s*(?:(?:hey|hi|ok|okay)\s*,?\s+)?(?:zeno|xeno|zeeno|zenno|zino|zenu|zenoh)\b/i;
const CONTROL_RE = /^\s*(?:(?:hey\s+)?(?:zeno|xeno)[\s,.]*)?(?:stop|quiet|be quiet|stop speaking|stop talking|pause|cancel)\b/i;

interface Pending {
  speechEndAt: number;
  endpointMs: number;
  audioMs: number;
  transcriptAt: number | null;
  ackAt: number | null;
}

export interface VoiceLoopOptions {
  mic: MicApi;
  dispatch: (a: Action) => void;
  speechAvailable: boolean;
  language: string;
  handsFree: boolean;
  followups: boolean;
  endOfSpeechMs: number;
  deviceId?: string;
  /** Start decoding at the first pause (worth it when decoding is fast). */
  speculative: boolean;
  /** Live flags read at decision time. */
  speaking: () => boolean;
  busy: () => boolean;
  dictation: () => boolean;
  onError: (msg: string) => void;
}

export function useVoiceLoop(o: VoiceLoopOptions) {
  const [phase, setPhase] = useState<VoicePhase>("off");
  const [followUpEndsAt, setFollowUpEndsAt] = useState<number | null>(null);
  const opts = useRef(o);
  opts.current = o;
  const phaseRef = useRef<VoicePhase>("off");
  const followRef = useRef<number | null>(null);
  const pending = useRef<Pending[]>([]);
  const listenTimer = useRef<number | null>(null);
  const followTimer = useRef<number | null>(null);
  const awaitingReplyEnd = useRef(false);
  const openFollowUpRef = useRef<() => void>(() => {});
  const prefetchRef = useRef<{ id: Promise<string | null>; speechEndAt: number; mode: string } | null>(null);

  const set = (p: VoicePhase) => {
    phaseRef.current = p;
    setPhase(p);
  };
  const setFollow = (t: number | null) => {
    followRef.current = t;
    setFollowUpEndsAt(t);
    if (followTimer.current) window.clearTimeout(followTimer.current);
    followTimer.current = null;
    if (t !== null) {
      followTimer.current = window.setTimeout(() => {
        followRef.current = null;
        setFollowUpEndsAt(null);
        // Push-to-talk follow-up mic closes when the window ends.
        if (!opts.current.handsFree && phaseRef.current === "listening") {
          opts.current.mic.cancel();
          set("off");
        }
      }, Math.max(0, t - performance.now()));
    }
  };

  const modeFor = useCallback((): "command" | "wake" | "dictation" => {
    const c = opts.current;
    if (c.dictation()) return "dictation";
    if (!c.handsFree) return "command";
    if (phaseRef.current === "listening") return "command";
    if (followRef.current !== null && performance.now() < followRef.current) return "command";
    return "wake";
  }, []);

  const onSegment = useCallback(async (seg: Segment) => {
    const c = opts.current;
    if (tooShort(seg.speechStartAt, seg.speechEndAt)) {
      // A click or knock, not speech: never decoded, never a command.
      prefetchRef.current = null;
      recordIgnored("too short");
      if (!c.handsFree) {
        c.dispatch({ type: "mic", mic: "off" });
        set("off");
        c.dispatch({ type: "local_reply", text: "I didn't catch that.", kind: "clarify", now: Date.now() });
      }
      return;
    }
    const mode = modeFor();
    if (listenTimer.current) window.clearTimeout(listenTimer.current);
    const p: Pending = {
      speechEndAt: seg.speechEndAt,
      endpointMs: Math.max(0, Math.round(seg.endedAt - seg.speechEndAt)),
      audioMs: 0,
      transcriptAt: null,
      ackAt: null,
    };
    pending.current.push(p);
    if (!c.handsFree) set("processing");
    else if (phaseRef.current === "listening") set("armed");
    if (mode === "command") setFollow(null);
    c.dispatch({ type: "mic", mic: c.handsFree ? "armed" : "transcribing" });
    let r: VoiceResult | null = null;
    // Reuse the early decode if nothing was said after that pause.
    const pf = prefetchRef.current;
    prefetchRef.current = null;
    const prefetchId = pf && pf.mode === mode && Math.abs(pf.speechEndAt - seg.speechEndAt) < 1 ? await pf.id : null;
    try {
      r = await zeno.voice(seg.wav, c.language, mode, speakingText(), c.speaking() || c.busy(), prefetchId);
    } catch (e) {
      c.onError(String(e));
    }
    pending.current = pending.current.filter((x) => x !== p);
    const now = performance.now();
    if (r && !r.ignored && r.transcript) {
      record({
        at: Date.now(),
        mode,
        device: r.timings.device,
        transcriptMs: p.transcriptAt !== null ? Math.round(p.transcriptAt - p.speechEndAt) : null,
        ackMs: Math.round((p.ackAt ?? now) - p.speechEndAt),
        decodeMs: r.timings.decode_ms,
        roundTripMs: r.timings.round_trip_ms,
        endpointMs: p.endpointMs,
        audioMs: r.timings.audio_ms,
      });
    }
    if (!c.handsFree) {
      c.dispatch({ type: "mic", mic: "off" });
      set("off");
    } else {
      c.dispatch({ type: "mic", mic: "armed" });
    }
    if (!r) return;
    if (r.ignored) recordIgnored(r.ignored);
    if ((r.ignored === "silence" || r.ignored === "no speech" || r.ignored === "unclear") && !c.handsFree) {
      c.dispatch({ type: "local_reply", text: "I didn't catch that.", kind: "clarify", now: Date.now() });
      return;
    }
    if (r.ignored) return;
    if (r.woke && !r.outcome) {
      // "Hey Zeno" alone: cue and listen for the command without another click.
      cue("listen");
      set("listening");
      c.dispatch({ type: "mic", mic: "listening" });
      listenTimer.current = window.setTimeout(() => {
        if (phaseRef.current === "listening") {
          set("armed");
          opts.current.dispatch({ type: "mic", mic: "armed" });
        }
      }, LISTEN_AFTER_WAKE_MS);
      return;
    }
    if (r.outcome?.intent.control === "forget_session") c.dispatch({ type: "forget" });
    // Follow-up window opens when the spoken reply finishes (or now, if silent).
    if (c.followups && r.outcome && !r.outcome.intent.control) {
      if (c.speaking()) awaitingReplyEnd.current = true;
      else openFollowUpRef.current();
    }
  }, [modeFor]);

  const startCapture = useCallback(
    async (continuous: boolean, noSpeechMs?: number) => {
      const c = opts.current;
      const ok = await c.mic.start({
        deviceId: c.deviceId,
        continuous,
        vad: { hangoverMs: c.endOfSpeechMs, ...(noSpeechMs ? { noSpeechMs } : {}) },
        onSegment: (s) => void onSegment(s),
        onSpeechStart: () => {
          // Interrupting ZENO: push-to-talk speech always silences the reply.
          if (!opts.current.handsFree && opts.current.speaking()) quiet();
          prefetchRef.current = null;
          void zeno.keepWarm().catch(() => {});
        },
        onPause: (speechEndAt, snapshot) => {
          if (!opts.current.speculative) return;
          const mode = modeFor();
          prefetchRef.current = {
            id: zeno.prefetch(snapshot(), opts.current.language, mode).catch(() => null),
            speechEndAt,
            mode,
          };
        },
        onResume: () => {
          prefetchRef.current = null;
        },
        onTimeout: () => {
          set("off");
          setFollow(null);
          opts.current.dispatch({ type: "mic", mic: "off" });
        },
      });
      if (!ok) {
        const why = c.mic.lastError();
        c.dispatch({ type: "mic", mic: why === "denied" ? "denied" : "unavailable" });
        c.onError(
          why === "denied"
            ? "Microphone access is blocked. Allow it in Windows Settings > Privacy & security > Microphone, or type instead."
            : why === "no-device"
              ? "No microphone was found. Plug one in or choose another in Settings > Voice, or type instead."
              : "The microphone couldn't start (another app may be using it). Try again, or type instead.",
        );
      }
      return ok;
    },
    [onSegment],
  );

  const openFollowUp = useCallback(() => {
    const c = opts.current;
    const until = performance.now() + FOLLOWUP_MS;
    setFollow(until);
    if (!c.handsFree) {
      // Push-to-talk: reopen the mic for the follow-up window, no click needed.
      set("listening");
      c.dispatch({ type: "mic", mic: "listening" });
      void startCapture(false, FOLLOWUP_MS);
    }
  }, [startCapture]);
  openFollowUpRef.current = openFollowUp;

  /** Called by the app when spoken output starts/stops. */
  const onSpeaking = useCallback(
    (s: boolean) => {
      if (!s && awaitingReplyEnd.current) {
        awaitingReplyEnd.current = false;
        openFollowUp();
      }
    },
    [openFollowUp],
  );

  /** Mic button / Ctrl+Space. */
  const toggle = useCallback(async () => {
    const c = opts.current;
    if (!c.speechAvailable) {
      c.dispatch({
        type: "local_reply",
        text: "Voice isn't available yet: the local speech engine isn't ready. Type your command instead.",
        kind: "info",
        now: Date.now(),
      });
      return;
    }
    if (c.handsFree) {
      // In hands-free the button means "listen now" (no wake word needed).
      quiet();
      cue("listen");
      set("listening");
      c.dispatch({ type: "mic", mic: "listening" });
      if (!c.mic.open) await startCapture(true);
      return;
    }
    if (c.mic.open) {
      c.mic.finish(); // deliver what was said so far
      return;
    }
    quiet();
    setFollow(null);
    set("listening");
    c.dispatch({ type: "mic", mic: "listening" });
    await startCapture(false);
  }, [startCapture]);

  /** Any stop: close the mic, silence speech, end hands-free and follow-ups. */
  const stopVoice = useCallback(() => {
    const c = opts.current;
    c.mic.cancel();
    quiet();
    setFollow(null);
    awaitingReplyEnd.current = false;
    if (listenTimer.current) window.clearTimeout(listenTimer.current);
    set("off");
    c.dispatch({ type: "mic", mic: "off" });
  }, []);

  // Hands-free on/off.
  useEffect(() => {
    if (!o.speechAvailable) return;
    if (o.handsFree) {
      if (phaseRef.current === "off") {
        set("armed");
        o.dispatch({ type: "mic", mic: "armed" });
        void startCapture(true);
      }
    } else if (phaseRef.current === "armed") {
      o.mic.cancel();
      set("off");
      o.dispatch({ type: "mic", mic: "off" });
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [o.handsFree, o.speechAvailable]);

  /** Feed broker events and transcripts for latency + barge-in. */
  const onHeard = useCallback((text: string) => {
    const p = pending.current.find((x) => x.transcriptAt === null);
    if (p) p.transcriptAt = performance.now();
    opts.current.dispatch({ type: "user", text, source: "voice", now: Date.now() });
    // Barge-in: a wake word or control from the user silences ZENO at once.
    if (WAKE_RE.test(text) || CONTROL_RE.test(text)) quiet();
  }, []);

  const onBroker = useCallback((e: BrokerEvent) => {
    if (e.type === "plan" || e.type === "reply" || e.type === "dictation" || e.type === "quiet" || e.type === "stopped") {
      const p = pending.current.find((x) => x.transcriptAt !== null && x.ackAt === null);
      if (p) p.ackAt = performance.now();
    }
  }, []);

  return { phase, followUpEndsAt, toggle, stopVoice, onSpeaking, onHeard, onBroker };
}
