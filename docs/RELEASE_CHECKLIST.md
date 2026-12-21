# Release checklist (build 0.2.0)

**Verdict: not releasable.** Internal testing only; do not distribute (SOP p. 15: "Do not publish or distribute a build without authorization").

## Build record

| Item | Value |
|---|---|
| Version | 0.2.0 |
| Branch / commits | `phase3/live-mic-fixes`, see `git log` (checkpoint commits of 2026-12-21) |
| Installer | `apps\desktop\src-tauri\target\release\bundle\nsis\ZENO_0.2.0_x64-setup.exe` (3.83 MiB, SHA-256 `EBD7A67C7E705BBA24140E8FF2F45756D4254700261425268942BC190C79A7D8`) |
| Signing | **UNSIGNED** (`Get-AuthenticodeSignature` → NotSigned). No certificate available |
| Update signatures | Not configured (no minisign key, no update endpoint) |
| OS / hardware tested | Windows 11 Home 22631 x64, i5-12500H, 7.7 GB, RTX 3050 Laptop, 1 display 125 % |
| Speech model | faster-whisper 1.1.1 `small` multilingual (MIT), CUDA float16 |
| Model licences | Faster-Whisper MIT, CTranslate2 MIT, Whisper weights MIT (Systran conversion) |

## Gates

| Gate | State |
|---|---|
| All automated suites pass | ✔ (see TEST_REPORT) |
| No unapproved write, secret exposure, wrong target, failed stop or duplicate send in any test | ✔ for everything run |
| Stop p95 < 250 ms | ✔ broker 0.15 ms, worker 31 ms |
| Ack p95 < 1.5 s on a real microphone (this build) | ✘ pending (needs you) |
| T01 ×10 voice, offline | ✘ pending (typed ×10 ✔) |
| T02, T03 (bilingual), T05 live stop, T06 two watchers | ✘ pending |
| T07 injection / voice approval | ✔ automated |
| T08 crash after write | ✘ pending live |
| T09 mixed scaling, T10 rollback on hardware | ✘ partial |
| Clean install, upgrade, reinstall, uninstall on a test account | ✘ blocked |
| Signed installer and signed updates | ✘ blocked |
| Failed features disabled | ✔ unimplemented features are refused with a manual route |

## Before any release

1. Complete `PENDING_TASKS.md` §1 and record results in `TEST_REPORT.md`.
2. Install, upgrade from 0.1.0, reinstall and uninstall on a clean test account; check user data is kept and the speech engine provisioning works from the wizard.
3. Sign the executable and the installer; configure signed updates.
4. Re-run `scripts\test-all.ps1` on the release commit.
