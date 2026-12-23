# Pending tasks (resume here)

Last session: 2026-12-23, branch `phase3/live-mic-fixes`, build **0.4.0**. Start by reading this file, `STATUS.md` and `git log --oneline -30`.

## 1. Needs you

One list, with steps and pass marks: **`USER_CHECKLIST.md`** (about 45 minutes at the microphone, 10 at the screen; then devices, accounts and certificates).

## 2. Next development steps

1. **Better Tamil speech recognition.** Native speakers reading long sentences: 24–27 % character errors with the `small` model. Try a larger multilingual model on the graphics card, and a Tamil fine-tune of `small`; measure with the same 26 recordings and with your voice.
2. **Memory on small PCs.** Speech, a conversation model and a browser together fill 5.4 GB. Consider unloading the speech model while a long answer is written, or the other way round, when little memory is free.
3. **Updates** (R14–R17): Tauri updater, progress and rollback, once there is a certificate and a server.
4. Local model as planner: small models misread some requests. They are harmless (every proposal is parsed and checked), but a short measured set of free wordings per model would show which model to recommend.

## 3. Blocked

12 requirements: a second display (B18, W07, U29), a clean Windows account or VM (R24), certificate and update server (R15–R17, R28), VS Code (DA01), your voice (P2.02, P2.21, T02).

## 4. Known issues

* When Windows runs out of memory it moves the model out of the graphics card and answers slow to a crawl. ZENO's PC check names the cause.
* WebView2 opens its own connection to Microsoft; see `privacy.md`.
* Calculator can't take every layout (its minimum size): ZENO reports "moved, but not exactly there".
* The first request to ZENO's own browser takes a few seconds (Edge start).
* Windows Notepad keeps ZENO's test notes as separate windows until you close them.
