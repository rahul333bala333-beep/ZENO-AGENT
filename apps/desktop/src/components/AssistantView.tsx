import { ChevronDown, Ear, EarOff, Mic, MicOff, Plus, ShieldCheck, Type, Volume2, VolumeX } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { StatusLabel } from "@zeno/contracts";
import { ZenoRobot } from "@/components/robot/ZenoRobot";
import { Waveform } from "@/components/Waveform";
import { TaskCard } from "@/components/TaskCard";
import { FileResults } from "@/components/Notices";
import "@/components/assistant.css";
import type { VoicePhase } from "@/hooks/useVoiceLoop";
import { useWindowShown } from "@/hooks/useWindowShown";
import { isBusy, onDevice, type RobotState, type UiState } from "@/lib/store";
import { cn } from "@/lib/utils";

const IN_PROGRESS: StatusLabel[] = ["Listening", "Planning", "Acting", "Waiting", "Verifying"];

/** The state's own words on this page; the state itself comes from the store. */
const SHOWN: Partial<Record<StatusLabel, string>> = { Idle: "Ready", Planning: "Thinking", Acting: "Executing" };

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
  const shown = useWindowShown();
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

  const speaking = props.robot === "speaking" && !IN_PROGRESS.includes(label);
  const engine = props.speechDevice ? `speech on this PC, ${props.speechDevice.startsWith("cuda") ? "GPU" : "CPU"} (${props.speechDevice})` : null;

  return (
    <div className="ivory zeno-scene">
      <div className="zeno-stage">
      {/* Decorative: the page stays usable without it. */}
      <div aria-hidden className="zeno-portrait">
        <ZenoRobot active={!props.reducedMotion && shown} />
      </div>

      {/* The conversation scrolls above the profile button, never under it. */}
      <div className="scroll-thin zeno-panel">
      <div className="zeno-column">
        <div className="zeno-device zeno-inset">
          {onDevice(label) && (
            <>
              <ShieldCheck aria-hidden /> On device
            </>
          )}
        </div>

        <h1 className="zeno-status zeno-inset font-display" aria-live="polite">
          {speaking ? "Speaking" : (SHOWN[label] ?? label)}
          {(speaking || IN_PROGRESS.includes(label)) && (
            <span aria-hidden>
              <span className="status-dot" />
              <span className="status-dot" />
              <span className="status-dot" />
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

        <div className="zeno-hint zeno-inset" aria-live="polite">
          {armed && props.voicePhase === "armed" && !props.followUpEndsAt && <span>Say “Hey Zeno”</span>}
          {props.followUpEndsAt && <Countdown until={props.followUpEndsAt} />}
          {props.speechWarming && <span>Loading the speech model…</span>}
        </div>

        <div className="zeno-command">
          <div className="zeno-command__bar">
            <button aria-label="Suggestions" aria-expanded={menu} onClick={() => setMenu((m) => !m)} className="zeno-command__plus">
              <Plus />
            </button>
            <div className="zeno-command__rule" aria-hidden />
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
              className="zeno-command__input"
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
              title={!props.speechAvailable ? props.speechReason ?? "Voice unavailable" : `${listening ? "Finish speaking" : "Push to talk"}${engine ? ` · ${engine}` : ""}`}
              data-off={props.speechAvailable ? undefined : ""}
              className="zeno-command__mic"
            >
              {props.speechAvailable ? <Mic strokeWidth={2.4} /> : <MicOff />}
            </button>
          </div>
          {menu && (
            <ul role="menu" className="absolute left-0 top-[calc(100%+8px)] z-30 w-[420px] max-w-full rounded-xl border border-line bg-surface p-1">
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

        <div className="zeno-controls">
          <button onClick={props.onStop} title={`Global stop: ${props.stopShortcut}`} className="zeno-controls__stop">
            {listening ? "Stop listening" : busy ? "Stop" : "Stop everything"}
            <kbd className="zeno-controls__esc">Esc</kbd>
          </button>
          <div className="zeno-controls__right">
            <button
              onClick={props.onToggleSpoken}
              aria-pressed={props.spokenReplies}
              aria-label={props.spokenReplies ? "Spoken replies on" : "Spoken replies off"}
              title={props.spokenReplies ? "Spoken replies on (local voice)" : "Spoken replies off"}
              className="zeno-controls__icon"
            >
              {props.spokenReplies ? <Volume2 /> : <VolumeX />}
            </button>
            <button
              onClick={props.onToggleHandsFree}
              disabled={!props.speechAvailable}
              aria-pressed={props.handsFree}
              aria-label={props.handsFree ? "Hands-free on: say Hey Zeno. Click to turn off and close the microphone." : "Hands-free off"}
              title={props.handsFree ? "Hands-free on (Hey Zeno)" : "Hands-free off (push to talk)"}
              className={cn("zeno-controls__icon is-minor", props.handsFree && "is-on")}
            >
              {props.handsFree ? <Ear /> : <EarOff />}
              {props.handsFree && "Hands-free"}
            </button>
          </div>
        </div>

        <div className="zeno-talk">
        {ui.task && (
          <TaskCard task={ui.task} busy={busy} paused={ui.paused} onPause={props.onPause} onResume={props.onResume} onStop={props.onStop} />
        )}

        <FileResults files={ui.files} onClose={props.onCloseFiles} />

        {(recent.length > 0 || ui.streaming) && (
          <div aria-live="polite" className="space-y-1.5">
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
        </div>
        <div ref={endRef} aria-hidden />
      </div>
      </div>

      <button onClick={props.onProfile} className="zeno-profile">
        <span className="zeno-profile__avatar">{(props.name || "?").slice(0, 1).toUpperCase()}</span>
        <span>{props.name || "Set your name"}</span>
        <ChevronDown aria-hidden />
      </button>
      </div>
    </div>
  );
}
