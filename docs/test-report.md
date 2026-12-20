# Test report: build 0.1.0-dev (unsigned, not released)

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
