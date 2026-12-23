# ZENO AI: Windows voice agent

ZENO controls approved Windows apps by typed or spoken command and **verifies every result from the target itself**. A local Rust broker decides what may run. Planners, including any future AI model, can only propose steps. Core commands need no AI key and no network.

**Status (0.4.0):** 94 % of the audited requirements are built and 77 % are verified live on the development PC; 425 automated tests pass. Still open: acceptance with a real voice in three languages, a clean Windows account, and signing. Status: [docs/STATUS.md](docs/STATUS.md) · evidence: [docs/SOP_PROGRESS.md](docs/SOP_PROGRESS.md) · tests: [docs/TEST_REPORT.md](docs/TEST_REPORT.md) · what needs you: [docs/USER_CHECKLIST.md](docs/USER_CHECKLIST.md). **Unsigned test build.**

## Download

[Releases](https://github.com/rahul333bala333-beep/ZENO-AGENT/releases): an MSI for all users or a setup for one user. Unsigned test builds.

![ZENO assistant page](docs/design/assistant-ivory.jpg)

## Prerequisites (Windows 11 x64)

* Node.js 20+ and npm
* Rust (stable, `x86_64-pc-windows-msvc`) and Visual Studio 2022 Build Tools (C++ workload)
* WebView2 runtime (included in Windows 11)
* Voice only: Python 3.11+ (`winget install Python.Python.3.12`)

## Set up and run

```powershell
cd D:\agent\ZENO-AGENT
npm install
npm run dev
```

On first launch, open **Permissions** and allow **Notepad**, then type:

```
Open Notepad and type project review at four
```

ZENO opens a new Notepad window, writes the text once, reads it back, confirms the note is unsaved, and says "The note contains your text. It is still unsaved."

Stop at any time: **Esc** (window in focus), **Ctrl+Alt+Q** (global, configurable in Settings), tray → **Stop everything**, or "Zeno, stop".

## Voice (local speech)

```powershell
.\scripts\setup-assistant.ps1 -DownloadModel -Gpu
```

`-Gpu` adds NVIDIA's CUDA 12 cuBLAS and cuDNN 9 libraries (~1.1 GB) so an NVIDIA GPU decodes in ~0.3 s instead of ~2.5 s on the CPU; leave it out on PCs without one. This creates `workers\assistant\.venv`, installs `faster-whisper==1.1.1` and downloads the multilingual `small` model (~480 MB) to `%LOCALAPPDATA%\ZENO\models`. That is the only network step. Add `-Model base` (~145 MB, faster, weaker for Tamil) on a slow connection. Run it from a normal PowerShell window. Restart ZENO and the mic button turns gold once the model has loaded (System shows the device). Click the mic (or press **Ctrl+Space** in the window) and speak: ZENO stops listening by itself after a short pause, and listens for 8 more seconds for a follow-up. **Hands-free** (opt-in, experimental) listens for "Hey Zeno". **Start dictation** types what you say literally until "Zeno, end dictation". System › Voice latency shows acknowledgement and transcription times for your own voice.

Benchmarks (no microphone):

```powershell
workers\assistant\.venv\Scripts\python.exe tests\interactive\bench_speech.py --devices cuda,cpu
workers\assistant\.venv\Scripts\python.exe tests\interactive\latency_pipe.py
```

Check the speech pipeline without a microphone (a local Windows voice speaks the command into a WAV file):

```powershell
.\scripts\voice-smoke.ps1
```

## Tests

```powershell
.\scripts\test-all.ps1
```

Runs the Rust broker suites (unit, workflow with test doubles, contract fixtures, utterance sets), the JSON-Schema contract tests, the UI reducer tests and typecheck, and the Python sidecar tests if the venv exists.

Interactive desktop check (T01). It opens N Notepad windows, so run it in a test account with nobody using the mouse:

```powershell
.\scripts\run-t01.ps1 -Runs 10
```

Broker harness without the UI:

```powershell
cd apps\desktop\src-tauri
cargo run -p zeno-broker --bin zeno-cli -- run --grant notepad "Open Notepad and type project review at four"
cargo run -p zeno-broker --bin zeno-cli -- probe all
"open calculator`nclick the seven button`nwhat's on my screen" | cargo run -q -p zeno-broker --bin zeno-cli -- session --grant calculator
```

`probe` only reads (foreground window, approved apps, audio, media, brightness, system). `session` runs one command per line in one broker; grant capabilities, folders and sites with `--allow connector:audio`, `--allow folder:C:\path`, `--allow site:example.com`. The CLI has no review panel, so steps that need your review are refused after 60 s.

What ZENO can do: [docs/VOICE_COMMANDS.md](docs/VOICE_COMMANDS.md) (phrases), `docs/capabilities.md` (grants, policy and evidence per command), [docs/PERMISSIONS.md](docs/PERMISSIONS.md) (policy), [docs/FEATURE_MATRIX.md](docs/FEATURE_MATRIX.md). Diagnostics: `zeno-cli windows` (which window "this" is and why), `zeno-cli probe devices`, `zeno-cli stop-inflight --runs 20`.

## Recovery

* Data lives in `%LOCALAPPDATA%\ai.zeno.desktop\zeno.db`. On startup ZENO closes expired grants, marks unfinished tasks *interrupted*, and marks unresolved writes *unknown*. It never replays them and doesn't resume until you ask.
* Clear history: **Task history → Clear history** (this also removes undo data).
* Full reset: quit ZENO from the tray, then delete `%LOCALAPPDATA%\ai.zeno.desktop`.

## Build an installer (internal testing only)

```powershell
.\scripts\build-release.ps1
```

This produces an **unsigned** NSIS installer (`ZENO_0.4.0_x64-setup.exe`) under `apps\desktop\src-tauri\target\release\bundle\nsis`. It bundles the speech engine sources and `scripts\provision-assistant.ps1`; on first start the setup wizard installs the engine into `%LOCALAPPDATA%\ZENO\engine` after you click **Set up voice** (Python 3.11+ required). Signed updates are not configured. See [docs/INSTALLATION_GUIDE.md](docs/INSTALLATION_GUIDE.md) and [docs/RECOVERY_GUIDE.md](docs/RECOVERY_GUIDE.md).

## Repository layout

| Path | Contents |
|---|---|
| `apps/desktop` | Tauri 2 + React UI |
| `apps/desktop/src-tauri` | desktop shell (commands, tray, shortcut, sidecar pipe) |
| `apps/desktop/src-tauri/broker` | trusted broker crate + `zeno-cli` harness + tests |
| `workers/assistant` | Python sidecar (speech, optional planner) |
| `packages/contracts` | JSON Schemas + TypeScript types |
| `tests/contract` | shared cross-language fixtures |
| `fixtures` | disposable Stayzy project, utterance sets, injection documents |
| `docs` | SOP_PROGRESS, STATUS, FEATURE_MATRIX, capabilities, PERMISSIONS, VOICE_COMMANDS, ARCHITECTURE, TEST_REPORT, PERFORMANCE_REPORT, BUG_FIX_REPORT, INSTALLATION_GUIDE, RECOVERY_GUIDE, RELEASE_CHECKLIST, PENDING_TASKS, privacy, design concept |

## Brand assets

The emblem, wordmark and robot art are crops of the supplied concept image (`docs/design/concept-v2-assistant.png`). The official vector emblem and wordmark are **missing**. Drop them into `assets/brand/`, replace `apps/desktop/src/assets/brand/*.png`, and regenerate the app icons with `npx tauri icon <png>` in `apps/desktop`.
