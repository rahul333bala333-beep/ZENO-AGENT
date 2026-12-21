# ZENO build status

Last updated: 2026-12-21 · build **0.2.0** · branch `phase3/live-mic-fixes` · Host: Windows 11 Home 22631 x64, i5-12500H, 7.7 GB RAM, NVIDIA RTX 3050 Laptop (4 GB) · Rust 1.100.1 · Node 22.24 · Python 3.12.10 · faster-whisper 1.1.1 `small` · CUDA 12 cuBLAS + cuDNN 9

**Not releasable. Do not distribute.** Requirement-by-requirement audit with percentages: `SOP_PROGRESS.md`. What is left and how to resume: `PENDING_TASKS.md`.

## Summary

| | |
|---|---|
| Requirements audited | 377 (see `SOP_PROGRESS.md`) |
| Implemented (verified live + automated only) | 66 % (249 of 377) |
| Verified live | 36 % (135 of 377) |
| Automated tests | **269 pass** (Rust 187: broker 185 + desktop shell 2; contracts 15; desktop UI 20 + typecheck; sidecar 47) |
| Installer | `ZENO_0.2.0_x64-setup.exe`, NSIS x64, **unsigned** |
| Speech (GPU) | decode median 232 / p95 273 ms; pipe speech end → transcript p95 978 ms |
| Stop | broker cancellation p95 0.15 ms; worker stopped p95 31 ms |
| T01 typed | 10/10 verified, median 492 ms |

## This session (0.2.0)

* Fixed: "this" window selection (Razer `RzMonitorForegroundWindow` and NVIDIA overlay were chosen), microphone selection never applied, all mic errors reported as "denied", mic unplug leak, project aliases over 200 chars silently dropped, installed builds unable to find the speech engine, migrations without backup. Details: `BUG_FIX_REPORT.md`.
* Added: device/network/battery/power-plan status (live), power plan switching and session power requests behind reviews, Settings routes, reminders and timers, opt-in alerts with notification center, daily briefing, optional AI provider fallback with consent and Credential Manager keys, routine editor with versions and rollback, live Performance and Devices pages, memory management, first-run setup wizard with engine provisioning, launch at sign-in, NSIS bundle of the engine sources.

## By phase (details in `SOP_PROGRESS.md`)

| Phase | Done (CV+IU) | Verified (CV) | Main gaps |
|---|---|---|---|
| 1 Core | 95 % | 82 % | live crash test, live Ctrl+Alt+Q during a task |
| 2 Voice | 82 % | 45 % | real-mic latency this build, T02, Tamil/Tanglish speech, "beside it" |
| 3 Windows control | 52 % | 32 % | documents, file organization, Playwright, text selection, email/calendar (blocked), multi-monitor (blocked) |
| 4 Autonomy | 70 % | 27 % | schedules, watchers, plugins, priorities |
| UI/UX | 84 % | 53 % | overlay drag/position |
| 5 Installer | 62 % | 12 % | clean-install tests (blocked), signing and updates (blocked), bundled Python |
| 6 Testing | 47 % | 27 % | microphone and bilingual acceptance tests |

## Earlier evidence

Live microphone sessions, false-trigger fix, numbered targets and grid, displays and clipboard: `TEST_REPORT.md`.
