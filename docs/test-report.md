# Test report: build 0.1.0-dev (unsigned, not released)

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
