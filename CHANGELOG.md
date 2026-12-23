# Changelog

## 0.4.0 (2026-12-23, internal test build, unsigned)

### Fixed
* **Permissions page crashed the whole window** as soon as the app list arrived (also in 0.3.0). Fixed; a page that fails now shows a message while the rest, including Stop, keeps working; every page is rendered with data in the tests.
* **Upgrades never updated the speech engine**: the app kept running the copy made when voice was first set up. It now runs the code shipped with it.
* **A damaged database made the installed app close without a word.** The file is now kept aside, the newest verified backup is restored and you are told. Any other fatal start error shows a message.
* **Everyday PC Controls** can only be turned on by the owner confirming the list they saw. New apps are listed, never added; removals are remembered; folders and screen reading are no longer part of it.
* "Turn the volume down **to 20**" lowered it by 10. Saved routines whose name means something else ("sound check", "gaming mode") now run. "Which one should I upgrade if my laptop is slow?" no longer starts a PC check.
* "Next song" claimed success when nothing changed. Slow pages were reported as unconfirmed too early. Recycle Bin failed on long path names. Inactive power plans that Windows hides could not be restored.
* Two write steps in one task could block each other; stop pressed just before a job started was missed.
* Conversation text ran under the profile button; the routine editor jumped away before its confirmation; Settings did not show what was saved by voice.
* Advice no longer suggests closing parts of Windows or ZENO's own engine.

### Added
* **ZENO Ivory assistant page**: pearl-white and gold robot, the rings of its chest core turn once every six seconds; header, status, waveform and command field drawn to the new design at any window size and scaling. The robot's head no longer moves. The states read Ready, Listening, Thinking, Executing and Speaking.
* An MSI installer beside the per-user setup, both built by GitHub from a version tag.
* **Text selection and editing** in the field you are in: word, phrase, line, paragraph, everything; replace, delete, insert, change case; preview, read-back, undo.
* **Drag and drop** between named items, both checked again right before the mouse moves; the result is read back.
* **Sound output switching** with read-back and undo.
* **Code correction** by your chosen model: a reviewed difference, exact write, undo; the build is run again on request.
* **Dependency installation** for npm and pip projects, reviewed, install scripts off by default.
* **Conversation on this PC**: ZENO downloads and runs a model by itself (Settings › AI provider), loads it when you start talking or typing, streams answers, stops at once, keeps context and what you asked it to remember, and says honestly when a model doesn't know Tamil. Recommended: Gemma 3 4B, the smallest one that held a Tamil conversation in our tests.
* **Memory guard**: a model is only loaded when there is room for it; otherwise ZENO says so instead of slowing the PC down.
* **Tamil voice** for spoken replies, on this PC (Piper, CC BY 4.0 voice).
* Find on page with the real number of matches; web form fields by name; start the dev server and open its preview.
* Gaming, productivity and battery modes that restore everything; battery health; temperatures when Windows gives them; restore from a backup; double-click; several windows of one app; favourites among folders.
* Floating assistant in three sizes. Time, date and "what can you do?" answered without a model in English, Tamil and Tanglish.
* Setup needs no Python: a private copy comes from nuget.org and its signature is checked.

### Changed
* Speech uses 2 GB less memory on the CPU of PCs with little memory, and a wider search for sentences on a graphics card.
* Parser 1.3.0. Plugins made for 0.3 keep working. `scripts/test-all.ps1` runs the suites in parallel; `scripts/sop-percent.py` computes the progress figures.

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
