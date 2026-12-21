# Pending tasks (resume here)

Last session: 2026-12-21, branch `phase3/live-mic-fixes`, build 0.2.0. Start a new session by reading this file, `SOP_PROGRESS.md` and `git log --oneline -10`.

## 1. Needs you (one sitting, about 30 minutes)

Run the installed or dev build (`npm run dev`) with the speech engine ready (System shows "On device · cuda/float16").

**Script A — latency and false triggers (T02, ack target)**
1. System › Voice latency → Reset.
2. Push-to-talk, say each line once, wait for the reply: "open notepad and type latency test one", "what's my volume", "snap this left", "undo that", "what wifi am I on", "remind me in two minutes to stretch", "system status", "Zeno, stop". Repeat the set 4 times (32 utterances).
3. System › Voice latency → **Copy report**; paste it into `TEST_REPORT.md` (ack p95 must be < 1.5 s).
4. Turn on Hands-free. Leave a video or conversation playing near the mic for 10 minutes without saying "Hey Zeno". Then check Task history (expected: no new tasks) and "Ignored without acting" counts.
5. Mute (mic button off) and confirm the waveform is flat and typed commands still work.

**Script B — stop and barge-in (T05)**
1. Say "why is my PC slow" then press **Ctrl+Alt+Q** within 5 s → Automations shows the job cancelled.
2. Ask a question with a long reply and say "quiet" while ZENO speaks → speech stops, nothing else changes.

**Script C — languages (T03, needs a Tamil speaker)**
Say the 30 lines of `fixtures/utterances/ta-en.json` / `tanglish.json` / `ta.json` (at least 30 per set) and record per set how many ZENO understood correctly (Task history shows the plan). Target ≥ 90 % per set.

**Script D — this window and devices (B05, DV11, PS01)**
1. Click into Notepad, then click ZENO's window, type "snap this left" → Notepad moves (not Razer, not ZENO).
2. Minimize Notepad, with Calculator open, type "snap this left" → ZENO asks which window.
3. "switch to the power saver plan" → approve in the panel → "undo that".
4. "lock my pc" → approve → sign in again → Task history shows the step verified.

## 2. Next development steps (in order)

1. **Overlay**: drag to move, remember the position per display, mic button in the overlay.
2. **"Open Notepad beside it"**: place a new window next to the referenced one (split the work area, verify both rectangles).
3. **Recurring schedules** for routines ("every weekday at nine"): time zone, end date, skip missed runs and report them (SOP p. 8). Reuse the reminders ticker.
4. **Watchers**: download/file finished (size stable → "unconfirmed"), bounded expiry, cancel control (SOP p. 8).
5. **Plugin system**: manifest with declared tools mapped onto existing registry entries only, declared permissions, version range, enable/disable, health; no arbitrary code.
6. **Files**: copy, organize Downloads by type with a move manifest preview, duplicate detection by content hash.
7. **Documents**: text and PDF reading with page references (choose a vetted parser; needs approval for the dependency).
8. **Developer**: read `npm run build` output from a reviewed job, git status (read-only).
9. **Browser**: Playwright with a dedicated profile and allowed origins (needs approval: ~300 MB browser download).
10. **Updates**: generate a minisign key pair, configure the Tauri updater with an update endpoint, add the progress UI and rollback (needs a signing key and a server: BL).
11. Text selection and replacement in editable fields with a preview of the change.

## 3. Blocked (external)

| Item | Needs |
|---|---|
| Code signing, signed updates | A code-signing certificate and an update server |
| Clean install / upgrade / uninstall tests | A clean Windows 11 test account or VM |
| Multi-monitor, mixed DPI | A second display |
| VS Code workflows | VS Code installed (Antigravity was used) |
| Email / calendar | An authorized account connector |
| Live AI provider calls | Ollama installed, or API keys you choose to add |
| Tamil / Tanglish speech accuracy | A bilingual reviewer (Script C) |

## 4. Known issues

* The compact overlay can't be dragged; its position isn't saved.
* "Recovering" is not a live task state; recovery is reported after restart instead.
* Python itself is not bundled: the setup wizard needs Python 3.11+ installed.
* Desktop shortcut and start-at-sign-in were not exercised on a clean account.
* `zeno-cli windows` and the foreground tracker were verified with the CLI in front; with the desktop app in front it still needs Script D.
