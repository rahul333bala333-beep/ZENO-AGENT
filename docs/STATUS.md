# ZENO build status

Last updated: 2026-12-23 · build **0.4.0** · branch `phase3/live-mic-fixes` · Host: Windows 11 Home 22631 x64, i5-12500H, 7.7 GB RAM (5.4 GB usable), NVIDIA RTX 3050 Laptop (4 GB)

**Not releasable. Do not distribute.** Unsigned, and not yet accepted with a real voice.

| | |
|---|---|
| Requirements audited | 377 (`SOP_PROGRESS.md`; figures computed by `scripts/sop-percent.py`) |
| Implemented (CV + IU) | **94 %** (355 of 377; 0.3.0: 85 %) |
| Verified live on this PC (CV) | **77 %** (290 of 377; 0.3.0: 45 %) |
| Not implemented / partial / blocked | 0 / 10 / 12 (0.3.0: 5 / 36 / 15) |
| Automated tests | **423 pass** (broker 306, desktop shell 7, contracts 15, interface 37, assistant 58); all 90 multilingual text fixtures pass |
| Installer | `ZENO_0.4.0_x64-setup.exe`, per user, 5.1 MB, **unsigned**, SHA-256 `b581ef737fd8a7f5734c0a51d41ad9a5653f797fd24668824abce2c5762afa68` |
| Conversation model | Gemma 3 4B recommended (held a Tamil conversation; can be wrong about facts); qwen2.5:3b is good in English but unusable in Tamil |

"Verified live" means run against real Windows, a real browser, a real model or the installed app, on disposable files and profiles. It does not mean tested with your voice: that is `USER_CHECKLIST.md` part A.

| Phase | Rows | CV | IU | PI | BL | Implemented | Verified |
|---|---|---|---|---|---|---|---|
| 0. Bugs (audit item 02) | 18 | 10 | 7 | 0 | 1 | 94 % | 56 % |
| Phase 1 · Trusted desktop core | 22 | 20 | 2 | 0 | 0 | 100 % | 91 % |
| Phase 2 · Voice and conversation | 44 | 26 | 13 | 3 | 2 | 89 % | 59 % |
| Phase 3 · Windows system control | 149 | 130 | 17 | 0 | 2 | 99 % | 87 % |
| Phase 4 · Autonomous intelligence | 63 | 48 | 15 | 0 | 0 | 100 % | 76 % |
| UI/UX | 32 | 27 | 4 | 0 | 1 | 97 % | 84 % |
| Phase 5 · Installer, updates, recovery | 34 | 22 | 6 | 1 | 5 | 82 % | 65 % |
| Phase 6 · Testing and release | 15 | 7 | 1 | 6 | 1 | 53 % | 47 % |

* What changed: `CHANGELOG.md` · bugs and causes: `BUG_FIX_REPORT.md` · what was run: `TEST_REPORT.md`
* What needs you: `USER_CHECKLIST.md` · what is left to develop: `PENDING_TASKS.md`
