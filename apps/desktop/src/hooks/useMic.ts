// Microphone capture with voice activity detection.
//
// * Push-to-talk: `start({ continuous: false })` opens the stream, the VAD
//   ends the utterance automatically after a short silence (no second click),
//   and the stream closes again.
// * Hands-free: `start({ continuous: true })` keeps the stream open and hands
//   every detected utterance to `onSegment`. Audio between utterances is kept
//   only in a ~0.4 s in-memory pre-roll ring and discarded.
// Muting/stopping closes every track and the AudioContext. The waveform is
// rendered from the real analyser. Audio is encoded to 16 kHz mono WAV in
// memory only, to hand it to the local speech engine.
import { useCallback, useEffect, useRef, useState } from "react";
import { EndpointDetector, type VadOptions } from "@/lib/vad";

const TARGET_RATE = 16000;
const PREROLL_MS = 400;
const CHUNK = 1024; // ~21 ms at 48 kHz

export interface Segment {
  wav: string;
  /** performance.now() of the first / last voiced chunk. */
  speechStartAt: number;
  speechEndAt: number;
  /** When the end of speech was decided (speechEndAt + hangover). */
  endedAt: number;
  reason: "end" | "max" | "manual";
}

export interface StartOptions {
  deviceId?: string;
  continuous: boolean;
  vad?: Partial<VadOptions>;
  onSegment: (s: Segment) => void;
  onSpeechStart?: () => void;
  /** First short silence: `snapshot()` encodes the utterance so far. */
  onPause?: (speechEndAt: number, snapshot: () => string) => void;
  /** Speech continued after a pause. */
  onResume?: () => void;
  /** Push-to-talk only: nobody spoke. */
  onTimeout?: () => void;
}

export interface MicApi {
  open: boolean;
  error: string | null;
  analyser: AnalyserNode | null;
  inSpeech: boolean;
  start: (o: StartOptions) => Promise<boolean>;
  /** End the current utterance now (mic button) and deliver it. */
  finish: () => void;
  /** Stop capture and discard audio. */
  cancel: () => void;
  /** Hands-free: ignore audio until `resume()` (e.g. while ZENO acts). */
  setMuted: (m: boolean) => void;
  /** Why the last start failed: "denied", "no-device" or "error". */
  lastError: () => string | null;
}

export function downsample(chunks: Float32Array[], inRate: number): Int16Array {
  const total = chunks.reduce((n, c) => n + c.length, 0);
  const all = new Float32Array(total);
  let o = 0;
  for (const c of chunks) {
    all.set(c, o);
    o += c.length;
  }
  const ratio = inRate / TARGET_RATE;
  const outLen = Math.floor(total / ratio);
  const out = new Int16Array(outLen);
  for (let i = 0; i < outLen; i++) {
    // Box average over the source window (cheap anti-aliasing).
    const s = Math.floor(i * ratio);
    const e = Math.min(total, Math.max(s + 1, Math.floor((i + 1) * ratio)));
    let sum = 0;
    for (let j = s; j < e; j++) sum += all[j];
    const v = sum / (e - s);
    out[i] = Math.max(-32768, Math.min(32767, Math.round(v * 32767)));
  }
  return out;
}

export function wavBase64(pcm: Int16Array): string {
  const buf = new ArrayBuffer(44 + pcm.length * 2);
  const v = new DataView(buf);
  const w = (o: number, s: string) => [...s].forEach((c, i) => v.setUint8(o + i, c.charCodeAt(0)));
  w(0, "RIFF");
  v.setUint32(4, 36 + pcm.length * 2, true);
  w(8, "WAVE");
  w(12, "fmt ");
  v.setUint32(16, 16, true);
  v.setUint16(20, 1, true);
  v.setUint16(22, 1, true);
  v.setUint32(24, TARGET_RATE, true);
  v.setUint32(28, TARGET_RATE * 2, true);
  v.setUint16(32, 2, true);
  v.setUint16(34, 16, true);
  w(36, "data");
  v.setUint32(40, pcm.length * 2, true);
  new Int16Array(buf, 44).set(pcm);
  let bin = "";
  const bytes = new Uint8Array(buf);
  for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(bin);
}

export function useMic(): MicApi {
  const [open, setOpen] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [analyser, setAnalyser] = useState<AnalyserNode | null>(null);
  const [inSpeech, setInSpeech] = useState(false);
  const ctxRef = useRef<AudioContext | null>(null);
  const streamRef = useRef<MediaStream | null>(null);
  const procRef = useRef<ScriptProcessorNode | null>(null);
  const finishRef = useRef<() => void>(() => {});
  const mutedRef = useRef(false);

  const close = useCallback(() => {
    procRef.current?.disconnect();
    if (procRef.current) procRef.current.onaudioprocess = null;
    procRef.current = null;
    streamRef.current?.getTracks().forEach((t) => t.stop());
    streamRef.current = null;
    void ctxRef.current?.close();
    ctxRef.current = null;
    finishRef.current = () => {};
    setAnalyser(null);
    setInSpeech(false);
    setOpen(false);
  }, []);

  const lastErrorRef = useRef<string | null>(null);
  const start = useCallback(
    async (o: StartOptions) => {
      setError(null);
      close();
      mutedRef.current = false;
      try {
        const constraints = (deviceId?: string): MediaStreamConstraints => ({
          audio: {
            deviceId: deviceId ? { exact: deviceId } : undefined,
            echoCancellation: true,
            noiseSuppression: true,
            autoGainControl: true,
            channelCount: 1,
          },
        });
        let stream: MediaStream;
        try {
          stream = await navigator.mediaDevices.getUserMedia(constraints(o.deviceId));
        } catch (e) {
          // The selected microphone is gone: use the default one and say so.
          if (o.deviceId && ["OverconstrainedError", "NotFoundError", "NotReadableError"].includes((e as DOMException)?.name)) {
            stream = await navigator.mediaDevices.getUserMedia(constraints(undefined));
            setError("selected-missing");
          } else {
            throw e;
          }
        }
        // Unplugged or disabled while open: close cleanly (no leaked
        // AudioContext) and, for hands-free, reopen when a device returns.
        const track = stream.getAudioTracks()[0];
        if (track) {
          track.onended = () => {
            close();
            setError("disconnected");
            if (o.continuous) {
              let tries = 0;
              const retry = async () => {
                tries += 1;
                const devs = await navigator.mediaDevices.enumerateDevices().catch(() => [] as MediaDeviceInfo[]);
                if (devs.some((d) => d.kind === "audioinput")) {
                  navigator.mediaDevices.removeEventListener("devicechange", retry);
                  await start({ ...o, deviceId: devs.some((d) => d.deviceId === o.deviceId) ? o.deviceId : undefined });
                } else if (tries > 20) {
                  navigator.mediaDevices.removeEventListener("devicechange", retry);
                }
              };
              navigator.mediaDevices.addEventListener("devicechange", retry);
            }
          };
        }
        const ctx = new AudioContext();
        const rate = ctx.sampleRate;
        const src = ctx.createMediaStreamSource(stream);
        const an = ctx.createAnalyser();
        an.fftSize = 256;
        src.connect(an);
        const proc = ctx.createScriptProcessor(CHUNK, 1, 1);
        const chunkMs = (CHUNK / rate) * 1000;
        const prerollChunks = Math.ceil(PREROLL_MS / chunkMs);

        let det = new EndpointDetector(performance.now(), { noSpeechMs: o.continuous ? 0 : undefined, ...o.vad });
        let ring: Float32Array[] = [];
        let utter: Float32Array[] = [];
        let speechStartAt = 0;

        const deliver = (reason: Segment["reason"], speechEndAt: number, endedAt: number) => {
          const chunks = utter;
          utter = [];
          ring = [];
          setInSpeech(false);
          if (chunks.length * chunkMs >= 250) {
            o.onSegment({ wav: wavBase64(downsample(chunks, rate)), speechStartAt, speechEndAt, endedAt, reason });
          }
          if (o.continuous) det.reset(performance.now());
          else close();
        };

        finishRef.current = () => {
          if (!utter.length && !ring.length) {
            close();
            o.onTimeout?.();
            return;
          }
          if (!utter.length) utter = ring;
          const now = performance.now();
          deliver("manual", now, now);
        };

        proc.onaudioprocess = (ev) => {
          const at = performance.now();
          const d = new Float32Array(ev.inputBuffer.getChannelData(0));
          if (mutedRef.current) {
            ring = [];
            return;
          }
          const events = det.push(d, at, chunkMs);
          if (det.inSpeech || utter.length) utter.push(d);
          else {
            ring.push(d);
            if (ring.length > prerollChunks) ring.shift();
          }
          for (const e of events) {
            if (e.type === "start") {
              // Prepend the pre-roll so the first syllable is not clipped.
              utter = [...ring, ...utter];
              ring = [];
              speechStartAt = e.at;
              setInSpeech(true);
              o.onSpeechStart?.();
            } else if (e.type === "pause") {
              const frozen = [...utter];
              o.onPause?.(e.speechEndAt, () => wavBase64(downsample(frozen, rate)));
            } else if (e.type === "resume") {
              o.onResume?.();
            } else if (e.type === "end" || e.type === "max") {
              deliver(e.type, e.speechEndAt, e.at);
            } else if (e.type === "timeout") {
              close();
              o.onTimeout?.();
            }
          }
        };
        src.connect(proc);
        // Route through a muted gain node: ScriptProcessor needs an output to run.
        const sink = ctx.createGain();
        sink.gain.value = 0;
        proc.connect(sink);
        sink.connect(ctx.destination);
        ctxRef.current = ctx;
        streamRef.current = stream;
        procRef.current = proc;
        setAnalyser(an);
        setOpen(true);
        return true;
      } catch (e) {
        const name = (e as DOMException)?.name;
        const why = name === "NotAllowedError" || name === "SecurityError" ? "denied" : name === "NotFoundError" || name === "OverconstrainedError" ? "no-device" : "error";
        lastErrorRef.current = why;
        setError(why);
        close();
        return false;
      }
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [close],
  );

  const finish = useCallback(() => finishRef.current(), []);
  const cancel = useCallback(() => close(), [close]);
  const setMuted = useCallback((m: boolean) => {
    mutedRef.current = m;
  }, []);

  useEffect(() => () => close(), [close]);
  const lastError = useCallback(() => lastErrorRef.current, []);

  return { open, error, analyser, inSpeech, start, finish, cancel, setMuted, lastError };
}
