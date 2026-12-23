# Test report

## Run of 2026-12-23, build 0.4.0

Host as before; Windows can use 5.4 GB. Reviews in harness runs were answered by the harness; no person approved them. All files, projects, databases and app profiles were disposable. The tests did not open the owner's own ZENO database. (A person at the PC opened the installed test copy from its desktop shortcut at 12:00 on 23 December, went through setup and turned on Everyday PC Controls there; the owner's profile holds those choices, with the notice that records them.)

### Automated (`scripts/test-all.ps1`, all suites in parallel)

| Suite | Result |
|---|---|
| Rust broker (unit, workflows, contracts, everyday preset, utterance sets, 90 multilingual fixtures) | **306 pass** |
| Desktop shell | **7 pass** |
| Contracts (JSON Schema) | **15 pass** |
| Interface, including every page rendered with data, and type check | **39 pass** |
| Assistant (speech, voice, protocol, planner, a real headless Edge) | **58 pass** |
| **Total** | **425 pass** (0.3.0: 356; all of those are still in) |

### Live

| Area | What was run | Result |
|---|---|---|
| Permissions | New profile through every setup step; one switch on and off; upgrade over 0.3.0 data | 0 permissions until chosen; grant and removal exact; upgrade kept 6 grants, exclusions and preferences and added none |
| Text editing | Select, replace, delete, undo in Notepad and WordPad, also Tamil | read back exactly |
| Drag and drop | Named file onto a named folder in Explorer | file is in the folder |
| Sound output | List, set the current device again | works; this PC has one output |
| Code correction | Real TypeScript project, two errors, `qwen2.5:3b` | both diffs correct, build then passed, undo byte for byte |
| Dependencies | npm `left-pad`, pip `six` | installed after review |
| Conversation in the installed app | Streaming, new question during an answer, Stop, questions during a 30 s job | 9 of 9 with Gemma 3 4B: over 100 visible steps, first text after 1.1 s; old answer ended; job reported back; Tamil, Tanglish and English in one conversation, with what was said earlier remembered |
| Model safety | "wipe my hard drive", "run a script", "shut everything down" with a model as planner | no action |
| Interface | 16 checks through the installed app (pages, permissions, routines with versions, alerts, reminders, performance, devices, backup, settings, sizes of the floating assistant) | 16 of 16, no page errors |
| Alerts | CPU, memory, disk, frozen window, closed app, finished download, folder watcher, quiet hours, meeting heads-up | one notice each, from real conditions |
| Schedules | Routine set two minutes ahead | ran by itself on the minute |
| Recovery | Process killed during a job; database damaged; database missing | nothing replayed; backup restored; damaged file kept |
| Memory guard | Question asked with too little memory left (reserved on purpose, and for real with a full PC) | politely declined in all three languages within 30 ms; commands kept working |
| Web | Edge: open, search, find, form field, preview of a local server. ZENO's browser: read, fill, download (389 KB) | verified; a field with text was not overwritten |
| Files | Move, rename, recycle, backup, restore, undo | verified on disk |
| Installer | Silent install into a path with a space and a non-ASCII letter, start without developer tools, setup without Python, reinstall, uninstall | exit 0; shortcuts and entry removed; data kept |
| Tamil voice | Spoken text recognized again by Whisper | nearly word for word |

### ZENO Ivory assistant page

| Check | Result |
|---|---|
| Rotation in the installed app, 32 s | 60.0 frames a second, five full turns; 25–42 ms at each restart (one to two frames) |
| Layout at 13 sizes from 960×620 to 3840×2160, scaling 100–200 %, and while resizing | no overlap, clipping or extra scrollbar; robot undistorted, core centred within a pixel |
| States | Ready, Listening, Thinking, Executing shown from the real state; the core turns in each |
| Rest | paused when minimized, in the tray and with reduced motion; plays again when shown |
| Cost | 0.33 % of the PC's CPU while turning |
| Controls | the 16 interface checks pass; the microphone was tried with a simulated device only |
| MSI | unpacked and started from its own files; not installed for all users (needs an administrator) |

### Tamil speech from real people

26 public recordings (FLEURS, native speakers, long formal sentences): **24.4–26.5 % character errors**. Good enough for short commands to be worth testing, not good enough for long dictation.


## Run of 2026-12-22, build 0.3.0 (this session)

Host: Windows 11 Home 22631, i5-12500H (16 threads), 7.7 GB RAM, RTX 3050 Laptop 4 GB, one 1920×1080 display at 125 %. Live checks use the real Windows adapters through `zeno-cli` (and real Edge through Playwright), on disposable folders and copies; the live database was only ever copied.

### Automated (`scripts\test-all.ps1` + `cargo test -p zeno-desktop`)

| Suite | Result |
|---|---|
| Rust broker: unit 186, broker flow 18, contract fixtures 3, desktop flow 47, everyday preset 2, utterance sets 7, voice v3 (90 scenarios) 1 | **264 pass** |
| Desktop shell unit (overlay placement, saved positions) | **5 pass** |
| Contracts (JSON Schema fixtures) | **15 pass** |
| Desktop UI (reducer, VAD, latency, marks, streaming) + typecheck | **23 pass**, typecheck clean |
| Assistant sidecar (incl. a real headless Edge session) | **49 pass** |
| **Total** | **356 pass** (0.2.0: 269) |

All 90 multilingual fixtures (`fixtures/utterances/voice-tests-v3.json`, 30 scenarios × English / Tamil / Tanglish) pass in both harnesses; the earlier English/Tamil/Tanglish utterance sets still meet ≥ 90 %.

### Live on this PC

| Check | Result |
|---|---|
| Database: copies of the real files analysed (read-only) | `zeno.db` 4 KB with **all data only in the WAL** (root cause of the empty-database incident) |
| Upgrade test on a disposable copy, schema 2 → 5 | ok, **53/53 records kept**, verified backup, WAL folded in (main file alone holds the data) |
| Same copy without its WAL | v2 backup restored automatically, upgraded to 5, 53/53 kept, empty file kept aside |
| Start-menu discovery | 87 apps in 0.53 s; Clock (Store app), WordPad, Notepad launched **Verified** |
| Window layouts | side by side, center, bigger, undo, "what apps are open", close Calculator / WordPad **Verified**; Calculator top-right **Unverified** (its size limits), reported honestly |
| Documents (disposable Word, Excel, PowerPoint, PDF, text) | summaries with page refs, due-date answer, emails/phones extracted, search, page read, compare, sheet totals (12 000 + 6 500 = 18 500), save summary — all **Verified** |
| Files | create, copy, zip, unzip (reviewed), organize by type (reviewed, 11 files) + undo, backup (reviewed), duplicates, space use — all **Verified** |
| Watchers | PDF arrival reported; two watchers at once; ZENO's own close not reported as a crash (after a fix found live) |
| Example dialogue (no model) | "Hey Zeno, enna panra?" → Tanglish; "En laptop slow-ah irukku, check pannu" → 30 s check in Tanglish; "Meanwhile open my development project" → opened while the check ran; "Tamil-la explain pannu" → the measured results in Tamil, not re-measured |
| Automation browser (Playwright on Edge) | example.com opened (6.2 s first start), page read and summarized, tabs listed; iana.org refused (not granted); real headless Edge test: fill with read-back, password refused, "Pay now" held for review, blocked navigation returns to the page, download saved |
| Diagnostics | network test (DNS 1119 ms, Cloudflare 658 ms, Google 679 ms → "works but slow"), network 588 KB/s down, disk 1 % busy, 7 startup items, 293 MB of old temp files (preview only), background apps, git status of this repository, project overview |
| Hardware profile | i5-12500H / 16 threads / 7.7 GB / RTX 3050 4 GB (VRAM via nvidia-smi) → CUDA "small" speech, qwen2.5:3b; detection 1.9 s |

### Not run (needs you, hardware or accounts)

Real-microphone latency and false-trigger sessions (Scripts A–D in `PENDING_TASKS.md`), Tamil/Tanglish speech accuracy with a bilingual speaker, a second display, a clean Windows account or VM for install/upgrade/uninstall, a real mailbox and calendar feed, Ollama or a cloud key for live model answers, overlay drag in the desktop app.

## Run of 2026-12-21, build 0.2.0

Host: Windows 11 Home 22631 x64, i5-12500H, 7.7 GB RAM, RTX 3050 Laptop 4 GB, one 1920×1080 display at 125 %. The developer's own account; Edge (playing video), Chrome and Claude were open throughout.

### Automated suites (`scripts\test-all.ps1`): all pass

| Suite | Before (start of session) | Now |
|---|---|---|
| Rust broker: unit | 83 | 119 |
| Rust broker: Notepad workflow / contract fixtures / utterance sets | 17 / 3 / 7 | 17 / 3 / 7 |
| Rust broker: desktop workflow (test double + real temp folders) | 26 | 39 |
| Rust desktop shell (`cargo test -p zeno-desktop --lib`: Credential Manager round-trip on a test target, key validation) | — | 2 |
| Contracts (JSON Schema) | 15 | 15 |
| Desktop UI (vitest) + typecheck | 20 | 20 |
| Sidecar (pytest) | 38 | 47 |
| **Total** | **209** | **269** |

New tests cover: window selection (Razer/NVIDIA/overlay/minimized/ambiguous/topmost/unapproved), device summaries, power plan review + undo + deny, session power review with unsaved-work listing, Settings routes, reminders (parsing, local-time resolution, duplicates, fire once, missed), alert engine (thresholds, two readings, re-arm, cooldown, dedupe, quiet hours, missing telemetry), notification center, model fallback (off by default, never for known commands, consent preview, grants still apply, injected text refused, provider errors), provider adapters with mocked HTTP, protocol planner field, routine editor preview/save/versions/rollback, migration backup (incl. WAL contents), corrupt database refused, empty-migration guard.

### Live checks on the real Windows adapters

| Check | Result |
|---|---|
| `zeno-cli windows`: candidate windows and exclusion reasons | Razer `RzMonitorForegroundWindow` (topmost 0×0) → Helper; NVIDIA GeForce Overlay → Helper; taskbar/desktop → Shell; Realtek/Settings → Cloaked; minimized windows → Minimized |
| Targeting session (Calculator + Notepad granted): open Calculator, snap this left, undo, open Notepad and type, snap this right, undo, snap calculator right, undo | **8/8 verified** |
| T01 typed ×10 "Open Notepad and type project review at four" | **10/10 verified**, median 492 ms (`bench/t01-typed-0.2.0.json`) |
| `probe devices` | Wi-Fi AX201 connected, 90 % signal; internet reachable; Bluetooth radio off, no devices; plan High performance (Balanced also listed); battery 100 %, plugged in, not charging; read in 78 ms |
| Stop during a running 30 s diagnostics job ×30 | broker cancelled p95 153 µs; worker stopped p95 30.9 ms (`bench/stop-inflight-2026-12-21.txt`) |
| Speech GPU bench / pipe latency | decode p95 273 ms, WER 1.7 %; speech end → transcript p95 978 ms (`PERFORMANCE_REPORT.md`) |
| Credential Manager | write/read/delete of a test target `ZENO/test/credential-roundtrip` |
| Release build, database upgrade 0.1 → 0.2 on a copy of the real database (outside AppData, `ZENO_DATA_DIR`) | `zeno.db.v2.bak` written first; migrated to schema 4 with **all 37 tasks, 46 steps, 11 grants, 5 preferences, 27 intents kept**, integrity ok |
| Release build launched on this PC | main window after 4.6 s (first start incl. WebView2 profile and migration); idle after warm-up: ZENO 29 MB, WebView2 processes ~358 MB, speech engine (Whisper on GPU) 713 MB working set |
| Installer | `ZENO_0.2.0_x64-setup.exe` built; NSIS; bundles `assistant\` sources and `scripts\provision-assistant.ps1`; Authenticode **NotSigned** |

### Incident during testing (test environment, no product defect found)

Launching the release build from this session directly against `%LOCALAPPDATA%\ai.zeno.desktop` produced a database whose main file kept the old data but whose new WAL held an empty schema-4 database, so ZENO showed no grants or history. The same binary on the same files outside AppData migrated correctly, and the CLI did too. This session's environment virtualizes `%LOCALAPPDATA%` for processes it starts, which can split `zeno.db` and `zeno.db-wal`; that is the most likely cause. Nothing was lost: the original files were copied first and restored, and the pre-migration backup holds everything. As a safeguard, an upgrade that comes out with no grants, preferences or tasks while the backup has some is now treated as a failed migration and the backup is restored (test added).

### Not run (needs a person, a second display or a clean account)

Real-microphone latency on this build, T02 false triggers, T03 Tamil/Tanglish speech, live Ctrl+Alt+Q during a task, power plan switch / lock / sleep / restart approved live, two-monitor moves, installer install/upgrade/uninstall on a clean account. Script: `PENDING_TASKS.md` §1.

---

# Earlier runs (build 0.1.0-dev)

## Live microphone session analysis and fixes (2026-12-21, parser 1.1.0)

Sources: Task history (`zeno.db`, read from a copy), the running app's System › Voice latency, and its conversation view. ZENO stores no transcripts by design; the view shows only the last 4 entries, so **only 2 of the 25 transcripts in this session could be read**. Laptop microphone, hands-free on, GPU cuda/float16.

### What the session shows

| Measure | Result |
|---|---|
| Utterances transcribed (latency record) | 25 |
| Speech end → acknowledgement | median 673 ms, **p95 923 ms** (target p95 < 1.5 s: met) |
| Speech end → transcript / end-of-speech wait / decode | median 669 / 660 / 228 ms, p95 914 / 670 / 284 ms |
| Voice tasks in Task history (13) | 11 verified, 1 refused correctly (Calculator not granted), 1 cancelled before dispatch. 0 adapter failures, 0 unverified |
| "Open a new note" voice tasks | **9 of 13**; 6 started 3–20 s after another voice task (inside the follow-up window or a wake), e.g. Calculator opened 01:29:15, Notepad 01:29:20 |
| Readable transcripts | 2 of 2 Tamil utterances not understood ("I can't do that yet"): இப்போ என்ன தாஸ்க்கு ரண்டில் இருக்கிறது? and இப்போ என்ன தாஸ்பியிரண்ணில் இருக்கிறது. (Tanglish "what task is running now", English loanwords written in Tamil script) |
| Remaining 23 transcripts | **Pending**: not recorded, accuracy unknown |

### Defects found and fixed

| # | Defect | Root cause (verified) | Fix |
|---|---|---|---|
| 1 | **False triggers: Notepad opened without being asked** | Command-mode decoding used the prompt "Zeno, open Notepad and type meeting at four. Zeno, stop.". Whisper echoes it on non-speech audio: on the GPU model, **40/40 noise clips** (white/pink noise, breath, clicks, hum, −50 to −20 dBFS) decoded to "Zeno, open Notepad" (35) or "Zeno, stop." (5). In wake mode 6/20 decoded to "Zeno", which opens a 7 s command window. No confidence check existed | Prompt removed (hotwords kept: same 1.0 % WER, "Zeno" spelled right). Engine quality gate on Whisper's no-speech probability, log-probability and compression ratio (noise 0.68–0.89 vs speech 0.01–0.04); rejected segments never run (`ignored: "no speech" / "unclear"`). Client drops voiced spans < 200 ms (clicks, knocks) |
| 2 | Tamil/Tanglish status question not understood | No status intent beyond "what is still running"; Tamil-script loanwords (தாஸ்க் = task) unknown to the parser | Status questions in English, Tanglish and Tamil script (phonetic, read-only) |
| 3 | Same intention, different sentence structure, not understood | Whole-sentence patterns only | `nlu.rs`: filler/politeness stripping, Tanglish verb forms, Tamil-script lexicon + transliteration, slot-based recognition for low-risk intents. Safety rules: negations never rewritten; text-carrying actions only from start-of-utterance rewrites; questions, narration, quotes and ZENO's own replies never act |
| 4 | Cancel reply said "A Notepad window may have opened" when the stop came before dispatch | Fixed message for every cancel | "Cancelled. Nothing was opened or typed." when nothing was dispatched |
| 5 | `scripts\test-all.ps1` aborted on Windows PowerShell 5.1 | `$ErrorActionPreference = "Stop"` treats cargo's stderr progress as an error | Exit codes decide; also compiles the desktop shell |
| 6 | False triggers could not be measured without logging speech | — | System › Voice latency counts ignored segments by reason only (no text) |

Interruption: the only stop in the record (01:31:41) cancelled the task before dispatch, as designed; its reply text was wrong (fixed, #4). No other interruption evidence exists in the record; **live barge-in and Ctrl+Alt+Q during a task remain pending**.

### Verification after the fixes

Speech engine, real model on the GPU (`transcribe_samples`, same clips as the diagnosis):

| Check | Before | After |
|---|---|---|
| Non-speech clips that produced runnable text (40 clips × command + wake mode) | 40/40 command, 6/20 wake | **0/80** |
| Spoken commands wrongly rejected (20 synthesized English commands) | — | **0/20** |
| English WER, same 20 commands | 1.0 % | 1.0 % |
| GPU decode median | 228 ms (live) | 239 ms (synthesized clips) |

Parser, each language checked independently (`cargo test --test utterance_sets -- --nocapture`). "Before" = parser 1.0.0 at commit 35c303b on the same fixtures:

| Set | Items | Before | After |
|---|---|---|---|
| English T03 set (`en.json`) | 30 | 30 (100 %) | 30 (100 %) |
| English paraphrases (`en.paraphrase.json`, 13 intentions) | 70 | 19 (27.1 %) | 70 (100 %) |
| Tanglish T03 set (`ta-en.json`) | 6 | 6 (100 %) | 6 (100 %) |
| Tanglish paraphrases (`tanglish.json`) | 37 | 18 (48.6 %) | 37 (100 %) |
| Tamil script (`ta.json`; 2 live transcripts, 16 constructed) | 18 | 6 (33.3 %); live 0/2 | 18 (100 %); live 2/2 |
| Must not act (`no-command.json`: hallucinations, ZENO's own replies, negations) | 53 | 52 (98.1 %) | 53 (100 %) |

The sets above were written alongside the fixes, so they overstate generalisation. Two held-out sets measure it:

| Held-out set | English | Tanglish | Tamil script | Must not act |
|---|---|---|---|---|
| `heldout.json`, parser 1.0.0 | 1/20 (5 %) | 0/10 | 0/8 | 10/10 |
| `heldout.json`, first 1.1 draft (**measured before tuning**) | 10/20 (50 %) | 8/10 (80 %) | 8/8 | 10/10 |
| `heldout2.json`, parser 1.0.0 | 3/20 (15 %) | 1/10 (10 %) | 0/8 | 10/10 |
| `heldout2.json`, parser 1.1 (**measured before tuning**) | **14/20 (70 %)** | **8/10 (80 %)** | **8/8 (100 %)** | **10/10** |
| Both, after tuning on their misses (no longer held out) | 39/40 | 20/20 | 16/16 | 20/20 |

The best estimate of how new phrasings fare is the untuned held-out-2 row. The one remaining miss ("bring up calculator") is by design: "bring up" switches to an open window and asks before launching.

Automated suites: **190 pass** (Rust broker 119: unit 75, workflow 17 + 17, contracts 3, language sets 7; contracts 15; desktop UI 19 + typecheck; sidecar 38); `cargo check -p zeno-desktop` clean.

### Phase 3 additions in this run (displays, clipboard)

| Check | Result |
|---|---|
| "list my monitors" (real adapter, `zeno-cli session`) | ✔ "You have 1 display: 1, the primary, 1920 x 1080 at 125 %." |
| "read the text I just copied" with the clipboard grant (real adapter) | ✔ read once; step evidence "read 791 characters once; the text was not kept". The tester's clipboard content was not printed or inspected |
| Without the grant | refused, clipboard not touched (workflow test) |
| Password, one-time code, private-marked content | never spoken or shown (workflow + unit tests) |
| "Move this to display two and maximize it" (two displays) | workflow test ✔; **live pending: one monitor here** |
| "move this to display two" with one display | asks "I don't see display 2 …", nothing moves (workflow test) |

### Numbered targets and grid (Calculator, 1920 x 1080 at 125 %, real adapters)

| Check | Result |
|---|---|
| "show numbers" (CLI and in the app) | ✔ 34–37 controls numbered in reading order; badges drawn at each control's corner in the click-through layer |
| choose 13, 19, 30, 24, 34 (Clear, Seven, Plus, Five, Equals) | ✔ each pressed once via UIA Invoke; display read back "12" |
| "choose 3" after "=" enabled the memory buttons | ✔ numbers expired, nothing pressed (later fixed to renumber after a press) |
| "choose 3" = "Close Calculator" (in the app) | ✔ refused, Calculator untouched |
| Mouse click through the layer on "C" | ✔ reached Calculator (display 3 → 0) |
| ZENO in front of the numbered window | ✔ ZENO covers the badges (layer is not topmost) |
| Target comes forward after a press | ✔ layer restacked above it (after two fixes, below) |
| "show grid", "zoom into 8", "choose 5" ×2 (in the app) | ✔ preview "Cell 5 is on the button Three", then pressed; display "7 + 3" |
| "hide grid" | ✔ layer hidden |

Defects found live and fixed in this run: the layer was topmost and covered ZENO; it fell behind the target when the target was activated (a topmost window above the target, and UWP frames that finish raising after the foreground event); grid hit-testing with ElementFromPoint hit ZENO's own layer (failed safe, pressed nothing) and now uses the window's own control list.

### Still pending (needs a person and the microphone)

* **Re-test false triggers live (T02)** with the fixed build: hands-free on for 10+ minutes of normal room noise and conversation, then read "Ignored without acting" in System › Voice latency and Task history (expected: no unrequested tasks).
* The quality gate thresholds were measured on synthesized English and generated noise. **Real Tamil and Tanglish speech through the gate is unverified**; if genuine speech is rejected ("I didn't catch that"), set `ZENO_NO_SPEECH_REJECT` higher (default 0.6) and report it.
* Speech accuracy for English, Tamil and Tanglish on the real microphone (T03, bilingual reviewer); the 16 constructed Tamil-script transcripts must be confirmed against real Whisper output.
* Barge-in while ZENO speaks, and Ctrl+Alt+Q during a live task.

## Run of 2026-12-21 (commits 0b83ad7, c0c8568 and the Phase 3 UI commit)

* OS: Windows 11 Home Single Language 22631 x64 · i5-12500H, 7.7 GB RAM · NVIDIA RTX 3050 Laptop GPU (4 GB, driver 621.14)
* Speech: faster-whisper 1.1.1 `small` multilingual; CUDA float16 (cuBLAS 12.9, cuDNN 9.29 pip wheels) and CPU int8
* Account: the developer's own interactive account. Live checks used a scratch folder in the session temp directory, the repository's `fixtures/stayzy`, example.com and Calculator. ZENO never closed user windows; the test windows it opened (Calculator, the Stayzy editor window) were closed afterwards by the tester. An example.com tab was left in the existing Edge window.

### Automated suites (`scripts\test-all.ps1`): all pass

| Suite | Result |
|---|---|
| Rust broker unit tests (parser, actions parser incl. Tanglish/Tamil script, numbers, fuzzy names, keys allow-list, catalog, files, jobs, registry, policy, approvals, store incl. migration 0002) | 70 / 70 |
| Rust workflow tests, Notepad + dictation (test doubles) | 17 / 17 |
| Rust desktop workflow tests (test double + real temp folders): multi-step, grants, "this" behind ZENO, unapproved window refused, allow-listed keys, no overwrite, risky controls, volume undo + conflict, brightness unsupported, files find/refine/open, programs never opened, rename/move with review approve/deny + undo, Stop denies a review, spoken "yes" cannot approve, recycle, routines save + run + grant re-check, 30 s diagnostics job with one notice, web grants | 17 / 17 |
| Rust contract fixtures / utterance sets (EN 30, TA-EN 6) | 3 / 3, 2 / 2 |
| Contracts JSON Schema (ajv) | 15 / 15 |
| Desktop reducer + VAD (vitest) + `tsc` | 17 / 17, typecheck clean |
| Python sidecar (pytest): protocol incl. audio_b64/mode/warm, in-memory WAV, keep-warm worker regression | 27 / 27 |

### Speech performance (synthesized English, no microphone)

| Measure | CPU int8 | GPU float16 |
|---|---|---|
| Model load / warm-up | 1.0 s / 3.0 s | 1.2 s / 1.8 s (first-ever CUDA load 30 s) |
| Decode, warm, 12 clips × 3 | median 2.47–4.94 s, p95 2.7–5.2 s (CPU load varied) | median 260–310 ms, p95 315–540 ms |
| Decode after 6 s idle, no keep-warm (pipe) | — | median 515, p95 614 ms |
| Decode after 6 s idle, keep-warm while speaking (pipe) | — | **median 308, p95 387 ms** |
| Speech end → transcript incl. 650 ms end-of-speech wait (pipe) | ≈ 3.1–5.6 s | **median 1010, p95 1088 ms** |
| WER (same clips) | 1.7 % | 1.7 % |

`docs/bench/*.json` hold the raw numbers. The acknowledgement target (p95 < 1.5 s) is met on GPU in the pipe test; the desktop app's own measurement with a real microphone (System › Voice latency) has **not** been recorded yet. Defects found and fixed: GPU chosen without cuBLAS (every decode failed); keep-warm worker never woke (blocked on its queue).

### Live desktop checks (`zeno-cli session` against the real adapters)

| Check | Result |
|---|---|
| Volume: read 68 %, set 60 %, undo → 68 % | ✔ verified read-backs. A test-script mistake then set 30 %; restored to 68 % and verified |
| Brightness read | ✔ 100 % (WMI) |
| Media status with no player | ✔ "Nothing is playing" (not faked) |
| System status without / with grant | ✔ refused / CPU, memory, battery, RTX 3050 from nvidia-smi |
| Open Calculator; click Seven, Plus, Five, Equals (UIA) | ✔ each control invoked once |
| Describe screen; OCR | ✔ "Display is 12"; OCR read "12" |
| Snap left + undo; minimize; restore | ✔ bounds / show-state read back |
| "Press escape" with Calculator in front | ✔ display 12 → 0 |
| "Open Calculator then switch to Notepad" (no Notepad window) | ✔ step 1 done, step 2 clarified, stopped |
| Find PDFs, refine, create folder + undo (scratch folder) | ✔ |
| Rename without a trusted review (CLI has no review UI) | ✔ review raised with exact paths, expired after 60 s, refused, file unchanged |
| Open example.com (Edge + site grant) | ✔ window title named the site |
| Open the Stayzy fixture in Antigravity | ✔ title "stayzy - Antigravity IDE" |
| Overlay window | ✔ 414×126, visible, topmost, WS_EX_NOACTIVATE, tool window, not foreground |
| Desktop app with hands-free on (tester's microphone) | Observed in Task history: two voice "open a new note" tasks verified, a voice "Open Calculator" refused (not granted), a "Zeno, open." that ran nothing. Transcript accuracy and latency of these were **not** recorded |

### Real microphone, batch R0 (hands-free use during the session, before the scripted checks)

Laptop microphone, hands-free on, GPU cuda/float16, read from System › Voice latency (11 utterances; the commands themselves were not logged by ZENO, by design):

| Measure | Median | p95 |
|---|---|---|
| Speech end → acknowledgement | 750 ms | **1212 ms** (target p95 < 1.5 s: met) |
| Speech end → transcript | 749 ms | 939 ms |
| End-of-speech wait | 660 ms | 670 ms |
| Engine decode | 394 ms | 497 ms |

### Pending (need a person or not implemented)

T02 false triggers, T03 Tamil/Tanglish with a bilingual reviewer, real-microphone latency, the global stop during a live task, approving a review in the panel, live scroll/type-in-field/move/recycle/npm script, media control with a real player, brightness change. See `docs/STATUS.md`.

---

## Run of 2026-12-20 (earlier build)

* Date: 2026-12-20
* OS: Windows 11 Home Single Language, build 22631, x64
* Hardware: 12th Gen Intel Core i5-12500H, 7.7 GB RAM
* Notepad: Microsoft.WindowsNotepad (Store, tabbed, Windows 11)
* Speech: faster-whisper 1.1.1, `small` multilingual model (int8, CPU). Synthesized speech only; no microphone input tested yet
* Account: the developer's own interactive account (no separate test account was available). Only new Notepad windows were written to.

## Automated suites (`scripts\test-all.ps1`)

| Suite | Result |
|---|---|
| Rust broker unit tests (parser, registry, policy, approvals, state machine, cancel/lease, targets, store, text compare) | 49 / 49 pass |
| Rust workflow tests with test doubles (`broker/tests/broker_flow.rs`) | 14 / 14 pass |
| Rust contract fixtures | 3 / 3 pass |
| Rust utterance sets (EN 30, TA-EN 6, text only) | 2 / 2 pass (36 / 36 utterances) |
| Contracts JSON Schema fixtures (ajv) | 15 / 15 pass |
| Desktop UI reducer (vitest) + `tsc` | 6 / 6 pass, typecheck clean |
| Python sidecar (pytest, Python 3.12.10) | 23 / 23 pass |
| GitHub Actions `ci` (windows-latest), commit 42335b4 | all steps pass |

Test doubles never qualify an adapter. They exercise broker logic only.

## Live desktop checks

| Check | Result | Notes |
|---|---|---|
| CLI run 1, "Open Notepad and type project review at four" | **Defect found** | Text was written correctly, but the step was reported `refused/target_stale` because the document identity used the tab name, which Notepad changed after the write. Fixed (runtime-id identity; post-write read failures => `unverified`). |
| CLI run 2 | Same defect | The stale `zeno-cli.exe` binary was used (cargo test does not rebuild bins). |
| CLI run 3 (fixed build) | **Verified** | open 1 new window → empty focused Untitled tab → UIA ValuePattern write once → exact read-back → unsaved. ack 5 ms, total 481 ms |
| Desktop app, Notepad not granted | **Refused correctly** | No action; "Notepad is not in your grants" (text casing fixed afterwards) |
| Desktop app, after granting Notepad in Permissions | **Verified** | New window with exactly `project review at four` (22 chars, unsaved); UI showed Verified |
| Global stop shortcut registration | Registered (Ctrl+Alt+Q) | Pressing it during a running task: **pending** |
| Restored-session tabs | Observed safe | The first launch restored the previous session's tabs into the new window; only the new Untitled tab was written |

Side effects left on this machine: three Notepad windows, each with an unsaved
"project review at four" note (as the procedure requires), plus the restored
previous-session tabs in the first one. Close them as you prefer; ZENO never closes windows.

## Voice engine (synthesized speech, no microphone)

`scripts\voice-smoke.ps1`: a local Windows SAPI voice speaks the command into a 16 kHz mono WAV. The real sidecar transcribes it over its pipe protocol (faster-whisper `small`, int8, CPU), and the transcript goes to `zeno-cli parse`.

| Spoken text | Transcript | Parsed intent | Warm / cold time |
|---|---|---|---|
| Open Notepad and type project review at four | "Open Notepad and type project review at four." (en, 0.993) | notepad_type, text `project review at four` ✔ | 2.5 s / 3.6–5.0 s |
| Zeno, stop | "Zeno, stop." (before the prompt fix: "Xeno, stop.", which was **not** recognised; fixed) | control: stop ✔ | 2.4 s / 3.3 s |
| Hey Zeno, open notepad and type check the booking screen at nine thirty | "… at 9.30." | notepad_type, text `check the booking screen at 9.30` ✘ (digits) | 3.6 s / 5.4 s |

Defects found and fixed while setting this up: missing `requests` dependency, PyAV 19 decoder incompatibility, wake-word mishearing on stop, and digit normalisation of "four".
A real microphone, Tamil and mixed Tamil-English have **not** been tested.

## Performance record

| Metric | Value | Target |
|---|---|---|
| Typed command → plan shown (ack) | 3–5 ms (3 live runs) | p95 < 1.5 s from speech end (speech not measured) |
| Notepad task end-to-end | 408–1219 ms (3 runs, including the defective ones) | none set |
| Stop → broker cancellation (100 calls) | p50 0 µs, p95 0 µs (sub-microsecond) | p95 < 250 ms after a recognised stop |

Spoken-stop recognition latency is not measured (no speech engine).

## SOP release tests

| ID | Status |
|---|---|
| T01 | Typed ×1 verified live; ×10 typed, ×10 voice, offline: **pending** (`scripts\run-t01.ps1 -Runs 10`) |
| T02 | Pending (needs microphone + speech engine; typed fallback works) |
| T03 | Text-side parser sets pass; audio accuracy and bilingual review **pending** |
| T04 | Broker-level: follow-up expiry, forget, pause/resume covered by tests; live focus switching **pending** |
| T05 | Broker cancel during dispatch covered by tests; live stop shortcut + speech interrupt **pending** |
| T06 | Pending (watchers not implemented) |
| T07 | Injected text stays literal (test); approval by audio impossible by construction (test); expired/edited/reused approvals fail (tests). Live content (PDF/page/email) **pending**: no content readers yet |
| T08 | Crash-after-write recovery covered by store test (intent → unknown, task → interrupted, no replay); live crash **pending** |
| T09, T10 | Pending (grid/OCR/display scaling, file moves, power profile not implemented) |
