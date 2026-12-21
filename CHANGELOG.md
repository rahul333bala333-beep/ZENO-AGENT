# Changelog

## 0.2.0 (2026-12-21, internal test build, unsigned)

### Fixed
* **"This" targeted a Razer helper window** instead of the window behind ZENO. New window selector ignores ZENO's own windows and child processes, shell surfaces, vendor helpers (Razer, NVIDIA overlay, …), invisible/minimized/cloaked/transparent/tiny/off-screen windows; remembers the last window you used; asks when unclear; never swaps an unapproved window for an approved one.
* Microphone: the selected device was never used; every failure said "denied"; an unplugged mic left audio resources open.
* Project names stopped saving after about two projects (200-character preference limit).
* Installed builds could not find the speech engine on any PC but the build machine.
* Database migrations had no backup.

### Added
* Device and network status: Wi-Fi, Bluetooth, connectivity, battery and charging, power plan.
* Power plan switching (reviewed, undoable); lock, sleep, delayed restart and shutdown (reviewed, apps never force-closed, unsaved work listed); cancel a pending shutdown; allow-listed Settings pages.
* Reminders and timers by voice and in the app (local time, duplicate guard, fire once, missed while closed reported).
* Opt-in alert rules (low battery, high CPU, high memory, low disk, network down, app not responding) with thresholds, cooldown, dedupe and quiet hours; notification center with "why did you tell me?" and "disable that alert"; daily briefing.
* Optional AI provider fallback (Ollama on this PC; Claude, OpenAI, Gemini) that may only suggest one ZENO command, re-checked like a spoken one; cloud requests show the exact text for consent; API keys in Windows Credential Manager.
* Routine editor with a dry run from the real parser and current grants, templates, versions and rollback.
* System › Performance (live real telemetry, before/after baseline) and System › Devices.
* Settings: microphone picker, speaking speed, reply volume, AI provider, memory (inspect, forget, export, clear, turn off), setup.
* First-run setup wizard: microphone test, language, voice engine provisioning with GPU detection, Notepad-only permission, first command, optional start at sign-in.
* NSIS installer bundles the speech engine sources and the provisioning script.
* `zeno-cli windows` (window selection diagnostics), `zeno-cli probe devices`, `zeno-cli stop-inflight` (cancellation benchmark).

### Changed
* Parser 1.2.0, tool registry 1.2.0, schema version 4.
* New connectors: `devices`, `power`.

## 0.1.0

Trusted desktop core, local GPU speech, hands-free voice, dictation, numbered targets and grid, displays, clipboard, files, web, projects, routines, overlay (see git history up to `353af60`).
