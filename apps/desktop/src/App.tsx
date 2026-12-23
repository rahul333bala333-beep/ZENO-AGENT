import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import type { AppStatus, BrokerEvent } from "@zeno/contracts";
import { TopBar, type View } from "@/components/TopBar";
import { AssistantView } from "@/components/AssistantView";
import { HistoryView } from "@/components/HistoryView";
import { AutomationsView, type AutomationsTab } from "@/components/AutomationsView";
import { SystemView } from "@/components/SystemView";
import { PermissionsView } from "@/components/PermissionsView";
import { DEFAULT_PREFS, SettingsPanel, type Prefs } from "@/components/SettingsPanel";
import { FirstRun } from "@/components/FirstRun";
import { ViewBoundary } from "@/components/ViewBoundary";
import { initialState, isBusy, reduce, robotState, statusLabel } from "@/lib/store";
import { inTauri, onBrokerEvent, onHeard, onNavigate, onOverlayMic, onSpeechStatus, zeno } from "@/lib/zeno";
import { completeSentences, langOf, quiet, speak, speakQueued, spokenForm, setNeuralVoice } from "@/lib/speech";
import { useMic } from "@/hooks/useMic";
import { useVoiceLoop } from "@/hooks/useVoiceLoop";
import { ReviewPanel } from "@/components/ReviewPanel";
import { Notices } from "@/components/Notices";
import { emitOverlayState } from "@/lib/zeno";

const VIEW_NAMES: Record<View, string> = { assistant: "Assistant", history: "Task history", automations: "Automations", system: "System", permissions: "Permissions" };

export default function App() {
  const [ui, dispatch] = useReducer(reduce, initialState);
  const [view, setView] = useState<View>("assistant");
  const [status, setStatus] = useState<AppStatus | null>(null);
  const [prefs, setPrefs] = useState<Prefs>(DEFAULT_PREFS);
  const [settings, setSettings] = useState(false);
  const [autoTab, setAutoTab] = useState<AutomationsTab>("routines");
  const [unread, setUnread] = useState(0);
  const [setupOpen, setSetupOpen] = useState(false);
  const [refreshKey, setRefreshKey] = useState(0);
  const [now, setNow] = useState(Date.now());
  const mic = useMic();
  const prefsRef = useRef(prefs);
  prefsRef.current = prefs;
  const uiRef = useRef(ui);
  uiRef.current = ui;
  const [speechWord, setSpeechWord] = useState(0);

  const voice = useVoiceLoop({
    mic,
    dispatch,
    speechAvailable: !!status?.speech.available && status?.speech.warm_up !== "pending",
    language: prefs.language,
    handsFree: prefs.hands_free === "on",
    followups: prefs.followups_enabled === "on",
    endOfSpeechMs: Number(prefs.end_of_speech_ms) || 650,
    deviceId: prefs.microphone || undefined,
    speculative: (status?.speech.device ?? "").startsWith("cuda"),
    speaking: () => uiRef.current.speaking,
    busy: () => isBusy(uiRef.current),
    dictation: () => uiRef.current.dictation.active,
    onError: (text) => dispatch({ type: "local_reply", text, kind: "refusal", now: Date.now() }),
  });
  const streamRef = useRef<{ turn: string | null; pending: string; spoken: string }>({ turn: null, pending: "", spoken: "" });
  const voiceRef = useRef(voice);
  voiceRef.current = voice;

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
      .then((p) => {
        const merged = { ...DEFAULT_PREFS, ...(p as Partial<Prefs>) };
        setPrefs(merged);
        if (merged.setup_done !== "on") setSetupOpen(true);
      })
      .catch(() => {});
    const unsubs: Array<Promise<() => void>> = [
      onBrokerEvent((event: BrokerEvent) => {
        dispatch({ type: "broker", event, now: Date.now() });
        voiceRef.current.onBroker(event);
        // Streamed conversation: speak each sentence as soon as it is complete.
        if (event.type === "reply_chunk") {
          const p = prefsRef.current;
          const st = streamRef.current;
          if (st.turn !== event.turn_id) streamRef.current = { turn: event.turn_id, pending: "", spoken: "" };
          const cur = streamRef.current;
          cur.pending += event.text;
          const { done, rest } = completeSentences(cur.pending);
          if (done && p.reply_style !== "silent") {
            cur.pending = rest;
            cur.spoken += done;
            speakQueued(
              done,
              {
                onState: (s) => {
                  dispatch({ type: "speaking", speaking: s });
                  voiceRef.current.onSpeaking(s);
                },
              },
              p.language === "ta" ? "ta" : langOf(done),
              p.voice_name || undefined,
              Number(p.response_speed) || 1.05,
              Number(p.voice_volume) || 1,
            );
          }
        }
        if (event.type === "reply") {
          const p = prefsRef.current;
          const style = p.reply_style;
          // A streamed reply: only the part not spoken yet.
          const streamed = streamRef.current.turn !== null && streamRef.current.spoken && event.text.startsWith(streamRef.current.spoken.trim());
          const toSay = streamed ? event.text.slice(streamRef.current.spoken.trim().length) : event.text;
          streamRef.current = { turn: null, pending: "", spoken: "" };
          if (streamed && !toSay.trim()) {
            // everything was spoken while it streamed
          } else if (style !== "silent" && toSay && !toSay.startsWith("Waiting")) {
            (streamed ? speakQueued : speak)(
              spokenForm(toSay, style, p.preferred_name),
              {
                onState: (s) => {
                  dispatch({ type: "speaking", speaking: s });
                  voiceRef.current.onSpeaking(s);
                },
                onBoundary: () => setSpeechWord((w) => w + 1),
              },
              p.language === "ta" ? "ta" : langOf(toSay),
              p.voice_name || undefined,
              Number(p.response_speed) || 1.05,
              Number(p.voice_volume) || 1,
            );
          }
        }
        if (event.type === "quiet") quiet();
        // The global shortcut, the tray Stop and "Zeno, stop" all arrive here:
        // close the microphone and silence speech as well as the broker work.
        if (event.type === "stopped") voiceRef.current.stopVoice();
        if (event.type === "task_state" && ["succeeded", "partial", "unverified", "failed", "cancelled", "interrupted"].includes(event.state)) {
          setRefreshKey((k) => k + 1);
        }
        if (event.type === "automation_enabled" || event.type === "stopped" || event.type === "paused") refreshStatus();
        if (event.type === "notify") setUnread((n) => n + 1);
      }),
      onSpeechStatus(() => {
        refreshStatus();
        // ZENO's own Tamil voice, once the speech engine is up.
        zeno
          .voiceStatus()
          .then((v) => setNeuralVoice(v.tamil_voice ? (t, r) => zeno.speakClip(t, r) : null))
          .catch(() => setNeuralVoice(null));
      }),
      onHeard((h) => voiceRef.current.onHeard(h.text)),
      onNavigate((v) => setView(v as View)),
      onOverlayMic(() => void voiceRef.current.toggle()),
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

  // Microphone lost or replaced while open: say so once (no silent failure).
  useEffect(() => {
    if (mic.error === "disconnected") dispatch({ type: "local_reply", text: "The microphone was disconnected. I'll reconnect when one is back; you can type meanwhile.", kind: "info", now: Date.now() });
    if (mic.error === "selected-missing") dispatch({ type: "local_reply", text: "Your selected microphone isn't available, so I'm using the default one.", kind: "info", now: Date.now() });
  }, [mic.error]);

  const label = statusLabel(ui, now);

  // Compact overlay: only while ZENO works, listens or waits for a review and
  // the main window is not in front. It never takes focus.
  const [mainFocused, setMainFocused] = useState(document.hasFocus());
  useEffect(() => {
    const on = () => setMainFocused(true);
    const off = () => setMainFocused(false);
    window.addEventListener("focus", on);
    window.addEventListener("blur", off);
    return () => {
      window.removeEventListener("focus", on);
      window.removeEventListener("blur", off);
    };
  }, []);
  const busy = isBusy(ui);
  const listening = ui.mic === "listening" || ui.mic === "armed";
  // "always": a floating assistant whenever the main window isn't in front.
  const overlayWanted = inTauri && !mainFocused && (prefs.overlay === "always" || (prefs.overlay === "on" && (busy || !!ui.review || listening || ui.speaking)));
  useEffect(() => {
    void zeno.overlay(overlayWanted).catch(() => {});
  }, [overlayWanted]);
  const currentStep = ui.task ? ui.task.plan.find((p) => !ui.task!.steps[p.ordinal])?.summary ?? ui.task.plan.at(-1)?.summary ?? null : null;
  useEffect(() => {
    if (!overlayWanted) return;
    void emitOverlayState({
      label,
      robot: robotState(ui),
      step: busy ? currentStep : null,
      app: ui.task?.target?.app ?? null,
      paused: ui.paused,
      busy,
      review: ui.review?.title ?? null,
      listening,
      steps: ui.task?.plan.map((p) => ({ text: p.summary, status: ui.task!.steps[p.ordinal]?.status ?? null })),
      reply: ui.streaming?.text ?? [...ui.log].reverse().find((l) => l.role === "zeno")?.text ?? null,
    }).catch(() => {});
  }, [overlayWanted, label, ui, busy, currentStep, listening]);

  const stop = useCallback(async () => {
    voiceRef.current.stopVoice();
    if (prefsRef.current.hands_free === "on") {
      // Stop also ends hands-free listening; the user re-arms it explicitly.
      setPrefs((p) => ({ ...p, hands_free: "off" }));
      void zeno.setPref("hands_free", "off").catch(() => {});
    }
    try {
      await zeno.stopAll();
    } catch (e) {
      dispatch({ type: "local_reply", text: String(e), kind: "refusal", now: Date.now() });
    }
  }, []);

  const submit = useCallback(async (text: string) => {
    dispatch({ type: "user", text, source: "typed", now: Date.now() });
    try {
      // Keyboard literal mode while dictating.
      const o = uiRef.current.dictation.active ? await zeno.dictateTyped(text) : await zeno.submit(text, "typed");
      if (o.intent.control === "forget_session") dispatch({ type: "forget" });
    } catch (e) {
      dispatch({ type: "local_reply", text: String(e), kind: "refusal", now: Date.now() });
    }
  }, []);

  const toggleMic = voice.toggle;

  // Preferences also change by voice ("remember that …"): show what is saved.
  const openSettings = useCallback(() => {
    setSettings(true);
    zeno
      .prefs()
      .then((p) => setPrefs({ ...DEFAULT_PREFS, ...(p as Partial<Prefs>) }))
      .catch(() => {});
  }, []);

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
      <TopBar
        view={view}
        onView={setView}
        onSettings={() => openSettings()}
        unread={unread}
        onNotifications={() => {
          setView("automations");
          setAutoTab("notifications");
          setUnread(0);
        }}
      />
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
      <ViewBoundary key={view} name={VIEW_NAMES[view]}>
        {view === "assistant" && (
          <AssistantView
            ui={ui}
            label={label}
            analyser={mic.analyser}
            robot={robotState(ui)}
            speechWord={speechWord}
            handsFree={prefs.hands_free === "on"}
            voicePhase={voice.phase}
            followUpEndsAt={voice.followUpEndsAt}
            speechDevice={status?.speech.device ?? null}
            speechWarming={status?.speech.warm_up === "pending"}
            onToggleHandsFree={() => {
              const next = prefs.hands_free === "on" ? "off" : "on";
              setPrefs({ ...prefs, hands_free: next });
              void zeno.setPref("hands_free", next).catch(() => {});
            }}
            onEndDictation={() => void zeno.endDictation().catch(() => {})}
            onCloseFiles={() => dispatch({ type: "clear_files" })}
            speechAvailable={!!status?.speech.available}
            speechReason={status?.speech.reason ?? null}
            spokenReplies={prefs.reply_style !== "silent"}
            reducedMotion={prefs.reduced_motion === "on"}
            name={prefs.preferred_name}
            stopShortcut={status?.stop_shortcut ?? prefs.stop_shortcut}
            onSubmit={submit}
            onMic={toggleMic}
            onAboutToTalk={() => void zeno.warmConversation().catch(() => {})}
            onStop={stop}
            onPause={() => void zeno.pause()}
            onResume={() => void zeno.resume()}
            onToggleSpoken={() => {
              const next = prefs.reply_style === "silent" ? "concise" : "silent";
              if (next === "silent") quiet();
              setPrefs({ ...prefs, reply_style: next });
              void zeno.setPref("reply_style", next).catch(() => {});
            }}
            onProfile={() => openSettings()}
          />
        )}
        {view === "history" && <HistoryView refreshKey={refreshKey} />}
        {view === "automations" && (
          <AutomationsView
            liveJobs={ui.jobs}
            refreshKey={refreshKey + unread}
            tab={autoTab}
            onTab={(t) => {
              setAutoTab(t);
              if (t === "notifications") setUnread(0);
            }}
            unread={autoTab === "notifications" ? 0 : unread}
          />
        )}
        {view === "system" && <SystemView status={status} refreshKey={refreshKey} />}
        {view === "permissions" && <PermissionsView onChanged={refreshStatus} />}
      </ViewBoundary>
      {settings && (
        <ViewBoundary name="Settings" onClose={() => setSettings(false)}>
          <SettingsPanel
            prefs={prefs}
            onChange={setPrefs}
            onClose={() => setSettings(false)}
            onSetup={() => {
              setSettings(false);
              setSetupOpen(true);
            }}
          />
        </ViewBoundary>
      )}
      {setupOpen && (
        <ViewBoundary name="Setup" onClose={() => setSetupOpen(false)}>
          <FirstRun
            prefs={prefs}
            onPrefs={setPrefs}
            onDone={() => {
              setSetupOpen(false);
              refreshStatus();
            }}
          />
        </ViewBoundary>
      )}
      <Notices notices={ui.notices} onDismiss={(id) => dispatch({ type: "dismiss_notice", id })} />
      {ui.review && (
        <ReviewPanel
          review={ui.review}
          onAnswer={(approve) => {
            const id = ui.review!.id;
            void zeno.resolveReview(id, approve).catch((e) => dispatch({ type: "local_reply", text: String(e), kind: "info", now: Date.now() }));
          }}
        />
      )}
    </div>
  );
}
