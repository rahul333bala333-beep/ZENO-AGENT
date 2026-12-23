# Bug fix report

Each entry: symptom, root cause as verified, fix, evidence. Earlier fixes (false triggers from prompt echo, Tamil status questions, cancel wording, test script on PowerShell 5.1) are in `TEST_REPORT.md`.

## 1. "This" picked a Razer helper instead of the window behind ZENO

* **Symptom.** With ZENO in front, "snap this left" targeted the wrong window or was refused as an unapproved app, although Notepad or Calculator was the window the user had been using.
* **Root cause (live, this PC).** `previous_window()` took the first top-level window in Z order that was visible, uncloaked, unowned, not a tool window and titled. `zeno-cli windows` showed the first such window is `razerappengine.exe` → `RzMonitorForegroundWindow`: **topmost, 0 × 0 pixels, titled**, always above every app. The NVIDIA GeForce Overlay (`nvidia share.exe`, CEF-OSC-WIDGET, 1920 × 1080) is a second candidate of the same kind. Minimized windows also passed (IsWindowVisible is true for them), and ZENO's WebView2 helper processes have their own pids.
* **Fix.** `broker/src/winselect.rs`, a portable selector with explicit exclusion reasons: ZENO and its child processes, invisible, cloaked, minimized, shell surfaces (taskbar, desktop, Start, search, input host…), vendor helpers by image name (Razer, NVIDIA overlay, AMD, Logitech, SteelSeries, iCUE, Armoury Crate, Afterburner/RTSS, Discord overlay, Overwolf, OneDrive, WebView2), owned, tool and no-activate windows, fully transparent layered windows, disabled, untitled, smaller than 120 × 60, off every monitor. A foreground tracker (4 Hz, re-evaluated only when the foreground changes) remembers the last eligible non-ZENO foreground window by hwnd + pid + process start time; it wins over Z order. If the remembered window was minimized or closed, or a topmost window sits in front of a normal one with no history, ZENO asks "Which window do you mean: Calculator or Notepad?". An unapproved intended window is returned as is and refused by policy; it is never replaced with the next approved one. Identity is still rechecked at dispatch.
* **Evidence.** 10 unit tests, 2 workflow tests; live `zeno-cli windows` dump; live session on the real adapter: open Calculator → snap this left → undo → open Notepad and type → snap this right → undo → snap calculator right → undo: **8/8 verified**.

## 2. Microphone failures all reported as "denied"

* **Symptom.** Any failure to open the microphone produced "I can't use the microphone. Check Windows microphone privacy settings".
* **Root cause.** `useVoiceLoop` ignored the reason `useMic` had recorded (denied / no device / other) because it was only stored in React state, not available synchronously.
* **Fix.** `useMic.lastError()`; three accurate messages (privacy block, no device, device busy).

## 3. Microphone selection setting had no effect

* **Symptom.** Requirement "microphone device selection"; a `microphone` preference was allowed by the broker and `useMic` accepted a `deviceId`, but nothing passed it, so the Windows default device was always used.
* **Fix.** Microphone picker in Settings › Voice and in the setup wizard; `App` passes it to the voice loop. If the chosen device is missing, ZENO uses the default and says so.

## 4. Microphone unplugged while listening

* **Symptom/risk.** The stream's track ended but the `AudioContext` and processor stayed allocated and hands-free silently stopped.
* **Fix.** On `ended`: close everything, tell the user, and (hands-free) reopen when a device appears (`devicechange`, bounded).

## 5. Project aliases stopped saving after about two projects

* **Root cause.** `set_preference` rejected every value over 200 characters; the aliases JSON with Windows paths exceeds that quickly. The UI showed the change but it was not stored.
* **Fix.** 8000-character limit for `project_aliases` and `vocabulary`; 200 for the rest.

## 6. Installed build could not find its speech engine

* **Root cause.** `sidecar::locate()` used `env!("CARGO_MANIFEST_DIR")` (the build machine's repository path) or a `zeno-assistant.exe` that is never built. On any other PC voice was unavailable with no way to fix it from the app.
* **Fix.** The installer bundles the engine sources and `provision-assistant.ps1`; the setup wizard installs them into `%LOCALAPPDATA%\ZENO\assistant\.venv` after the user clicks Set up; `locate()` prefers that environment. The engine can be restarted from the app.

## 7. Database migration had no backup

* **Risk.** A failed migration could leave a half-migrated `zeno.db`.
* **Fix.** Before migrating an existing database it is copied to `zeno.db.v<old>.bak` (after a WAL checkpoint); if opening or migrating fails, the copy is restored and the error is reported. A corrupt file is reported, never replaced (test).

## 8. Stale capability text

* Automations said rule-based alerts were not implemented; they now are. The text names what is still missing (recurring schedules, file/download watchers).

## Found while testing (test code only)

* A new test double locked the same mutex twice in one expression (`parking_lot` is not reentrant) and hung the desktop workflow suite. Fixed in the double; no product code was affected.
* The English T03 fixture expected "Restart my PC" to be unknown. Since parser 1.2 it is a session request that still needs the `power` grant and a click in ZENO's review panel; the fixture now asserts that.

## 0.3.0 fixes (2026-12-22)

### 9. The live database depended on its WAL alone
* **Found** on copies of `%LOCALAPPDATA%\ai.zeno.desktop` (never the live files): `zeno.db` was a single empty page (4 KB); all data (schema 2, 11 grants, 5 preferences, 37 tasks) was only in a 2.8 MB WAL that had never been checkpointed. A lost or separated WAL looks like an empty database — the earlier "empty replacement database" incident.
* **Fix.** Checkpoint (TRUNCATE) after open, every 60 s and on close; `synchronous=FULL`; daily verified auto backups (3 kept) and a manual "Back up now"; a missing/empty database or an orphan WAL is kept aside and the newest verified backup restored (never one from a newer schema); the System page shows what happened.
* **Verified** on disposable copies: upgrade 2 → 5 keeps all 53 records; with the WAL removed, the v2 backup is restored and upgraded with all 53 records; 7 new store tests.

### 10. Launched apps held ZENO's handles
* **Found** live: `zeno-cli run "open wordpad" | …` never finished: WordPad had inherited the CLI's output pipe (std::process always inherits inheritable handles on Windows).
* **Fix.** Apps and Notepad start with `CreateProcessW(bInheritHandles = FALSE)`. Verified live (WordPad, Notepad, Store apps).

### 11. Excel cells without attributes crashed the reader
* **Found** live on a real `.xlsx`: an optional regex group was indexed directly. **Fix** + test case.

### 12. Browser worker hung after a download
* **Found** with real Edge: the download left an uncommitted helper tab whose title never resolves. **Fix:** helper tabs are closed and uncommitted tabs ignored. Verified on real Edge (pytest).

### 13. Duplicate files were missed
* **Found** live: the file search refuses to "list everything", which also hid files from the duplicate scan. **Fix:** a bounded internal walker for analysis.

### 14. "whats app" didn't resolve
* Speech splits names; the resolver now also compares without spaces.

### 15. A blocked navigation left an error page in the automation browser
* The tab now returns to the allowed page and the click is reported as blocked.

## Remaining known issues

See `PENDING_TASKS.md` ("Known issues").

# 0.4.0 (2026-12-23)

## Why was Everyday PC Controls on in the scratch test instance?

* **Finding.** The test database holds 61 permissions written between 16:23:55.007 and 16:23:55.041 UTC on 22 December, one batch by the setup wizard's own button. The automated session asked for control of that window two seconds later (16:23:57) and first clicked at 16:24:21. So a person at the PC pressed the button; the preset did not enable itself and the test did not press it.
* **Still fixed.** Three ways it *could* have been turned on without a clear decision were closed: the setting could be written as an ordinary preference; discovery added newly installed apps to an active preset; the wizard's choice also included private folders and screen reading. Now a confirmation with a fingerprint of the shown list is required, from ZENO's main window only. 6 workflow tests.

## Permissions page crashed the window (0.3.0 and 0.4.0 test builds)

* **Symptom.** Opening Permissions left an empty window.
* **Cause.** `apps.filter(…)` used a helper declared below it; with an empty list the helper was never called, so it only failed once the list had arrived. No test rendered a page with data.
* **Fix.** Order corrected; `ViewBoundary` contains a failing page; `views.test.tsx` renders the whole app against a broker with real-shaped answers. The test fails on the old code.

## Damaged database: the installed app vanished

* **Symptom.** With `zeno.db` damaged, the app ended at start without any message, with a good backup beside the file.
* **Cause.** The store refused the file (by design) and the error ended a program that has no console.
* **Fix.** See `RECOVERY_GUIDE.md`. Files that are merely in use are never moved. Tested with real damage, then live in the installed app.

## Smaller ones found by live runs

| Symptom | Cause | Fix |
|---|---|---|
| "could not persist the operation intent" on the second edit of a task | Steps shared a number | Each write gets its own; regression test |
| PC stayed on Balanced and 40 % brightness after a mode test | Windows hides inactive built-in power plans on this laptop | Plans are also looked up by their fixed ids; modes restore by id |
| Recycle Bin error 124 | The shell doesn't take `\\?\` paths | Plain path passed; test |
| "Find domain on this page" searched files | No page search existed, only Ctrl+F | New command; reads the browser's result label |
| "type Chennai" refused in an empty web field | Edge returns the whole page as the field's text | The field's own value is read |
| Model answers contained "[ZENO result] …" | The model copied a label from its instructions | Label removed from the instructions and filtered from the stream |
| Gemma cut Tamil words short and named wrong people | A repetition penalty punishes the repeated letters of Tamil words; long instructions made it worse | Penalty off, short list of rules: 11 of 12 facts right instead of 8 |
| After an upgrade the speech engine stayed on its old version (no Tamil voice, 3 GB of memory instead of 0.85) | Setup installs a copy of the engine code, and the app ran that copy | The app runs the engine code shipped with it; found in the installed app |
| The whole PC froze while a model loaded | Nothing checked free memory | Memory guard, tested live with memory reserved on purpose |
| "Tell me a story in Tamil" repeated the PC check | "Tell … in Tamil" was read as "say that again in Tamil" | A named topic is a new question |
| Qwen 2.5 answered Tamil with nonsense | The model doesn't know Tamil | Measured; ZENO says so instead of answering |
