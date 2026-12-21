# ZENO build status

Last updated: 2026-12-21 · Host: Windows 11 Home 22631 x64, i5-12500H, 7.7 GB RAM, NVIDIA RTX 3050 Laptop (4 GB) · Rust 1.100.1 · Node 22.24 · Python 3.12.10 · faster-whisper 1.1.1 `small` · CUDA 12 cuBLAS + cuDNN 9 (pip wheels)

Legend: **Done** = implemented and verified as stated · **Done (code)** = implemented and tested automatically, not yet run live · **Partial** = some checks pending · **Pending** = not implemented · **Needs you** = requires a person (microphone, bilingual reviewer).

Automated suites: **209 tests pass** (Rust 136, contracts 15, desktop 20, sidecar 38). See `docs/test-report.md`, which also holds the live microphone session analysis of 2026-12-21.

## Phase 1 · Voice performance

| Capability | State | Evidence |
|---|---|---|
| Whisper kept loaded between commands; warm-up at start | Done | sidecar loads once; `warm` reports device and warm-up time |
| GPU inference with verified CPU fallback | Done | probe decode at load; fixed: a GPU without cuBLAS was chosen and every decode failed |
| CPU vs GPU benchmark | Done | `tests/interactive/bench_speech.py`: GPU decode 260–310 ms warm, CPU 2.4–4.9 s, same WER 1.7 % (12 synthesized EN clips) |
| GPU keep-warm while the user speaks (laptop GPU downclocks after ~2 s idle) | Done | pipe test after 6 s idle: decode median 308 / p95 387 ms (515 / 614 without) |
| VAD, automatic end of speech, pre-roll | Done (code) | 8 unit tests; live microphone: Needs you |
| Asynchronous processing: in-memory audio, speculative decode at the first pause, keep-warm | Done (code) | protocol/worker tests; live latency: Needs you |
| Acknowledgement and transcription latency measured separately | Done (code) | System › Voice latency (median/p95, copy report). Pipe measurement: speech end → transcript median 1010 / p95 1088 ms incl. the 650 ms end-of-speech wait (target ack p95 < 1.5 s: **met on GPU in the pipe test; not yet measured with a real microphone**; not met on CPU) |
| Numbers, times, proper names | Partial | numbers stay as spoken words in literal text; spoken numbers converted only for command slots (volume, pages, results); project names and a vocabulary setting bias Whisper and are fuzzy-matched ("Stazy" → Stayzy). Real-speech accuracy: Needs you |
| Literal dictation | Done (code) | "Start dictation" … "Zeno, end dictation"; verified append; refuses if the note was edited |
| Speech quality gate (no command from noise) | Done | live session: Notepad opened unasked because Whisper echoed its command prompt on noise (40/40 noise clips). Prompt removed; segments rejected on no-speech probability / log-probability: 0/80 noise clips pass, 0/20 spoken commands rejected, WER unchanged 1.0 %. Real Tamil speech through the gate: Needs you |
| Tamil accuracy kept | Partial | `small` multilingual model kept on both devices; no Tamil voice on this PC to synthesize; Needs you (bilingual reviewer, T03) |

## Phase 2 · Hands-free assistant

| Capability | State | Evidence |
|---|---|---|
| Optional "Hey Zeno" wake word | Done (code), experimental | segments must start with the wake word (`split_wake`, 8 tests). Live session: 9 of 13 voice tasks were "open a new note", most within seconds of another command: false triggers from prompt echo on noise (fixed, see Phase 1). Ignored segments are now counted by reason in System › Voice latency. **Re-test T02 with the fixed build: Needs you** |
| No repeated mic clicks | Done (code) | push-to-talk ends automatically; hands-free keeps listening; 8 s follow-up window with countdown |
| Continuous follow-ups | Done (code) | follow-up window + "it/that" (last verified window, 2 min) |
| English, Tamil, Tanglish | Partial | parser 1.1: paraphrases, Tanglish verb forms, Tamil-script loanwords, status questions. Checked per language: held-out phrasings (untuned) EN 70 %, Tanglish 80 %, Tamil script 100 %, never acted on 20/20 non-commands; the 2 live Tamil transcripts now understood. Speech per language on the real microphone: Needs you |
| Natural spoken replies | Partial | concise/conversational phrasing, preferred name used sparingly, local Windows voices only. **Piper voice not installed** (only David/Zira/Mark on this PC) |
| Interrupt ZENO while speaking | Done (code) | speech is silenced by push-to-talk speech, a wake word, "quiet"/"stop" (bare words accepted only while ZENO speaks or works); own voice ignored |
| Independent emergency stops | Done | Esc, Stop button, overlay Stop, tray Stop, Ctrl+Alt+Q, "Zeno, stop". Fixed: the global shortcut did not close the mic or silence speech. Pressing the shortcut during a live task: Needs you |

## Phase 3 · Windows control

| Capability | State | Evidence |
|---|---|---|
| App launch / switch / window management | Done | Live: Calculator open & switch, snap + undo, minimize/restore |
| Displays ("Move this to display two and maximize it") | Partial | Live: display list (1 display, 125 % scaling). Missing display is asked about (test); two-display move with bounds/monitor verification and undo: workflow test only, **live needs a second monitor** |
| Clipboard ("Read the text I just copied") | Done | Live: read once, evidence holds only the character count. Private-marked content, passwords, codes, cards and keys are never read out (tests). Needs the "Clipboard reading" grant |
| Mouse (by control name), keyboard (allow-list), scrolling | Partial | Live: Calculator buttons via UIA, Esc cleared the display. Scrolling and typing into fields: workflow tests only. Raw coordinate clicks are deliberately **not** offered (no blind input) |
| Numbered targets and grid ("Show numbers. Choose twelve.", "Show grid. Zoom into four.") | Done | Live (Calculator, 125 % scaling): badges drawn on 34–37 controls in a click-through layer kept directly above the target; 7 + 5 = by numbers read back 12; layout change expired old numbers and nothing was pressed; "Close Calculator" refused; grid zoom + preview + confirm pressed "Three". Stale numbers, risky/password targets, grants, Stop and grid expiry: workflow tests |
| Screen understanding (UIA + OCR) | Done | Live: Calculator "Display is 12"; OCR read "12". OCR uses the window's own pixels after a grant, not the Windows capture picker |
| Files and folders | Partial | Live: search, refine, create + undo, rename review raised and expired with no change. Move/recycle with approval: workflow tests (real temp folders) |
| Browser navigation | Partial | Live: example.com in Edge, title verified. Back/forward/reload/find via shortcuts. **Playwright-driven web automation: not implemented** |
| Volume, brightness, media | Partial | Live: volume set + undo, brightness read, media "nothing playing". Brightness set and play/pause with a real player: pending. Bluetooth, Wi-Fi, power profiles: **not implemented** |
| CPU, GPU, RAM, storage diagnostics | Done | Live: quick status incl. RTX 3050 via nvidia-smi; 30 s "why is my PC slow" job with notification (workflow test) |
| VS Code / developer workflows | Partial | Live: Stayzy fixture opened in Antigravity (VS Code is not installed here). `npm run <script>` behind review with readiness check: workflow logic only, live pending |
| Multi-step commands | Done | Live and tests; stops at the first unverified step and reports progress |
| Verification and recovery | Done | every step records evidence; unclear writes become "unverified", never retried blindly |
| Background tasks and notifications | Done (code) | jobs table (migration 0002), Windows notifications + in-app notices with the rule; interrupted on restart |
| Context across apps | Done | "this" = window in front / behind ZENO; "it" = last verified window; result lists for files |
| Confirmation for sensitive operations | Done | trusted review panel; voice/overlay/model can't approve (tests); Stop and grant changes deny |
| Custom routines | Done (code) | saved after a reviewed dry run, versioned; each step re-checked at run time |
| Interruption, cancellation, undo | Done | Stop cancels jobs and reviews; undo with conflict checks (live: volume, snap, folder) |

## Phase 4 · Assistant experience

| Capability | State | Evidence |
|---|---|---|
| Black, white and gold design kept | Done | screenshots in this session |
| Realistic, expressionless robot; subtle mechanical head movement | Done | head layer cut from the approved art, pivoting at the neck; servo-like moves; visor never drawn on |
| Lighting synchronized with speech | Done (code) | ear light pulses on each spoken word boundary; follows the real mic level while listening |
| Idle / Listening / Thinking / Executing / Speaking | Done | reducer tests |
| Compact floating overlay | Done | Live: 414×126, topmost, tool window, WS_EX_NOACTIVATE, not foreground; shows state, step, Pause/Stop, "review needed" |
| Reduced motion, high contrast | Done | motion off on request; robot hidden in forced-colors mode |

## Remaining dependencies and unverified features

* **Needs you:** real-microphone latency (System › Voice latency › Copy report), wake-word false-trigger test (T02), Tamil and Tanglish speech with a bilingual reviewer (T03), pressing Ctrl+Alt+Q during a live task, approving a review in the panel live (rename/move/recycle/npm script), media play/pause with a real player, brightness change.
* **Not implemented:** Piper voice, schedules, file/download watchers, rule-based alerts (battery, disk, app not responding), Playwright web automation, Bluetooth/Wi-Fi/power profiles, the Windows capture picker for OCR, installer packaging of the sidecar (Stage 5), signing.
* VS Code is not installed on this PC; the Antigravity editor was used for the live project test.
* Not releasable. Do not distribute.

## Known issues / decisions

* faster-whisper 1.1.1 needs `requests` and can't use PyAV 19; the sidecar decodes its own WAV clips. GPU support needs `scripts\setup-assistant.ps1 -Gpu` (≈1.1 GB of CUDA libraries).
* Whisper pads every clip to 30 s, so CPU decode is ~2.5 s regardless of length; use the GPU, or accept that CPU misses the 1.5 s target.
* Migration 0002 replaces migration 1's unused placeholder `routines`/`jobs` tables (never written to).
* Brightness uses a fixed WMI PowerShell script (only a validated integer is inserted); external monitors report "unsupported".
* Store apps without a fixed executable (new Paint) are listed as not installed rather than launched through a shell.
* The emblem, wordmark and robot are raster crops of the supplied concept image; official vector assets are still missing.
