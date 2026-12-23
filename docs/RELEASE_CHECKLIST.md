# Release checklist (build 0.4.0)

**Verdict: not releasable.** Internal testing only; do not distribute (SOP p. 15: "Do not publish or distribute a build without authorization").

## Build record

| Item | Value |
|---|---|
| Version | 0.4.0 |
| Branch | `phase3/live-mic-fixes` (local checkpoint commits; nothing pushed) |
| Installer | `ZENO_0.4.0_x64-setup.exe`, 5.1 MB, SHA-256 `b581ef737fd8a7f5734c0a51d41ad9a5653f797fd24668824abce2c5762afa68` |
| Signing | **UNSIGNED**; no certificate available |
| Updates | Not configured |
| Tested on | Windows 11 Home 22631 x64, i5-12500H, 7.7 GB, RTX 3050 Laptop, one display at 125 % |
| Parts under their own licences | faster-whisper, CTranslate2, Whisper weights (MIT); Piper (GPL-3.0, downloaded on request and loaded by the assistant process: check the licence terms before distributing); Tamil voice `ta_IN-rasa_female` (CC BY 4.0); Ollama (MIT) and the model you choose (its own licence), downloaded on request |

## Gates

| Gate | State |
|---|---|
| All automated suites pass | ✔ 423 |
| No unapproved write, wrong target, failed stop or duplicate in any run | ✔ for everything run |
| Stop p95 < 250 ms | ✔ |
| T01 ×10 typed | ✔ 10 of 10 |
| T07 injection, T08 crash, T10 restore | ✔ |
| Upgrade, reinstall, uninstall | ✔ in an isolated profile |
| Reply p95 < 1.5 s and ≥ 90 % understood with a real voice, three languages | ✘ needs you |
| Clean Windows account, second display | ✘ needs them |
| Signed installer and updates | ✘ needs a certificate and a server |

## Before any release

1. Complete `USER_CHECKLIST.md` and record results in `TEST_REPORT.md`.
2. Install, upgrade from 0.1.0, reinstall and uninstall on a clean test account; check user data is kept and the speech engine provisioning works from the wizard.
3. Sign the executable and the installer; configure signed updates.
4. Re-run `scripts\test-all.ps1` on the release commit.
