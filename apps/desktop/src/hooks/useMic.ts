// Microphone capture for push-to-talk. The stream exists only while
// listening; muting/stopping closes every track and the AudioContext. The
// waveform is rendered from the real analyser data. Audio is kept in memory
// and encoded to 16 kHz mono WAV only to hand it to the local speech engine.
import { useCallback, useEffect, useRef, useState } from "react";

const TARGET_RATE = 16000;
const MAX_SECONDS = 30;

export interface MicApi {
  open: boolean;
  error: string | null;
  analyser: AnalyserNode | null;
  start: (deviceId?: string) => Promise<boolean>;
  /** Stop capture and return the utterance as WAV (base64), or null. */
  finish: () => Promise<string | null>;
  /** Stop capture and discard audio. */
  cancel: () => void;
}

function downsample(chunks: Float32Array[], inRate: number): Int16Array {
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

function wavBase64(pcm: Int16Array): string {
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
  const ctxRef = useRef<AudioContext | null>(null);
  const streamRef = useRef<MediaStream | null>(null);
  const procRef = useRef<ScriptProcessorNode | null>(null);
  const chunksRef = useRef<Float32Array[]>([]);

  const close = useCallback(() => {
    procRef.current?.disconnect();
    procRef.current = null;
    streamRef.current?.getTracks().forEach((t) => t.stop());
    streamRef.current = null;
    void ctxRef.current?.close();
    ctxRef.current = null;
    setAnalyser(null);
    setOpen(false);
  }, []);

  const start = useCallback(
    async (deviceId?: string) => {
      setError(null);
      try {
        const stream = await navigator.mediaDevices.getUserMedia({
          audio: { deviceId: deviceId ? { exact: deviceId } : undefined, echoCancellation: true, noiseSuppression: true, channelCount: 1 },
        });
        const ctx = new AudioContext();
        const src = ctx.createMediaStreamSource(stream);
        const an = ctx.createAnalyser();
        an.fftSize = 256;
        src.connect(an);
        const proc = ctx.createScriptProcessor(4096, 1, 1);
        chunksRef.current = [];
        const maxSamples = ctx.sampleRate * MAX_SECONDS;
        let count = 0;
        proc.onaudioprocess = (ev) => {
          if (count > maxSamples) return;
          const d = new Float32Array(ev.inputBuffer.getChannelData(0));
          count += d.length;
          chunksRef.current.push(d);
        };
        src.connect(proc);
        proc.connect(ctx.destination);
        ctxRef.current = ctx;
        streamRef.current = stream;
        procRef.current = proc;
        setAnalyser(an);
        setOpen(true);
        return true;
      } catch (e) {
        const name = (e as DOMException)?.name;
        setError(name === "NotAllowedError" ? "denied" : name === "NotFoundError" ? "no-device" : "error");
        close();
        return false;
      }
    },
    [close],
  );

  const finish = useCallback(async () => {
    const ctx = ctxRef.current;
    const rate = ctx?.sampleRate ?? 48000;
    const chunks = chunksRef.current;
    chunksRef.current = [];
    close();
    const total = chunks.reduce((n, c) => n + c.length, 0);
    if (total < rate * 0.3) return null; // under 300 ms: nothing said
    return wavBase64(downsample(chunks, rate));
  }, [close]);

  const cancel = useCallback(() => {
    chunksRef.current = [];
    close();
  }, [close]);

  useEffect(() => () => close(), [close]);

  return { open, error, analyser, start, finish, cancel };
}
