# ZENO build status

Last updated: 2026-12-22 · build **0.3.0** · branch `phase3/live-mic-fixes` · Host: Windows 11 Home 22631 x64, i5-12500H, 7.7 GB RAM, NVIDIA RTX 3050 Laptop (4 GB) · Rust 1.100.1 · Node 22.24 · Python 3.12.10 · faster-whisper 1.1.1 `small` · CUDA 12 cuBLAS + cuDNN 9

**Not releasable. Do not distribute.** Requirement-by-requirement audit with percentages: `SOP_PROGRESS.md`. What is left and how to resume: `PENDING_TASKS.md`.

## Summary

| | |
|---|---|
| Requirements audited | 377 (see `SOP_PROGRESS.md`) + Master Prompt 3.0 table |
| Implemented (verified live + automated only) | **85 %** (321 of 377; 0.2.0: 66 %) |
| Verified live | **45 %** (171 of 377; 0.2.0: 36 %) |
| Not implemented / partial / blocked | 5 / 36 / 15 |
| Automated tests | **356 pass** (broker 264, desktop shell 5, contracts 15, UI 23, sidecar 49); all 90 multilingual voice v3 fixtures pass |
| Installer | `ZENO_0.3.0_x64-setup.exe`, NSIS x64 per-user, 4.96 MiB, **unsigned** (SHA-256 starts `b0b182843a9db6d6`) |
| Release start | main window 2.3 s, 34 MB working set (ZENO process; WebView2 separate) |
| Database | schema 5; real data (copied) upgraded 2 → 5 with 53/53 records; lost-WAL copy restored from backup |

## This session (0.3.0)

* Root cause of the empty-database incident found and fixed (all data lived only in an un-checkpointed WAL). Checkpoints, daily verified backups, restore instead of starting empty.
* Floating assistant: drag, per-display position, mic button. Start-menu app discovery and the Everyday PC Controls preset. Window layouts and safe close.
* Documents (PDF/Word/Excel/PowerPoint/text), file organisation, duplicates, zip, backup. Schedules, watchers, plugins.
* Conversation: native streaming model clients, fact-based replies in English/Tamil/Tanglish, "meanwhile", re-explaining results in another language, multi-step planner. Your example dialogue works live without a model.
* Playwright automation browser on Edge; diagnostics; developer helpers; read-only calendar and email connectors; hardware profile, model recommendation, Python auto-provisioning.
* Details: `CHANGELOG.md`, `BUG_FIX_REPORT.md`, `TEST_REPORT.md`.

## By phase (details in `SOP_PROGRESS.md`)

| Phase | Done (CV+IU) | Verified (CV) | Main gaps |
|---|---|---|---|
| 0 Bugs | 89 % | 39 % | live checks of window selection and mic fixes; multi-monitor (blocked) |
| 1 Core | 95 % | 82 % | live crash test, live "Recovering" state |
| 2 Voice | 84 % | 45 % | real-mic latency, Tamil/Tanglish speech accuracy (needs a speaker), echo test |
| 3 Windows control | 87 % | 54 % | text selection, drag and drop, output device, code fixes/deps; live mail/calendar (your account); second display |
| 4 Autonomy | 92 % | 29 % | live runs of schedules/plugins/crash alerts; task priorities |
| UI/UX | 91 % | 53 % | overlay drag live check, multi-monitor overlay |
| 5 Installer | 68 % | 18 % | clean-install tests (VM), signing and updates (certificate + server) |
| 6 Testing | 53 % | 33 % | microphone and bilingual acceptance scripts |

What to do next and the scripts that need you: `PENDING_TASKS.md`.
