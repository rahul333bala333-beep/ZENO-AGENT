import { ChevronDown, Mic, MicOff, Plus, ShieldCheck, Square, Volume2, VolumeX } from "lucide-react";
import { useRef, useState } from "react";
import type { StatusLabel } from "@zeno/contracts";
import robot from "@/assets/brand/zeno-robot.png";
import { Waveform } from "@/components/Waveform";
import { TaskCard } from "@/components/TaskCard";
import { Kbd } from "@/components/ui/primitives";
import { isBusy, onDevice, type UiState } from "@/lib/store";
import { cn } from "@/lib/utils";

const IN_PROGRESS: StatusLabel[] = ["Listening", "Planning", "Acting", "Waiting", "Verifying"];

const SUGGESTIONS = [
  "Open Notepad and type project review at four",
  "Open Notepad",
  "Move it left",
  "What is still running?",
  "Forget this session",
];

export function AssistantView(props: {
  ui: UiState;
  label: StatusLabel;
  analyser: AnalyserNode | null;
  speechAvailable: boolean;
  speechReason: string | null;
  spokenReplies: boolean;
  reducedMotion: boolean;
  name: string;
  stopShortcut: string;
  onSubmit: (text: string) => void;
  onMic: () => void;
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
  const busy = isBusy(ui);
  const listening = ui.mic === "listening";
  const recent = ui.log.slice(-4);

  const submit = () => {
    const t = text.trim();
    if (!t) return;
    props.onSubmit(t);
    setText("");
  };

  return (
    <div className="zeno-backdrop relative flex min-h-0 flex-1 overflow-hidden">
      {/* Robot artwork (decorative; the UI stays usable without it). Blank visor, no expressions. */}
      <div aria-hidden className="robot-art pointer-events-none absolute inset-y-0 right-0 w-[52%] min-w-[420px]">
        <img
          src={robot}
          alt=""
          draggable={false}
          className={cn(
            "h-full w-full object-cover object-left-top [mask-image:linear-gradient(to_right,transparent,black_22%)]",
            listening && !props.reducedMotion && "robot-listening",
          )}
        />
        {ui.speaking && !props.reducedMotion && (
          <span className="robot-light absolute left-[33%] top-[35%] h-16 w-16 rounded-full bg-gold/40 blur-xl" />
        )}
      </div>

      <div className="scroll-thin relative z-10 w-full max-w-[760px] overflow-y-auto">
      <div className="flex min-h-full flex-col justify-center gap-6 px-[6%] pb-28 pt-8">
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

        <Waveform analyser={props.analyser} active={listening} />

        <div className="relative">
          <div className="flex h-[74px] items-center rounded-[22px] border border-line-strong bg-bg/70 pl-3 pr-2.5 backdrop-blur">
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
              onKeyDown={(e) => {
                if (e.key === "Enter") submit();
              }}
              placeholder="Type a command..."
              aria-label="Type a command"
              maxLength={10000}
              className="h-full min-w-0 flex-1 bg-transparent px-2 text-lg text-text placeholder:text-muted focus:outline-none"
            />
            <button
              onClick={props.onMic}
              aria-pressed={listening}
              aria-label={
                !props.speechAvailable ? "Voice unavailable: local speech engine not installed" : listening ? "Finish speaking" : "Start listening"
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
            onClick={props.onToggleSpoken}
            aria-pressed={props.spokenReplies}
            aria-label={props.spokenReplies ? "Spoken replies on" : "Spoken replies off"}
            title={props.spokenReplies ? "Spoken replies on (local voice)" : "Spoken replies off"}
            className="ml-auto grid h-10 w-10 place-items-center rounded-full text-text hover:bg-surface-2"
          >
            {props.spokenReplies ? <Volume2 className="h-6 w-6" /> : <VolumeX className="h-6 w-6" />}
          </button>
        </div>

        {ui.task && (
          <TaskCard task={ui.task} busy={busy} paused={ui.paused} onPause={props.onPause} onResume={props.onResume} onStop={props.onStop} />
        )}

        {recent.length > 0 && (
          <div aria-live="polite" className="space-y-1.5 text-[15px]">
            {recent.map((m) => (
              <p key={m.id} className={cn(m.role === "user" ? "text-muted" : "text-text")}>
                <span className="mr-2 text-xs uppercase tracking-wider text-muted">
                  {m.role === "user" ? (m.source === "voice" ? "You said" : "You typed") : "ZENO"}
                </span>
                {m.text}
              </p>
            ))}
          </div>
        )}
        {!props.speechAvailable && props.speechReason && (
          <p className="text-xs text-muted">Voice: {props.speechReason}</p>
        )}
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
