import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import type { AppStatus, BrokerEvent } from "@zeno/contracts";
import { TopBar, type View } from "@/components/TopBar";
import { AssistantView } from "@/components/AssistantView";
import { HistoryView } from "@/components/HistoryView";
import { AutomationsView } from "@/components/AutomationsView";
import { SystemView } from "@/components/SystemView";
import { PermissionsView } from "@/components/PermissionsView";
import { DEFAULT_PREFS, SettingsPanel, type Prefs } from "@/components/SettingsPanel";
import { initialState, reduce, statusLabel } from "@/lib/store";
import { inTauri, onBrokerEvent, onNavigate, onSpeechStatus, zeno } from "@/lib/zeno";
import { quiet, speak } from "@/lib/speech";
import { useMic } from "@/hooks/useMic";

export default function App() {
  const [ui, dispatch] = useReducer(reduce, initialState);
  const [view, setView] = useState<View>("assistant");
  const [status, setStatus] = useState<AppStatus | null>(null);
  const [prefs, setPrefs] = useState<Prefs>(DEFAULT_PREFS);
  const [settings, setSettings] = useState(false);
  const [refreshKey, setRefreshKey] = useState(0);
  const [now, setNow] = useState(Date.now());
  const mic = useMic();
  const prefsRef = useRef(prefs);
  prefsRef.current = prefs;

  const refreshStatus = useCallback(() => {
    zeno.status().then(setStatus).catch(() => setStatus(null));
  }, []);

  // Theme / motion preferences.
  useEffect(() => {
    const root = document.documentElement;
    root.classList.toggle("light", prefs.theme === "light");
    root.classList.toggle("dark", prefs.theme !== "light");
    root.classList.toggle("reduce-motion", prefs.reduced_motion === "on");
  }, [prefs.theme, prefs.reduced_motion]);

  // Initial load + subscriptions.
  useEffect(() => {
    refreshStatus();
    zeno
      .prefs()
      .then((p) => setPrefs({ ...DEFAULT_PREFS, ...(p as Partial<Prefs>) }))
      .catch(() => {});
    const unsubs: Array<Promise<() => void>> = [
      onBrokerEvent((event: BrokerEvent) => {
        dispatch({ type: "broker", event, now: Date.now() });
        if (event.type === "reply") {
          const style = prefsRef.current.reply_style;
          if (style !== "silent" && !event.text.startsWith("Waiting")) {
            speak(event.text, (s) => dispatch({ type: "speaking", speaking: s }), prefsRef.current.language === "ta" ? "ta" : "en");
          }
        }
        if (event.type === "quiet") quiet();
        if (event.type === "task_state" && ["succeeded", "partial", "unverified", "failed", "cancelled", "interrupted"].includes(event.state)) {
          setRefreshKey((k) => k + 1);
        }
        if (event.type === "automation_enabled" || event.type === "stopped" || event.type === "paused") refreshStatus();
      }),
      onSpeechStatus(() => refreshStatus()),
      onNavigate((v) => setView(v as View)),
    ];
    return () => {
      unsubs.forEach((p) => p.then((f) => f()));
    };
  }, [refreshStatus]);

  // Re-label "Verified" back to "Idle" after a few seconds.
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, []);

  const label = statusLabel(ui, now);

  const stop = useCallback(async () => {
    mic.cancel();
    dispatch({ type: "mic", mic: "off" });
    quiet();
    try {
      await zeno.stopAll();
    } catch (e) {
      dispatch({ type: "local_reply", text: String(e), kind: "refusal", now: Date.now() });
    }
  }, [mic]);

  const submit = useCallback(async (text: string) => {
    dispatch({ type: "user", text, source: "typed", now: Date.now() });
    try {
      const o = await zeno.submit(text, "typed");
      if (o.intent.control === "forget_session") dispatch({ type: "forget" });
    } catch (e) {
      dispatch({ type: "local_reply", text: String(e), kind: "refusal", now: Date.now() });
    }
  }, []);

  const toggleMic = useCallback(async () => {
    if (!status?.speech.available) {
      dispatch({
        type: "local_reply",
        text: "Voice isn't available yet: the local speech engine isn't installed. Type your command instead.",
        kind: "info",
        now: Date.now(),
      });
      return;
    }
    if (mic.open) {
      dispatch({ type: "mic", mic: "transcribing" });
      const wav = await mic.finish();
      if (!wav) {
        dispatch({ type: "mic", mic: "off" });
        return;
      }
      try {
        const r = await zeno.voice(wav, prefs.language);
        dispatch({ type: "mic", mic: "off" });
        if (r.transcript) dispatch({ type: "user", text: r.transcript, source: "voice", now: Date.now() });
        else dispatch({ type: "local_reply", text: "I didn't catch that.", kind: "clarify", now: Date.now() });
        if (r.outcome?.intent.control === "forget_session") dispatch({ type: "forget" });
      } catch (e) {
        dispatch({ type: "mic", mic: "off" });
        dispatch({ type: "local_reply", text: String(e), kind: "refusal", now: Date.now() });
      }
    } else {
      quiet();
      const ok = await mic.start();
      dispatch({ type: "mic", mic: ok ? "listening" : "denied" });
      if (!ok) dispatch({ type: "local_reply", text: "I can't use the microphone. Check Windows microphone privacy settings, or type instead.", kind: "info", now: Date.now() });
    }
  }, [mic, prefs.language, status]);

  // Escape (in focus) = stop. Ctrl+Space = push to talk (in focus).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (settings) setSettings(false);
        void stop();
      } else if (e.key === " " && e.ctrlKey) {
        e.preventDefault();
        void toggleMic();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [stop, toggleMic, settings]);

  return (
    <div className="relative flex h-full flex-col">
      <TopBar view={view} onView={setView} onSettings={() => setSettings(true)} />
      {!inTauri && (
        <div role="alert" className="bg-bad/15 px-6 py-2 text-sm text-bad">
          ZENO broker not connected. This preview cannot act on the desktop; start the app with <code>npm run dev</code>.
        </div>
      )}
      {inTauri && status && !status.automation_enabled && (
        <div role="alert" className="bg-bad/15 px-6 py-2 text-sm text-bad">
          Automation is disabled: the global stop shortcut ({status.stop_shortcut}) isn't registered. {status.stop_shortcut_error ?? ""} Choose
          another one in Settings.
        </div>
      )}
      {ui.lastStop && ui.lastStop.committed.length > 0 && view === "assistant" && (
        <div role="status" className="bg-surface-2 px-6 py-2 text-sm">
          Stopped. Already done and not reversed: {ui.lastStop.committed.join("; ")}.
        </div>
      )}
      {view === "assistant" && (
        <AssistantView
          ui={ui}
          label={label}
          analyser={mic.analyser}
          speechAvailable={!!status?.speech.available}
          speechReason={status?.speech.reason ?? null}
          spokenReplies={prefs.reply_style !== "silent"}
          reducedMotion={prefs.reduced_motion === "on"}
          name={prefs.preferred_name}
          stopShortcut={status?.stop_shortcut ?? prefs.stop_shortcut}
          onSubmit={submit}
          onMic={toggleMic}
          onStop={stop}
          onPause={() => void zeno.pause()}
          onResume={() => void zeno.resume()}
          onToggleSpoken={() => {
            const next = prefs.reply_style === "silent" ? "concise" : "silent";
            if (next === "silent") quiet();
            setPrefs({ ...prefs, reply_style: next });
            void zeno.setPref("reply_style", next).catch(() => {});
          }}
          onProfile={() => setSettings(true)}
        />
      )}
      {view === "history" && <HistoryView refreshKey={refreshKey} />}
      {view === "automations" && <AutomationsView />}
      {view === "system" && <SystemView status={status} refreshKey={refreshKey} />}
      {view === "permissions" && <PermissionsView onChanged={refreshStatus} />}
      {settings && <SettingsPanel prefs={prefs} onChange={setPrefs} onClose={() => setSettings(false)} />}
    </div>
  );
}
