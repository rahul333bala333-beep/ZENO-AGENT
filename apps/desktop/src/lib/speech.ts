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
  const speaks = (v: SpeechSynthesisVoice) => v.lang.toLowerCase().startsWith(lang);
  if (name) {
    // A chosen voice is used only for a language it can speak: an English
    // voice reading Tamil script is noise.
    const v = vs.find((x) => x.name === name);
    if (v && (lang !== "ta" || speaks(v))) return v;
  }
  return vs.find(speaks) ?? (lang === "ta" ? null : (vs[0] ?? null));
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

/** ZENO's own Tamil voice (Piper in the speech engine, on this PC). */
export type NeuralSynth = (text: string, speed: number) => Promise<string>; // WAV, base64
let neural: NeuralSynth | null = null;
export function setNeuralVoice(f: NeuralSynth | null) {
  neural = f;
}

type Engine = "windows" | "neural";

/** Which voice can say this, or null: then the reply is text only. */
export function engineFor(text: string, lang: string): Engine | null {
  const l = lang === "ta" ? "ta" : speechLang(text);
  if (l === "ta") return pickVoice("ta") ? "windows" : neural ? "neural" : null;
  if (l === "tanglish" && neural) return "neural";
  return pickVoice("en") ? "windows" : null;
}

interface Item {
  text: string;
  h: SpeakHandlers;
  lang: string;
  voiceName?: string;
  rate: number;
  volume: number;
  engine: Engine;
  clip?: Promise<string | null>;
}

// One queue for both voices, so a streamed reply keeps its order and "quiet"
// or a new reply stops everything at once.
let queue: Item[] = [];
let playing: { item: Item; stop: () => void } | null = null;
let generation = 0;

const fetchClip = (it: Item) => (it.clip ??= neural ? neural(it.text, it.rate).catch(() => null) : Promise.resolve(null));

function next() {
  if (playing) return;
  const it = queue.shift();
  if (!it) return;
  const gen = generation;
  const rec = { text: it.text, endedAt: null as number | null };
  let over = false;
  const done = () => {
    if (over) return;
    over = true;
    rec.endedAt = performance.now();
    if (gen !== generation) return;
    playing = null;
    if (queue.length) next();
    else it.h.onState(false);
  };
  if (it.engine === "windows") {
    const voice = pickVoice(it.lang === "ta" || speechLang(it.text) === "ta" ? "ta" : "en", it.voiceName);
    if (!voice) return done();
    const u = new SpeechSynthesisUtterance(it.text);
    u.voice = voice;
    u.rate = it.rate;
    u.volume = it.volume;
    u.pitch = 1.0;
    u.onstart = () => it.h.onState(true);
    u.onend = done;
    u.onerror = done;
    u.onboundary = (e) => it.h.onBoundary?.(e.charIndex, e.charLength ?? 0);
    current = rec;
    playing = { item: it, stop: () => speechSynthesis.cancel() };
    speechSynthesis.speak(u);
    return;
  }
  let audio: HTMLAudioElement | null = null;
  let tick: ReturnType<typeof setInterval> | undefined;
  playing = {
    item: it,
    stop: () => {
      clearInterval(tick);
      audio?.pause();
    },
  };
  void fetchClip(it).then((b64) => {
    if (gen !== generation) return; // stopped while the clip was prepared
    if (!b64) return done();
    // The next sentence is prepared while this one plays.
    const ahead = queue.find((q) => q.engine === "neural");
    if (ahead) void fetchClip(ahead);
    const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
    const url = URL.createObjectURL(new Blob([bytes], { type: "audio/wav" }));
    audio = new Audio(url);
    audio.volume = it.volume;
    const end = () => {
      clearInterval(tick);
      URL.revokeObjectURL(url);
      done();
    };
    audio.onended = end;
    audio.onerror = end;
    audio.onplaying = () => {
      current = rec;
      it.h.onState(true);
      // No word events from a clip: step the status light at a speaking pace.
      let i = 0;
      tick = setInterval(() => it.h.onBoundary?.(i++, 1), 320);
    };
    audio.play().catch(end);
  });
}

function enqueue(text: string, h: SpeakHandlers, lang: string, voiceName: string | undefined, rate: number, volume: number): boolean {
  if (!text.trim()) return false;
  const engine = engineFor(text, lang);
  if (!engine) return false;
  const base = {
    h,
    lang,
    voiceName,
    engine,
    rate: Math.min(2, Math.max(0.6, rate || 1.05)),
    volume: Math.min(1, Math.max(0, Number.isFinite(volume) ? volume : 1)),
  };
  // Neural clips are made sentence by sentence: the first one starts sooner.
  const parts = engine === "neural" ? splitForClips(text) : [text];
  queue.push(...parts.map((t) => ({ ...base, text: t })));
  if (engine === "neural") void fetchClip(queue.find((q) => q.engine === "neural")!);
  next();
  return true;
}

/** Say this now (whatever was being said stops). False = no voice for it. */
export function speak(text: string, h: SpeakHandlers, lang = "en", voiceName?: string, rate = 1.05, volume = 1): boolean {
  quiet();
  return enqueue(text, h, lang, voiceName, rate, volume);
}

/** Queue more speech after what is playing (streamed replies, one sentence at a time). */
export function speakQueued(text: string, h: SpeakHandlers, lang = "en", voiceName?: string, rate = 1.05, volume = 1): boolean {
  return enqueue(text, h, lang, voiceName, rate, volume);
}

export function splitForClips(text: string, max = 180): string[] {
  const out: string[] = [];
  for (const s of text.match(/[^.!?।\n]+[.!?।\n]*/g) ?? [text]) {
    let rest = s.trim();
    while (rest.length > max) {
      const cut = Math.max(rest.lastIndexOf(",", max), rest.lastIndexOf(" ", max));
      const at = cut > 40 ? cut + 1 : max;
      out.push(rest.slice(0, at).trim());
      rest = rest.slice(at).trim();
    }
    if (rest) out.push(rest);
  }
  return out;
}

const TANGLISH = new Set(
  "naan nee neenga unga enga enna epdi eppadi idhu adhu indha andha seri sari aama illa illai irukku irukka irukken irukinga vanakkam nandri nalla romba konjam venum venuma vendaam vendam pannu panren pannunga panna panni pannanum pannalaam pannitten pannala panradhu sollu sollunga solren paaru paarunga paakkalaam pesuren aachu aagudhu mudiyum mudiyaadhu theriyum innum edhuvum ellam mattum aana dhaan inga anga ippo appo yen onnu rendu inimel".split(" "),
);

/** How a reply should sound: Tamil script, Tamil in English letters, or English. */
export function speechLang(text: string): "ta" | "tanglish" | "en" {
  if (/[\u0B80-\u0BFF]/.test(text)) return "ta";
  const words = text.toLowerCase().match(/[a-z]+/g) ?? [];
  const hits = words.filter((w) => TANGLISH.has(w)).length;
  return hits >= 2 || (hits === 1 && words.length <= 4) ? "tanglish" : "en";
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
  generation++;
  const was = playing;
  queue = [];
  playing = null;
  if (was) {
    was.stop();
    was.item.h.onState(false);
  }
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
