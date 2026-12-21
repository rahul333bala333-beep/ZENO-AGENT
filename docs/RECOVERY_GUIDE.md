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
| "Python 3.11+ was not found" | Install Python (python.org or `winget install Python.Python.3.12`), then Set up again |
| Setup stopped during download | Click Set up / **Repair voice engine** again; it resumes |
| "GPU not used: …" in System | The engine fell back to the CPU (works, slower). Set up again with GPU acceleration on |
| "Microphone access is blocked" | Windows Settings → Privacy & security → Microphone → allow desktop apps |
| "No microphone was found" / "The microphone was disconnected" | Plug it in; hands-free reconnects automatically; or pick another microphone in Settings → Voice |
| Speech engine misbehaves | Settings → Setup → restart, or quit ZENO from the tray and start it again |

## Database problems

* ZENO refuses to start with "broker: sqlite …": the database file is damaged. Quit ZENO, rename `%LOCALAPPDATA%\ai.zeno.desktop\zeno.db` to `zeno.db.broken`, and if a backup `zeno.db.v<N>.bak` exists, copy it to `zeno.db`. Start ZENO again (it migrates the backup). Without a backup ZENO starts with an empty database: grants, routines and reminders must be set again.
* A failed upgrade migration restores the pre-migration copy automatically and shows the error.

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
