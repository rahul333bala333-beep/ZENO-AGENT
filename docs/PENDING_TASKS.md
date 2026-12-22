# Pending tasks (resume here)

Last session: 2026-12-22, branch `phase3/live-mic-fixes`, build **0.3.0**. Start a new session by reading this file, `SOP_PROGRESS.md` (85 % implemented, 45 % verified live) and `git log --oneline -15`.

## 1. Needs you (about 45 minutes)

Run the installed build (or `npm run dev`) with the speech engine ready (System shows "On device · cuda/float16").

**Script A — latency and false triggers (P2.02, T02, ack target)**
1. System › Voice latency → Reset.
2. Push-to-talk, say each line once and wait for the reply: "open notepad and type latency test one", "what's my volume", "snap this left", "undo that", "what wifi am I on", "remind me in two minutes to stretch", "system status", "Zeno, stop". Repeat the set 4 times (32 utterances).
3. System › Voice latency → **Copy report**; paste it into `TEST_REPORT.md` (ack p95 must be < 1.5 s).
4. Hands-free on; leave a video or conversation playing near the mic for 10 minutes without saying "Hey Zeno"; Task history must show no new tasks.
5. Mute (mic off): the waveform is flat and typed commands still work.

**Script B — stop and barge-in (T05)**: "why is my PC slow" then Ctrl+Alt+Q within 5 s (job cancelled); ask a question with a long reply and say "quiet" while ZENO speaks.

**Script C — languages (P2.19, P2.20, T03; a Tamil speaker)**: say the 30 lines of each set in `fixtures/utterances/` (`ta-en.json`, `tanglish.json`, `ta.json`) and the 90 lines of `voice-tests-v3.json`; record per set how many ZENO understood (Task history shows the plan). Target ≥ 90 % per set.

**Script D — this window, overlay and devices (B05, U26, DV11, PS01)**
1. Click into Notepad, then ZENO, type "snap this left" → Notepad moves.
2. Settings › Floating assistant → "Always"; switch to another app; **drag the overlay** to the top-left, restart ZENO: it comes back there; press its mic button (listening toggles).
3. "switch to the power saver plan" → approve → "undo that". "lock my pc" → approve → sign in → Task history shows the step verified.

**Script E — optional pieces you can enable**
1. Conversation model: install Ollama (ollama.com), run `ollama pull qwen2.5:3b` (ZENO's recommendation for this PC), choose Ollama in Settings › Conversation model. Ask "What is the difference between RAM and storage?", "Explain that with an example", "Tamil-la sollu": answers stream and are spoken sentence by sentence.
2. Connectors: Settings › Connectors → paste your calendar's private iCal address; allow "calendar" in Permissions; "what's my next meeting?". Add IMAP server, address and an **app password**; allow "email"; "check my email" (nothing is marked read).
3. Everyday PC Controls: Permissions → on; "open whatsapp" (or any app) works without a separate grant; "move these files …" still asks for review.

## 2. Next development steps

1. **Text selection** (K09) in editable fields beyond ZENO's note (UIA TextPattern ranges, preview before replacing).
2. **Audio output device switching** (M06): needs the undocumented `IPolicyConfig` COM interface or a Settings route; decide which.
3. **Code corrections with diff preview** (DA06) and **dependency installation** (DA08, reviewed `npm install` with the lockfile).
4. **Restore from a folder backup** (F13): reviewed copy back into a new folder.
5. **Drag and drop** (K07): deliberately not implemented (blind input); revisit only with UIA patterns that verify.
6. Task priorities and per-task cancel controls in the UI (I10, I13), a live "Recovering" state (P1.22).
7. Updates: signing key, Tauri updater, progress UI and rollback (R14–R17; blocked on a certificate and an update server).

## 3. Blocked (external)

| Item | Needs |
|---|---|
| Code signing, signed updates (R15–R17) | A code-signing certificate and an update server |
| Clean install / upgrade / reinstall / uninstall / interrupted update tests (R24–R28) | A clean Windows 11 test account or VM |
| Multi-monitor, mixed DPI, overlay on a second display (B18, W07, U29) | A second display |
| VS Code workflows (DA01) | VS Code installed (Antigravity was used; any discovered editor works) |
| Live email and calendar | Your mailbox app password and calendar feed (connectors are implemented and tested with mock servers) |
| Live model answers | Ollama with a model, or a cloud key you choose to add |
| Real-microphone accuracy for Indian English, Tamil, Tanglish (P2.02, P2.19–P2.21, T02, T03) | Scripts A and C |

## 4. Known issues

* Calculator can't take every layout (its minimum size): ZENO reports "moved, but not exactly there".
* A window that is being moved can briefly be missing from "what apps are open".
* The first automation-browser request takes about 6 s (Edge start); later ones are fast.
* Startup entries are listed but not changed by ZENO (it routes you to Settings).
* Overlay drag and the mic button need the live check in Script D.
