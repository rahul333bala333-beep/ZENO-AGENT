import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { engineFor, pickVoice, quiet, setNeuralVoice, speak, speakQueued, speechLang, splitForClips } from "./speech";

const said: string[] = [];
let ends: Array<() => void> = [];

class FakeAudio {
  volume = 1;
  onended: (() => void) | null = null;
  onerror: (() => void) | null = null;
  onplaying: (() => void) | null = null;
  paused = false;
  play() {
    said.push("clip");
    this.onplaying?.();
    ends.push(() => !this.paused && this.onended?.());
    return Promise.resolve();
  }
  pause() {
    this.paused = true;
  }
}

const flush = async () => {
  for (let i = 0; i < 8; i++) await Promise.resolve();
};

beforeEach(() => {
  said.length = 0;
  ends = [];
  const voices = [{ name: "Zira", lang: "en-US", localService: true }];
  vi.stubGlobal("speechSynthesis", { getVoices: () => voices, cancel: () => {}, speak: (u: { text: string; onstart: () => void; onend: () => void }) => { said.push(u.text); u.onstart(); ends.push(() => u.onend()); } });
  vi.stubGlobal("SpeechSynthesisUtterance", class { constructor(public text: string) {} });
  vi.stubGlobal("Audio", FakeAudio);
  URL.createObjectURL = () => "blob:x";
  URL.revokeObjectURL = () => {};
});
afterEach(() => {
  quiet();
  setNeuralVoice(null);
  vi.unstubAllGlobals();
});

describe("reply voices", () => {
  it("never reads Tamil script with an English voice", () => {
    expect(pickVoice("ta")).toBeNull();
    expect(pickVoice("ta", "Zira")).toBeNull();
    expect(engineFor("சரி, பார்க்கிறேன்.", "auto")).toBeNull();
    expect(speak("சரி, பார்க்கிறேன்.", { onState: () => {} })).toBe(false);
    setNeuralVoice(async () => "AAAA");
    expect(engineFor("சரி, பார்க்கிறேன்.", "auto")).toBe("neural");
    expect(engineFor("Seri, naan check panren.", "en")).toBe("neural");
    expect(engineFor("The battery is at 90 percent.", "en")).toBe("windows");
  });

  it("tells Tanglish from English", () => {
    expect(speechLang("Seri, naan check panren")).toBe("tanglish");
    expect(speechLang("Opened Calculator.")).toBe("en");
    expect(speechLang("Calculator திறந்தாச்சு")).toBe("ta");
  });

  it("keeps the order of a mixed reply and reports the end once", async () => {
    setNeuralVoice(async () => "AAAA");
    const states: boolean[] = [];
    const h = { onState: (s: boolean) => states.push(s) };
    speakQueued("First in English. ", h);
    speakQueued("இது இரண்டாவது.", h);
    expect(said).toEqual(["First in English. "]);
    ends.shift()!();
    await flush();
    expect(said).toEqual(["First in English. ", "clip"]);
    ends.shift()!();
    expect(states).toEqual([true, true, false]);
  });

  it("quiet stops at once, also a clip still being prepared", async () => {
    let give: (s: string) => void = () => {};
    setNeuralVoice(() => new Promise((r) => (give = r)));
    const states: boolean[] = [];
    speak("நான் பேசுகிறேன்.", { onState: (s) => states.push(s) });
    quiet();
    give("AAAA");
    await flush();
    expect(said).toEqual([]);
    expect(states).toEqual([false]);
  });

  it("cuts long text into clips at sentences", () => {
    expect(splitForClips("ஒன்று. இரண்டு!")).toEqual(["ஒன்று.", "இரண்டு!"]);
    expect(splitForClips("a ".repeat(200)).every((p) => p.length <= 180)).toBe(true);
  });
});
