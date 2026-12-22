// Spoken replies with *local* voices only. Online ("natural") voices send text
// to a cloud service, so they are filtered out. If no local voice exists the
// reply is shown as text only.
//
// The robot's status light follows real speech progress: word-boundary
// events from the synthesizer drive `onBoundary`. The text being spoken is
// exposed so the hands-free loop can ignore ZENO's own voice on the mic.

export function localVoices(): SpeechSynthesisVoice[] {
  if (typeof speechSynthesis === "undefined") return [];
  return speechSynthesis.getVoices().filter((v) => v.localService);
}

export function pickVoice(lang = "en", name?: string): SpeechSynthesisVoice | null {
  const vs = localVoices();
  if (name) {
    const v = vs.find((x) => x.name === name);
    if (v) return v;
  }
  return vs.find((v) => v.lang.toLowerCase().startsWith(lang)) ?? vs[0] ?? null;
}

let current: { text: string; endedAt: number | null } | null = null;

/** The reply being spoken now, or within the last 1.5 s (room echo tail). */
export function speakingText(now = performance.now()): string | null {
  if (!current) return null;
  if (current.endedAt === null || now - current.endedAt < 1500) return current.text;
  return null;
}

export interface SpeakHandlers {
  onState: (speaking: boolean) => void;
  /** Fires at each word with its character offset and length. */
  onBoundary?: (charIndex: number, charLength: number) => void;
}

export function speak(text: string, h: SpeakHandlers, lang = "en", voiceName?: string, rate = 1.05, volume = 1): boolean {
  const voice = pickVoice(lang, voiceName);
  if (!voice || !text.trim()) return false;
  speechSynthesis.cancel();
  const u = new SpeechSynthesisUtterance(text);
  u.voice = voice;
  u.rate = Math.min(2, Math.max(0.6, rate || 1.05));
  u.volume = Math.min(1, Math.max(0, Number.isFinite(volume) ? volume : 1));
  u.pitch = 1.0;
  const rec = { text, endedAt: null as number | null };
  current = rec;
  u.onstart = () => h.onState(true);
  const done = () => {
    rec.endedAt = performance.now();
    h.onState(false);
  };
  u.onend = done;
  u.onerror = done;
  u.onboundary = (e) => h.onBoundary?.(e.charIndex, e.charLength ?? 0);
  speechSynthesis.speak(u);
  return true;
}

/** Queue more speech after what is playing (streamed replies, one sentence at a time). */
export function speakQueued(text: string, h: SpeakHandlers, lang = "en", voiceName?: string, rate = 1.05, volume = 1): boolean {
  const voice = pickVoice(lang, voiceName);
  if (!voice || !text.trim()) return false;
  const u = new SpeechSynthesisUtterance(text);
  u.voice = voice;
  u.rate = Math.min(2, Math.max(0.6, rate || 1.05));
  u.volume = Math.min(1, Math.max(0, Number.isFinite(volume) ? volume : 1));
  const rec = { text, endedAt: null as number | null };
  current = rec;
  u.onstart = () => h.onState(true);
  const done = () => {
    rec.endedAt = performance.now();
    if (!speechSynthesis.pending) h.onState(false);
  };
  u.onend = done;
  u.onerror = done;
  u.onboundary = (e) => h.onBoundary?.(e.charIndex, e.charLength ?? 0);
  speechSynthesis.speak(u);
  return true;
}

/** Tamil script in the text means a Tamil voice (when one is installed). */
export function langOf(text: string): "ta" | "en" {
  return /[\u0B80-\u0BFF]/.test(text) ? "ta" : "en";
}

/** Complete sentences at the start of `text` (for speaking while it streams). */
export function completeSentences(text: string): { done: string; rest: string } {
  const m = text.match(/^[\s\S]*[.!?।](?:\s|$)/);
  if (!m) return { done: "", rest: text };
  return { done: m[0], rest: text.slice(m[0].length) };
}

/** "Quiet" stops speech only. */
export function quiet() {
  if (typeof speechSynthesis !== "undefined") speechSynthesis.cancel();
  if (current && current.endedAt === null) current.endedAt = performance.now();
}

let cueCtx: AudioContext | null = null;

/** Short two-tone cue when ZENO starts listening (SOP p. 4, step 01). */
export function cue(kind: "listen" | "done" = "listen") {
  try {
    cueCtx ??= new AudioContext();
    const ctx = cueCtx;
    const t = ctx.currentTime;
    const tones = kind === "listen" ? [660, 990] : [880, 660];
    tones.forEach((f, i) => {
      const o = ctx.createOscillator();
      const g = ctx.createGain();
      o.frequency.value = f;
      o.type = "sine";
      g.gain.setValueAtTime(0, t + i * 0.09);
      g.gain.linearRampToValueAtTime(0.08, t + i * 0.09 + 0.01);
      g.gain.exponentialRampToValueAtTime(0.0001, t + i * 0.09 + 0.08);
      o.connect(g).connect(ctx.destination);
      o.start(t + i * 0.09);
      o.stop(t + i * 0.09 + 0.09);
    });
  } catch {
    // No audio output: the visible mic state still shows listening.
  }
}

/**
 * Natural phrasing for spoken replies. Broker replies are precise text for
 * the screen; the spoken version drops evidence details in parentheses and
 * keeps at most two sentences in "concise" style.
 */
export function spokenForm(text: string, style: "concise" | "conversational", name?: string): string {
  let t = text.replace(/\s*\([^)]*\)/g, "").replace(/\s+/g, " ").trim();
  if (style === "concise") {
    const sentences = t.match(/[^.!?]+[.!?]+/g) ?? [t];
    t = sentences.slice(0, 2).join(" ").trim();
  } else if (name && Math.random() < 0.25 && /^(Done|The note|Notepad|Moved|Opened)/.test(t)) {
    // Use the preferred name sparingly (SOP p. 4).
    t = `${t.replace(/\.$/, "")}, ${name}.`;
  }
  return t;
}
