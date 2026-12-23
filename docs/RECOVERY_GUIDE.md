# ZENO recovery guide

## ZENO doesn't respond or a task looks stuck

1. Press **Ctrl+Alt+Q** (or your configured stop shortcut), or use the tray icon → **Stop everything**. This cancels tasks, background jobs and pending reviews. It reports what was already done; it never claims to undo it.
2. Look at **Task history**: each step shows *verified*, *unverified*, *refused* or *cancelled*. *Unverified* means ZENO could not read back the result; check the target yourself before asking again. ZENO never retries an uncertain write by itself.

## After a crash or power loss

On the next start ZENO:

* closes expired grants,
* marks unfinished tasks **interrupted** and unresolved writes **unknown** (System shows a notice),
* marks background jobs interrupted (they never resume on their own),
* reports reminders that were due while it was closed as **missed** (they are not fired late as if on time).

Nothing is replayed. Check the affected windows, then ask again if needed.

## Voice doesn't work

| Message | Fix |
|---|---|
| "The local speech engine isn't set up yet" | Settings → Setup → Run setup → **Set up voice** |
| "Python 3.11+ was not found" | Setup downloads its own private copy; if that failed, check the connection and click Set up again |
| Setup stopped during download | Click Set up / **Repair voice engine** again; it resumes |
| "GPU not used: …" in System | The engine fell back to the CPU (works, slower). Set up again with GPU acceleration on |
| "Microphone access is blocked" | Windows Settings → Privacy & security → Microphone → allow desktop apps |
| "No microphone was found" / "The microphone was disconnected" | Plug it in; hands-free reconnects automatically; or pick another microphone in Settings → Voice |
| Speech engine misbehaves | Settings → Setup → restart, or quit ZENO from the tray and start it again |

## Database problems

ZENO checks its database at every start and handles these cases itself. Nothing is ever deleted; replaced files stay beside the database with the time in their name.

| What happened | What ZENO does | What you see |
|---|---|---|
| File damaged | Keeps it as `zeno.db.damaged-<time>`, restores the newest backup that passes its check | Notice "Saved data was damaged" and System › Saved data. Look through Permissions: changes made after that backup are not in it |
| File missing or empty | Restores the newest checked backup | Notice "Saved settings restored" |
| No usable backup | Starts new with **no permissions** | The same notice says so |
| File in use or not readable | Changes nothing and does not start | A message with the file's path and the reason |
| Upgrade fails | Puts the copy made before the upgrade back | The error |

Backups: one a day (three kept), one before each upgrade, and **System › Back up now**.

## Clear data

* Task history only: **Task history → Clear history** (undo data for those tasks is lost).
* Personal memory: **Settings → Memory → Clear memory** (preferred name, project names, vocabulary, voice, notifications, task history). Grants, routines and reminders stay.
* Everything: quit ZENO from the tray, then delete `%LOCALAPPDATA%\ai.zeno.desktop`. Optionally also `%LOCALAPPDATA%\ZENO` (speech engine and model, ~0.7–2 GB) and the `ZENO/ai/*` entries in Credential Manager.

## Repair the installation

Run the installer again (same or newer version). Data is kept. Then Settings → Setup → **Repair voice engine** if voice was affected.

## A Windows shutdown or restart you approved

Say "cancel the shutdown" (or run `shutdown /a` in a terminal) before the time runs out. Stop does not cancel it, by design.

## Power plan changed

Say "undo that" right after the change, or Windows Settings → System → Power → Power mode.

## The conversation model

| What you see | What to do |
|---|---|
| "One moment, I'm loading the conversation model." | Normal after a pause: the model leaves memory after 15 idle minutes. Commands work meanwhile |
| Answers become very slow | Memory is full (say "why is my PC slow"). Close big apps, or choose no model or a smaller one in Settings › AI provider |
| "There isn't enough free memory …" | Close a big program (ask "why is my PC slow" which one) and ask again |
| "… doesn't know Tamil" | Choose a model that does (Settings › AI provider shows ZENO's recommendation for this PC) |
| The download stopped | Click **Set up** again; it continues where it was |
