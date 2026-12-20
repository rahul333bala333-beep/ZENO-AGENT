# ZENO build status

Last updated: 2026-12-20 · Host: Windows 11 Home 22631 x64, i5-12500H, 7.7 GB RAM · Rust 1.100.1 · Node 22.24 · Python 3.12.10 (user install) · faster-whisper 1.1.1 + `small` model

Legend: **Done** = implemented and verified as stated · **Partial** = implemented, some checks pending · **Pending** = not implemented · **Blocked** = needs a dependency named in the row.

## Gate 1 · Stage 1: trusted desktop core

| Capability | State | Evidence / dependency |
|---|---|---|
| Monorepo (apps/desktop, src-tauri, broker, workers/assistant, packages/contracts, tests, fixtures, docs) | Done | this repository |
| Versioned contracts (proposal, step result, intent, sidecar message) as JSON Schema + TS + Rust mirrors; unknown fields fail closed | Done | 15 ajv fixture tests; 3 Rust fixture tests |
| Deterministic intent parser v1.0.0 (no AI key, no network) | Done | 10 unit tests; 36 utterance fixtures (30 EN, 6 TA-EN) |
| Tool registry v1.0.0 (args, target resolver, risk, scope, timeout, effects, evidence, rollback) | Done | 6 unit tests |
| Consent policy: grants per app/folder/site/connector, act / ask / review / hand back / reject | Partial | app grants used live; folder/site/connector scopes modelled, no adapter uses them yet |
| Approvals bound to action, target, args, session, revision; 60 s expiry; consumed once; voice/model/content cannot approve | Done (logic) | 4 unit tests. No tool in this build needs approval yet (project.run_script has no adapter) |
| Task state machine (14 states) with validated transitions | Done | unit + store tests |
| Target registry: broker-minted refs bound to session, pid + start time, window, editor, document runtime id | Done | unit tests + live run |
| SQLite store, reversible migrations, foreign keys, transactional transitions, intent records before writes, restart recovery, 7-day retention | Done | 7 store tests incl. simulated crash |
| Real Notepad adapter (UIA ValuePattern, SendInput fallback with focus checks) | Done | live runs on this machine (see test-report.md) |
| Real window snap adapter (Win32 + DWM bounds verification) | Partial | test-double tests pass; **live run pending** |
| Cancellation: global stop epoch, per-task tokens, single foreground lease, pause/resume with revalidation | Done | workflow tests; broker cancel p95 < 1 µs (100 calls) |
| Esc in focus, tray Stop, global stop shortcut (Ctrl+Alt+Q, configurable); automation disabled if registration fails | Done | shortcut showed "Registered" in the live app; disable path unit-tested. **Pressing the global shortcut during a live task: pending** |
| Desktop shell (Tauri 2, React, TS, Tailwind, shadcn-style components), ZENO black/white/gold design | Done | live app screenshots; typed command -> Verified in real Notepad |
| Status language (Idle … Verified/Partial/Unverified/Failed/Cancelled), "On device" only while processing | Done | reducer tests |
| First demonstration, typed | Done | live: Verified via CLI (481 ms) and via the desktop UI |
| First demonstration ×10 (T01 typed), offline, after focus loss | Pending | run `scripts\run-t01.ps1` in a test account |

## Gate 2 · Stage 2: voice and conversation

| Capability | State | Dependency |
|---|---|---|
| Mic capture (push to talk), real-input waveform, stream closed when idle/muted | Done (code) | Not exercised live: no speech engine |
| Sidecar protocol (pipes, request IDs, 1 MiB limit, timeouts, late replies ignored, private audio dir) | Done | 23 pytest tests pass; handshake from the desktop app reports speech available (gold mic) |
| Local Faster-Whisper transcription | Partial | English verified on synthesized speech (`scripts\voice-smoke.ps1`). Real microphone, Tamil and mixed Tamil-English: **pending** (needs a person speaking; bilingual reviewer for T03) |
| Spoken numbers stay as words | Partial | decoding prompt keeps "four" as spoken; times still become digits ("nine thirty" → "9.30"). Workaround: type the command |
| Transcription latency | Not met | 2.4–2.5 s warm for a ~3 s clip with the `small` model on CPU (target: acknowledgement p95 < 1.5 s). The `base` model is faster but weaker for Tamil |
| Spoken replies | Partial | Local Windows voices only (online voices filtered out). Piper voice: not installed |
| Reserved "Zeno, stop" detected locally before planning | Done | unit + workflow tests (text). Audio path pending engine |
| Follow-up reference ("move it left") 2-minute window, forget session | Done (broker) | 8-second visible countdown in UI: **pending** |
| Dictation mode | Pending | parser recognises the phrases; broker says unavailable |
| Optional wake word | Pending | gated on false-trigger tests (T02) |
| T01 voice, T02, T03, T04, T05 | Pending | speech engine; bilingual reviewer for T03 |

## Gates 3–6

| Stage | State | Notes |
|---|---|---|
| 3 Desktop tools (apps beyond Notepad, media, files, browser/Playwright, devices, project run, OCR, model connectors) | Pending | `project.run_script` registered as review-only with no adapter. Planner adapter interface + strict output validation written; no provider configured |
| 4 Routines, watchers, schedules, alerts, plugins | Pending | Automations tab states this honestly |
| 5 Installer and recovery | Pending | NSIS target configured; sidecar not bundled; no updater signing; **unsigned** |
| 6 Release evidence | Pending | Not releasable. Do not distribute |

## Known issues / decisions

* faster-whisper 1.1.1 is incompatible with PyAV 19 (`metadata_errors` argument) and needs `requests`, which newer huggingface_hub no longer installs. The sidecar decodes its own 16 kHz mono WAV clips with the standard library (no FFmpeg at runtime), and `requests` is pinned.
* Whisper heard "Zeno, stop" as "Xeno, stop". The local stop check now accepts common spellings of the wake word (xeno, zino, zeeno, zenno, zenu), and the decoding prompt biases toward "Zeno".
* Install the speech engine and model from a normal terminal, not from inside a sandboxed or packaged app shell: some app shells redirect `%LOCALAPPDATA%` to a private copy, which ZENO then cannot see.

* Windows 11 Notepad names untitled tabs after their first line, so document identity uses the tab's UIA runtime id, not its name. A first version keyed on the name **misreported a successful write as refused**; fixed and covered (post-write read failures can only be "unverified").
* Windows 11 Notepad restores the previous session's tabs into the first new window. ZENO only writes into the freshly created, empty, selected tab; otherwise it requests a new tab and re-verifies emptiness.
* The emblem/wordmark/robot are raster crops of the supplied concept image. **Missing: official vector emblem and wordmark** (slot: `assets/brand/`, replace `apps/desktop/src/assets/brand/*.png` and regenerate icons with `npx tauri icon`).
* The compact (target-app-in-front) panel is pending: showing a second window must not steal focus from the target, which needs a non-activating window and its own tests.

## 2026-12-21 session (v2.0 SOP, Phases 1–5) — work in progress, not committed

| Item | State | Evidence |
|---|---|---|
| Whisper kept loaded + warmed; GPU (RTX 3050, cuda/float16) with verified CPU fallback | Done | `tests/interactive/bench_speech.py`; fallback probe fixes a bug where a GPU without cuBLAS was chosen and every decode failed |
| Benchmark CPU vs GPU (12 synthesized EN clips) | Done | GPU decode median 260–310 ms (warm); CPU int8 2.4–4.9 s; WER 1.7% both (`docs/bench/`) |
| GPU keep-warm while speaking (laptop GPU downclocks after ~2 s idle: 650–800 ms decode) | Done | pipe test after 6 s idle: decode median 308 / p95 387 ms; speech end → transcript median 1010 / p95 1088 ms incl. 650 ms end-of-speech wait |
| VAD + automatic end of speech, pre-roll, speculative decode at first pause | Done (code + 8 unit tests) | Live microphone: **pending** |
| Audio in memory only (no temp WAV), ack vs transcript latency recorded separately (System view) | Done (code) | Live figures: pending a real-mic session |
| Literal dictation mode ("Zeno, end dictation"), verified append | Done | 3 broker workflow tests |
| Hands-free "Hey Zeno" (opt-in), follow-up 8 s countdown, own-voice rejection, barge-in | Implemented, **unverified live** | false-trigger test (T02) pending |
| Global stop now also closes the mic and silences speech | Done (code) | live press pending |
| Robot: head layer with neck pivot, 5 states, ear light from real mic level / word boundaries | Implemented | app launches and renders (screenshot); motion review pending |
| Phase 3 (Windows control beyond Notepad/snap), compact overlay window | **Pending** | not started in this session |
| Proper names: "Stayzy" still heard as "Stazy" | Open | vocabulary setting added; fuzzy alias matching pending |
