# Changelog

## 0.3.0 (2026-12-22, internal test build, unsigned)

### Fixed
* **Database could look empty**: on this PC every row lived only in a never-checkpointed WAL (`zeno.db` was one empty page). ZENO now checkpoints after opening, every minute and on close (`synchronous=FULL`), keeps three daily verified backups, and restores the newest verified backup instead of starting empty when the database is missing, empty or separated from its WAL (nothing is deleted; replaced files are kept aside).
* Apps started by ZENO inherited its handles (an app kept a caller's output pipe open until it exited): apps now start with `CreateProcessW` without handle inheritance.
* Spaced app names from speech ("whats app") didn't resolve.
* Excel cells without attributes crashed the document reader.
* A Playwright download left a phantom tab that hung the browser worker.
* Duplicate detection skipped files because of the "don't list everything" search guard.

### Added
* **Floating assistant**: drag anywhere (native move loop), position remembered per display, mic button, "always" mode.
* **Apps on any PC**: Start-menu discovery (desktop and Store apps; Store apps start via the shell); shells, terminals, interpreters and the registry editor are never added; admin/security/remote-access/password apps marked sensitive.
* **Everyday PC Controls** preset: one owner switch for everyday apps, sound, media, display, devices, system status, screen reading and personal folders; consequential steps still reviewed; off removes exactly what it added.
* **Window layouts**: corners, halves, thirds, center, bigger/smaller, side by side, stacked, tile, full screen, safe close (the app's own close), "what apps are open".
* **Documents**: PDF, Word, Excel, PowerPoint and text: summarize, read pages, search with page references, extract emails/phones/dates/amounts/links, compare, answer questions, save a summary.
* **Files**: copy, create text files, organize by type/month with a reviewed manifest, duplicates, space use, zip/unzip (reviewed, zip-slip and size caps), backup.
* **Schedules** for routines (every day/weekday/weekend/named days, end date, missed runs reported), **watchers** (new file in a folder, app freezing/closing), **plugins** (declarative, no code).
* **Conversation**: native streaming model clients (Ollama local; Claude/OpenAI/Gemini optional with consent), streamed replies spoken sentence by sentence, replies composed from facts in English/Tamil/Tanglish, "meanwhile …", "Tamil-la explain pannu" from the same facts, native multi-step planner.
* **Automation browser**: Playwright on the installed Edge with its own profile and granted sites only: open, read, summarize, tabs, fill (never passwords), reviewed downloads.
* **Diagnostics and developer**: network test and activity, disk activity, startup apps, temp cleanup (reviewed), background apps, git status, project overview, build-error explanations, "explain this error".
* **Connectors** (read-only): calendar (iCalendar) with meeting heads-up and prepared entries; email (IMAP, nothing marked read); replies are reviewed drafts for the mail app.
* **Universal install**: hardware profile and recommendations (speech model/device, a conversation model that fits), capability report, setup installs a signature-verified per-user Python when none exists.
* `zeno-cli`: `apps`, `plugins`, `profile`, `db-check`, `db-restore`, `--review yes|no`, `!wait` / `!notices` in sessions.

### Changed
* Schema version 5 (schedules). Registry entries added for every new tool. Version 0.3.0.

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
