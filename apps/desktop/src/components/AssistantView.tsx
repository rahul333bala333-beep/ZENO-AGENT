import { ChevronDown, Ear, EarOff, Mic, MicOff, Plus, ShieldCheck, Square, Type, Volume2, VolumeX } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { StatusLabel } from "@zeno/contracts";
import { Robot } from "@/components/Robot";
import { Waveform } from "@/components/Waveform";
import { TaskCard } from "@/components/TaskCard";
import { FileResults } from "@/components/Notices";
import { Kbd } from "@/components/ui/primitives";
import type { VoicePhase } from "@/hooks/useVoiceLoop";
import { isBusy, onDevice, type RobotState, type UiState } from "@/lib/store";
import { cn } from "@/lib/utils";

const IN_PROGRESS: StatusLabel[] = ["Listening", "Planning", "Acting", "Waiting", "Verifying"];

const SUGGESTIONS = [
  "Open Notepad and type project review at four",
  "Open Calculator and switch back to Notepad",
  "Snap this left",
  "Pause the music. What's my volume?",
  "Why is my PC slow?",
  "What's on my screen?",
  "Start dictation",
  "What is still running?",
  "Forget this session",
];

function Countdown({ until }: { until: number }) {
  const [left, setLeft] = useState(Math.max(0, until - performance.now()));
  useEffect(() => {
    const t = setInterval(() => setLeft(Math.max(0, until - performance.now())), 200);
    return () => clearInterval(t);
  }, [until]);
  if (left <= 0) return null;
  return (
    <span role="timer" aria-label={`Listening for a follow-up, ${Math.ceil(left / 1000)} seconds left`} className="inline-flex items-center gap-2">
      <span className="relative h-1.5 w-24 overflow-hidden rounded-full bg-line">
        <span className="absolute inset-y-0 left-0 bg-gold" style={{ width: `${(left / 8000) * 100}%` }} />
      </span>
      <span className="tabular-nums">{Math.ceil(left / 1000)} s</span>
    </span>
  );
}

export function AssistantView(props: {
  ui: UiState;
  label: StatusLabel;
  analyser: AnalyserNode | null;
  robot: RobotState;
  speechWord: number;
  handsFree: boolean;
  voicePhase: VoicePhase;
  followUpEndsAt: number | null;
  speechDevice: string | null;
  speechWarming: boolean;
  onToggleHandsFree: () => void;
  onEndDictation: () => void;
  onCloseFiles: () => void;
  speechAvailable: boolean;
  speechReason: string | null;
  spokenReplies: boolean;
  reducedMotion: boolean;
  name: string;
  stopShortcut: string;
  onSubmit: (text: string) => void;
  onMic: () => void;
  /** The owner is about to speak or type (loads the local model early). */
  onAboutToTalk?: () => void;
  onStop: () => void;
  onPause: () => void;
  onResume: () => void;
  onToggleSpoken: () => void;
  onProfile: () => void;
}) {
  const { ui, label } = props;
  const [text, setText] = useState("");
  const [menu, setMenu] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  // The newest answer is what the owner wants to see: follow it.
  const endRef = useRef<HTMLDivElement>(null);
  const said = props.ui.log.length + (props.ui.streaming?.text.length ?? 0);
  useEffect(() => {
    if (said) endRef.current?.scrollIntoView({ block: "nearest" });
  }, [said]);
  const busy = isBusy(ui);
  const listening = ui.mic === "listening";
  const armed = ui.mic === "armed";
  const dictating = ui.dictation.active;
  const recent = ui.log.slice(-4);

  const submit = () => {
    const t = text.trim();
    if (!t) return;
    props.onSubmit(t);
    setText("");
  };

  return (
    <div className="zeno-backdrop relative flex min-h-0 flex-1 overflow-hidden">
      {/* Robot (decorative; the UI stays usable without it). Blank visor, no expressions. */}
      <div aria-hidden className="robot-art pointer-events-none absolute inset-y-0 right-0 w-[56%] min-w-[420px]">
        <Robot state={props.robot} analyser={props.analyser} speechWord={props.speechWord} reducedMotion={props.reducedMotion} />
      </div>

      {/* The conversation scrolls above the profile button, never under it. */}
      <div className="scroll-thin relative z-10 mb-24 w-full max-w-[760px] overflow-y-auto">
      <div className="flex min-h-full flex-col justify-center gap-6 px-[6%] pb-4 pt-8">
        <div className="h-7">
          {onDevice(label) && (
            <div className="inline-flex items-center gap-2 text-lg text-text/90">
              <ShieldCheck className="h-6 w-6" aria-hidden /> On device
            </div>
          )}
        </div>

        <h1 className="font-display text-6xl font-bold tracking-tight" aria-live="polite">
          {label}
          {IN_PROGRESS.includes(label) && (
            <span aria-hidden className="ml-1 text-gold">
              <span className="status-dot">.</span>
              <span className="status-dot">.</span>
              <span className="status-dot">.</span>
            </span>
          )}
        </h1>

        {dictating && (
          <div role="status" className="flex items-center gap-3 rounded-xl border border-gold/60 bg-gold/10 px-4 py-2 text-sm">
            <Type className="h-4 w-4 text-gold" aria-hidden />
            <span>
              <strong>Dictation</strong> — everything you say or type goes into “{ui.dictation.document ?? "the new note"}” word for word. Say
              “Zeno, end dictation” to finish.
            </span>
            <button onClick={props.onEndDictation} className="ml-auto rounded-lg border border-line-strong px-3 py-1 font-semibold hover:bg-surface-2">
              End dictation
            </button>
          </div>
        )}

        <Waveform analyser={props.analyser} active={listening || armed} />

        <div className="-mt-3 flex h-5 items-center gap-4 pl-1 text-sm text-muted" aria-live="polite">
          {armed && props.voicePhase === "armed" && !props.followUpEndsAt && <span>Say “Hey Zeno”</span>}
          {props.followUpEndsAt && <Countdown until={props.followUpEndsAt} />}
          {props.speechWarming && <span>Loading the speech model…</span>}
        </div>

        <div className="sticky top-3 z-20">
          <div className="flex h-[74px] items-center rounded-[22px] border border-line-strong bg-bg/95 pl-3 pr-2.5 backdrop-blur">
            <button
              aria-label="Suggestions"
              aria-expanded={menu}
              onClick={() => setMenu((m) => !m)}
              className="grid h-11 w-11 place-items-center rounded-full text-text hover:bg-surface-2"
            >
              <Plus className="h-6 w-6" />
            </button>
            <div className="mx-2 h-8 w-px bg-line" aria-hidden />
            <input
              ref={inputRef}
              value={text}
              onChange={(e) => setText(e.target.value)}
              onFocus={props.onAboutToTalk}
              onKeyDown={(e) => {
                if (e.key === "Enter") submit();
              }}
              placeholder={dictating ? "Type text to add literally…" : "Type a command..."}
              aria-label={dictating ? "Dictation text" : "Type a command"}
              maxLength={10000}
              className="h-full min-w-0 flex-1 bg-transparent px-2 text-lg text-text placeholder:text-muted focus:outline-none"
            />
            <button
              onClick={() => {
                props.onAboutToTalk?.();
                props.onMic();
              }}
              aria-pressed={listening}
              aria-label={
                !props.speechAvailable ? "Voice unavailable: local speech engine not ready" : listening ? "Finish speaking now" : "Start listening"
              }
              title={!props.speechAvailable ? props.speechReason ?? "Voice unavailable" : listening ? "Finish speaking" : "Push to talk"}
              className={cn(
                "grid h-14 w-14 place-items-center rounded-full transition",
                props.speechAvailable ? "bg-gold text-on-gold hover:brightness-105" : "border border-line-strong text-muted",
                listening && "ring-4 ring-gold/30",
              )}
            >
              {props.speechAvailable ? <Mic className="h-7 w-7" /> : <MicOff className="h-6 w-6" />}
            </button>
          </div>
          {menu && (
            <ul role="menu" className="absolute left-0 top-[82px] z-30 w-[420px] rounded-xl border border-line bg-surface p-1 shadow-2xl">
              {SUGGESTIONS.map((s) => (
                <li key={s}>
                  <button
                    role="menuitem"
                    className="w-full rounded-lg px-3 py-2 text-left text-sm hover:bg-surface-2"
                    onClick={() => {
                      setText(s);
                      setMenu(false);
                      inputRef.current?.focus();
                    }}
                  >
                    {s}
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>

        <div className="flex items-center gap-6 pl-3">
          <button onClick={props.onStop} className="inline-flex items-center gap-3 text-[17px] font-semibold text-text">
            <Square className="h-4 w-4 fill-gold text-gold" aria-hidden />
            {listening ? "Stop listening" : busy ? "Stop" : "Stop everything"}
            <Kbd>Esc</Kbd>
          </button>
          <span className="text-xs text-muted">Global stop: {props.stopShortcut}</span>
          <button
            onClick={props.onToggleHandsFree}
            disabled={!props.speechAvailable}
            aria-pressed={props.handsFree}
            aria-label={props.handsFree ? "Hands-free on: say Hey Zeno. Click to turn off and close the microphone." : "Hands-free off"}
            title={props.handsFree ? "Hands-free on (Hey Zeno)" : "Hands-free off"}
            className={cn(
              "ml-auto inline-flex h-10 items-center gap-2 rounded-full px-3 text-sm hover:bg-surface-2 disabled:opacity-40",
              props.handsFree && "text-gold",
            )}
          >
            {props.handsFree ? <Ear className="h-5 w-5" /> : <EarOff className="h-5 w-5" />}
            {props.handsFree ? "Hands-free" : "Push to talk"}
          </button>
          <button
            onClick={props.onToggleSpoken}
            aria-pressed={props.spokenReplies}
            aria-label={props.spokenReplies ? "Spoken replies on" : "Spoken replies off"}
            title={props.spokenReplies ? "Spoken replies on (local voice)" : "Spoken replies off"}
            className="grid h-10 w-10 place-items-center rounded-full text-text hover:bg-surface-2"
          >
            {props.spokenReplies ? <Volume2 className="h-6 w-6" /> : <VolumeX className="h-6 w-6" />}
          </button>
        </div>

        {ui.task && (
          <TaskCard task={ui.task} busy={busy} paused={ui.paused} onPause={props.onPause} onResume={props.onResume} onStop={props.onStop} />
        )}

        <FileResults files={ui.files} onClose={props.onCloseFiles} />

        {(recent.length > 0 || ui.streaming) && (
          <div aria-live="polite" className="space-y-1.5 text-[15px]">
            {recent.map((m) => (
              <p key={m.id} className={cn(m.role === "user" ? "text-muted" : "text-text")}>
                <span className="mr-2 text-xs uppercase tracking-wider text-muted">
                  {m.role === "user" ? (m.source === "voice" ? "You said" : "You typed") : "ZENO"}
                </span>
                {m.text}
              </p>
            ))}
            {ui.streaming && (
              <p className="text-text" aria-live="polite">
                <span className="mr-2 text-xs uppercase tracking-wider text-muted">ZENO</span>
                {ui.streaming.text}
                <span aria-hidden className="ml-0.5 animate-pulse text-gold">▍</span>
              </p>
            )}
          </div>
        )}
        {!props.speechAvailable && props.speechReason && (
          <p className="text-xs text-muted">Voice: {props.speechReason}</p>
        )}
        {props.speechAvailable && props.speechDevice && (
          <p className="text-xs text-muted">Speech on this PC · {props.speechDevice.startsWith("cuda") ? "GPU" : "CPU"} ({props.speechDevice})</p>
        )}
        <div ref={endRef} aria-hidden />
      </div>
      </div>

      <button onClick={props.onProfile} className="absolute bottom-6 left-[3%] z-10 flex items-center gap-3 rounded-full py-1 pr-3 hover:bg-surface-2">
        <span className="grid h-12 w-12 place-items-center rounded-full bg-surface-2 text-lg font-semibold">
          {(props.name || "?").slice(0, 1).toUpperCase()}
        </span>
        <span className="text-[17px]">{props.name || "Set your name"}</span>
        <ChevronDown className="h-4 w-4" aria-hidden />
      </button>
    </div>
  );
}
