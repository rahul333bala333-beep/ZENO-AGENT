# ZENO feature matrix (build 0.2.0)

Status codes as in `SOP_PROGRESS.md`: **CV** verified live · **IU** implemented, automated tests only · **PI** partial · **NI** not implemented · **BL** blocked. Per-command grants, evidence and undo: `capabilities.md`.

| Area | Feature | Status | Notes |
|---|---|---|---|
| Core | Broker: parse → registry → policy → target → lease → act → verify | CV | 0 unauthorized actions in all runs |
| Core | SQLite store, migrations 1–4, backup before migration | CV / IU | Backup new (tests) |
| Core | Emergency stop (Esc, button, overlay, tray, Ctrl+Alt+Q, "Zeno, stop") | CV | Broker cancel p95 0.15 ms; worker p95 31 ms |
| Core | Crash / restart recovery (interrupted, unknown, no replay) | IU | |
| Voice | Local Faster-Whisper on GPU with CPU fallback | CV | Decode p95 273 ms |
| Voice | Push-to-talk, VAD, follow-up window | CV | |
| Voice | Hands-free "Hey Zeno" | IU | T02 re-test needs you |
| Voice | Microphone selection, reconnection, accurate errors | IU | New |
| Voice | Dictation | IU | |
| Voice | Speaking speed, reply volume, concise/conversational/silent | IU / CV | |
| Language | English | CV (text) | Speech accuracy pending |
| Language | Tamil, Tanglish | PI | Text sets pass; speech needs a reviewer |
| Conversation | "it/that" references, undo | CV | |
| Conversation | "Open Notepad beside it" | NI | |
| Reasoning | Optional model fallback (Ollama local; Claude, OpenAI, Gemini cloud) | IU | Off by default; consent preview; keys in Credential Manager; live calls not run (no keys / Ollama here) |
| Apps | Open, switch, minimize, maximize, restore | CV | |
| Apps | Close apps | NI | Deliberately not offered |
| Windows | Snap, undo, "this" behind ZENO (helpers ignored) | CV | Razer/NVIDIA overlay fix |
| Windows | Move to display N | IU | One monitor here |
| Screen | UI Automation describe, OCR, numbers, grid | CV | |
| Input | Allow-listed shortcuts, type into empty field, scroll | CV / IU | |
| Input | Text selection/replace, context menu, drag and drop | NI | |
| Clipboard | Read once with secret filtering | CV | |
| Files | Find, refine, open, create folder, rename, move, recycle | CV / IU | Reviews for writes |
| Files | Copy, organize, duplicates, archives, backup | NI | |
| Documents | PDF / Word / spreadsheet reading | NI | |
| Web | Open granted sites, search, back/forward/reload/find | CV / IU | |
| Web | Playwright automation, forms, downloads | BL / NI | |
| Media | Volume, mute, media session | CV | |
| Media | Output device switching | NI | |
| Display | Brightness read / set | CV / IU | |
| Devices | Wi-Fi, Bluetooth, connectivity, battery, charging | CV | New |
| Power | Power plans list / switch (review, undo) | CV / IU | List live; switch not run live |
| Session | Lock, sleep, delayed restart / shutdown, cancel (review) | IU | Not run live (disruptive) |
| Settings | Allow-listed Settings pages (manual route) | IU | |
| System | CPU, RAM, disk, GPU (nvidia-smi), battery, top apps | CV | |
| System | Live performance page, before/after baseline | IU | New |
| System | Startup apps, temp cleanup, network throughput | NI | |
| Developer | Open project in editor, run script (review), readiness | CV / IU | VS Code not installed here |
| Developer | Errors, diffs, git status | NI | |
| Email / calendar | — | BL | No connector |
| Reminders | Voice and UI reminders, timers, missed-run report | IU | New |
| Alerts | Opt-in battery, CPU, memory, disk, network, not responding; cooldown, dedupe, quiet hours | IU | New |
| Notifications | Notification center, bell, "why did you tell me", "disable that alert" | IU | New |
| Briefing | Daily briefing | IU | New |
| Routines | Voice save with dry run, run by name, grant re-check | CV / IU | |
| Routines | Editor with real-parser dry run, versions, rollback, templates | IU | New |
| Routines | Recurring schedules | NI | |
| Memory | Inspect, forget, export, clear, turn off | IU | New |
| Plugins | Plugin system | NI | |
| UI | Assistant, History, Automations (3 tabs), System (3 tabs), Permissions, Settings, setup wizard | CV / IU | |
| UI | Robot states, reduced motion, light mode | CV | |
| UI | Compact overlay (Pause/Stop/state) | CV | Drag and saved position: NI |
| Install | NSIS x64 installer, Start menu, optional desktop shortcut | IU | Built; unsigned |
| Install | Bundled engine source + guided provisioning, GPU detection | IU | Python not bundled |
| Install | Launch at sign-in (`--minimized`) | IU | |
| Install | Signed updates, update UI, rollback | BL | No signing key or update server |
