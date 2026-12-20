// Spoken replies with *local* voices only. Online ("natural") voices send text
// to a cloud service, so they are filtered out. If no local voice exists the
// reply is shown as text only. Piper voices are a pending adapter.

export function localVoices(): SpeechSynthesisVoice[] {
  if (typeof speechSynthesis === "undefined") return [];
  return speechSynthesis.getVoices().filter((v) => v.localService);
}

export function pickVoice(lang = "en"): SpeechSynthesisVoice | null {
  const vs = localVoices();
  return vs.find((v) => v.lang.toLowerCase().startsWith(lang)) ?? vs[0] ?? null;
}

export function speak(text: string, onState: (speaking: boolean) => void, lang = "en"): boolean {
  const voice = pickVoice(lang);
  if (!voice || !text.trim()) return false;
  speechSynthesis.cancel();
  const u = new SpeechSynthesisUtterance(text);
  u.voice = voice;
  u.rate = 1.02;
  u.onstart = () => onState(true);
  u.onend = () => onState(false);
  u.onerror = () => onState(false);
  speechSynthesis.speak(u);
  return true;
}

/** "Quiet" stops speech only. */
export function quiet() {
  if (typeof speechSynthesis !== "undefined") speechSynthesis.cancel();
}
