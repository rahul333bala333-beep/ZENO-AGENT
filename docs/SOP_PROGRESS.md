# ZENO SOP progress audit

Reference: ZENO_AI_SOP.pdf v2.0 (16 pages) and ZENO_AI_Master_Prompt_v2.md, plus the expanded requirement list of 2026-12-21.
Audited build: **0.2.0** on branch `phase3/live-mic-fixes` (started from `353af60`). Host: Windows 11 Home 22631 x64, i5-12500H, 7.7 GB RAM, RTX 3050 Laptop 4 GB, one 1920×1080 display at 125 %.

## Status classes

| Code | Meaning |
|---|---|
| **CV** | Completed and verified: implemented, automated tests pass, **and** run against the real Windows adapter or hardware with evidence (this file, `TEST_REPORT.md`) |
| **IU** | Implemented but unverified live: code and automated tests (workflow tests with test doubles, unit tests) pass; no live run yet |
| **PI** | Partially implemented: some of the requirement exists; the gap is named |
| **FR** | Fix required: implemented but a known defect remains |
| **NI** | Not implemented |
| **BL** | Blocked: needs something this environment does not have (named) |

Live-test conventions: "live" means the real adapter on this PC (`zeno-cli` harness or the desktop app). A workflow test with a test double never qualifies an adapter (SOP p. 15).

## Phase summary (computed from the requirement rows below; a range row such as D01–D10 counts as 10)

| Phase | Rows | CV | IU | PI | FR | NI | BL | Done (CV+IU) | Verified (CV) |
|---|---|---|---|---|---|---|---|---|---|
| 0. Bugs (audit item 02) | 18 | 7 | 9 | 1 | 0 | 0 | 1 | 89 % | 39 % |
| Phase 1 · Trusted desktop core | 22 | 18 | 3 | 1 | 0 | 0 | 0 | 95 % | 82 % |
| Phase 2 · Voice and conversation | 44 | 20 | 16 | 5 | 0 | 1 | 2 | 82 % | 45 % |
| Phase 3 · Windows system control | 149 | 48 | 29 | 23 | 0 | 39 | 10 | 52 % | 32 % |
| Phase 4 · Autonomous intelligence | 63 | 17 | 27 | 7 | 0 | 11 | 1 | 70 % | 27 % |
| UI/UX | 32 | 17 | 10 | 4 | 0 | 0 | 1 | 84 % | 53 % |
| Phase 5 · Installer, updates, recovery | 34 | 4 | 17 | 5 | 0 | 0 | 8 | 62 % | 12 % |
| Phase 6 · Testing and release | 15 | 4 | 3 | 7 | 0 | 0 | 1 | 47 % | 27 % |
| **Total** | **377** | **135** | **114** | **53** | **0** | **51** | **24** | **66 %** | **36 %** |

"Done" counts CV and IU; "Verified" counts CV only. **The product is not 100 % complete and must not be released**: see `PENDING_TASKS.md`.

---

## 0. Bugs (audit item 02)

| ID | Requirement | Location | Status | Evidence / gap | Correction / next |
|---|---|---|---|---|---|
| B01 | Window behind ZENO: exclude helper windows (Razer) | `broker/src/winselect.rs`, `adapters/windows_desktop.rs` | CV | Live `zeno-cli windows` on this PC: `razerappengine.exe` `RzMonitorForegroundWindow` (topmost, 0×0, titled) was the first "app window" and became "this"; now `Helper`/`TooSmall`. 10 unit tests | — |
| B02 | Exclude invisible, minimized, cloaked, zero-size, off-screen windows | `winselect.rs` | CV | Live dump shows Cloaked/Minimized/Shell classification; unit tests | — |
| B03 | Exclude ZENO's own overlays and WebView2 child processes | `winselect.rs`, `zeno_pids()` | IU | Unit test; overlays share ZENO's pid (live dump marks `zeno`) | Live check with the desktop app in front |
| B04 | Legitimate topmost apps remain supported | `winselect.rs` | IU | Unit test `legitimate_topmost_apps_stay_supported_but_ask_when_competing` | — |
| B05 | Intended foreground app identified (last foreground before ZENO) | foreground tracker in `windows_desktop.rs` | IU | Tracker remembers hwnd+pid+start; unit + workflow tests | Live: click ZENO after Notepad, say "snap this left" |
| B06 | Ambiguous targets trigger clarification | `desktop_exec.rs` `resolve_target` | IU | Workflow test `an_ambiguous_this_asks_and_nothing_moves` | — |
| B07 | Unapproved intended window never replaced by another approved app | `winselect.rs`, policy | CV | Unit + workflow tests; live: Edge (ungranted in CLI) was not substituted | — |
| B08 | Target identity revalidated before execution | `broker.rs` precheck (pid, process start, session, window) | CV | Existing live evidence (T04 class) + tests | — |
| B09 | Verify with Calculator, Notepad, browsers | live `zeno-cli session` | CV | 8/8 verified: open Calculator, snap this left, undo, open Notepad and type, snap this right, undo, snap calculator right, undo | Browser snap live pending (user was watching a video in Edge) |
| B10 | Speech recognition false triggers | `speech.py` quality gate | CV | Earlier session: 0/80 noise clips pass, 0/20 commands rejected | Re-test T02 live |
| B11 | Microphone resource leaks / device loss | `hooks/useMic.ts` | IU | Track `ended` closes the AudioContext and stream; hands-free reconnects on `devicechange`; selected-but-missing mic falls back to default with a notice | Live unplug test |
| B12 | Mic failure reported as "denied" for every error | `useVoiceLoop.ts` | IU | Fixed: denied / no device / busy now give distinct, accurate messages (code review + typecheck) | — |
| B13 | Settings with no implementation: microphone selection | `SettingsPanel.tsx`, `App.tsx` | IU | `microphone` pref existed and `useMic` accepted a deviceId, but nothing passed it. Now a picker in Settings and setup | Live |
| B14 | Project aliases silently refused after ~2 projects | `broker.rs` `set_preference` | IU | 200-char limit for every pref; aliases/vocabulary now 8000 (unit-level check via workflow tests that save JSON) | — |
| B15 | Installed build can't find the speech engine | `src-tauri/src/sidecar.rs` | PI | `locate()` used the compile-time repo path only. Now also `%LOCALAPPDATA%\ZENO\assistant\.venv` provisioned by the setup wizard | Live provisioning on a clean PC: **BL** (no clean PC) |
| B16 | Stale "Not in this build: alerts" text in Automations | `AutomationsView.tsx` | IU | Updated to the real state | — |
| B17 | GPU/CPU fallback | `speech.py` probe decode | CV | Earlier session (GPU without cuBLAS chosen then failed; fixed) | — |
| B18 | Multi-monitor coordinate errors, overlay positioning on second display | `windows_window.rs`, `marks_overlay.rs` | BL | Only one monitor on this PC | Second monitor |

## Phase 1 · Trusted desktop core

| ID | Requirement | Location | Status | Evidence / gap |
|---|---|---|---|---|
| P1.01 | Tauri 2 desktop architecture | `apps/desktop/src-tauri` | CV | Builds; earlier live sessions |
| P1.02 | React + TypeScript frontend | `apps/desktop/src` | CV | `tsc` clean, 20 UI tests |
| P1.03 | Rust command broker | `broker/` | CV | 187 Rust tests; live sessions |
| P1.04 | Python AI speech sidecar | `workers/assistant` | CV | 47 pytest; earlier live mic session |
| P1.05 | Secure local communication (private pipes, size limits, request ids, timeouts) | `sidecar.rs`, `protocol.py` | CV | Protocol tests; unknown fields fail closed |
| P1.06 | Typed communication contracts | `packages/contracts`, `contracts.rs` | CV | 15 schema tests, 3 cross-language fixtures |
| P1.07 | SQLite database, foreign keys, transactions | `store.rs` | CV | Store tests; live DB in use |
| P1.08 | Migrations (reversible) | `broker/migrations/0001–0004` | CV | up/down test to version 0 and back |
| P1.09 | Application permissions (apps, folders, sites, connectors) | `policy.rs`, Permissions view | CV | Live refusals and grants |
| P1.10 | Task execution engine | `broker.rs`, `desktop_exec.rs` | CV | Live |
| P1.11 | Task cancellation | `cancel.rs` | CV | Stop latency measured (see PERFORMANCE_REPORT) |
| P1.12 | Error recovery (unverified never retried blindly) | `broker.rs` | CV | Workflow tests; earlier live |
| P1.13 | Task history | History view, `tasks/steps` | CV | Live |
| P1.14 | Logging and diagnostics (redacted, no content) | store, System view | CV | — |
| P1.15 | System tray (show, stop, pause, resume, permissions, quit) | `lib.rs` `build_tray` | CV | Earlier live |
| P1.16 | Global emergency stop (configurable, disables automation if registration fails) | `lib.rs` | IU | Registration verified; **pressing Ctrl+Alt+Q during a live task: pending** |
| P1.17 | Startup / shutdown lifecycle | `lib.rs` | CV | — |
| P1.18 | Crash recovery (interrupted tasks, unknown intents, no replay) | `store.rs` `recover_on_start` | IU | Unit tests; T08 live crash pending |
| P1.19 | Dependency health checks (speech engine, GPU, stop shortcut) | System view, setup wizard | IU | Setup wizard reports Python, GPU, engine, model |
| P1.20 | Configuration management (prefs allow-list, sanitized) | `broker.rs` | CV | — |
| P1.21 | Every desktop operation through the broker | registry + precheck | CV | Model suggestions also re-enter the broker (tests) |
| P1.22 | State transitions incl. Idle/Listening/…/Recovering, Verified only on evidence | `task.rs`, `store.ts` | PI | 14 task states + mic states. "Recovering" is reported as *interrupted* + restart report, not a live state |

## Phase 2 · Voice and conversation

| ID | Requirement | Location | Status | Evidence / gap |
|---|---|---|---|---|
| P2.01 | Preserve GPU speech (CUDA float16, small multilingual) | `speech.py` | CV | Unchanged this session |
| P2.02 | Reproduce real-mic latency (prior: median 673/750, p95 923/1212 ms) | System › Voice latency | BL | Needs you at the microphone (script in `PENDING_TASKS.md`). Pipe benchmark rerun: see PERFORMANCE_REPORT |
| P2.03 | "Hey Zeno" wake word | `useVoiceLoop.ts`, `split_wake` | IU | Experimental; T02 re-test needs you |
| P2.04 | Hands-free listening | same | IU | — |
| P2.05 | Push-to-talk | same | CV | Earlier live |
| P2.06 | Automatic speech / end-of-speech detection | `vad.ts` | CV | Earlier live |
| P2.07 | Background noise handling (quality gate) | `speech.py` | CV | 0/80 noise clips |
| P2.08 | Echo cancellation / suppression | getUserMedia `echoCancellation`, own-voice ignore | PI | Browser AEC + ignoring ZENO's own speech; no measured echo test |
| P2.09 | Speech interruption (barge-in) | `useVoiceLoop.ts` | IU | Live barge-in pending |
| P2.10 | Silence handling | VAD timeout | CV | — |
| P2.11 | Microphone device selection | Settings, setup wizard | IU | Fixed this session (B13) |
| P2.12 | Automatic microphone reconnection | `useMic.ts` | IU | Added this session (B11) |
| P2.13 | GPU acceleration | `speech.py` | CV | — |
| P2.14 | Automatic CPU fallback | `speech.py` | CV | — |
| P2.15 | Model warm-up | sidecar | CV | — |
| P2.16 | Speculative decoding at first pause | `useVoiceLoop.ts` prefetch | IU | Pipe tests |
| P2.17 | In-memory audio | `audio_b64` | CV | — |
| P2.18 | English | parser 1.2 | CV | 30/30 T03 text set; real speech accuracy pending |
| P2.19 | Tamil | parser + `small` model | PI | Text sets 100 %; **real Tamil speech: BL (bilingual reviewer)** |
| P2.20 | Tanglish / mixed | `nlu.rs` | PI | Text sets; real speech BL |
| P2.21 | Indian English accents | model | BL | Needs recorded speech |
| P2.22 | Personalized vocabulary (hotwords) | Settings "Names to recognise" | CV | — |
| P2.23 | Application names (fuzzy) | `resolve_app` | CV | — |
| P2.24 | Project names (Stayzy/Stazy) | fuzzy match | CV | — |
| P2.25 | Names, dates and numbers | `number()`, reminders time parser | IU | Spoken numbers for slots; reminder times tested |
| P2.26 | Literal dictation mode | dictation | IU | Live mic pending |
| P2.27 | Automatic language selection / manual lock | Settings | CV | — |
| P2.28 | Zeno/Xeno, Stayzy/Stazy, spoken numbers, times, app and folder names | `is_reserved_stop`, fuzzy, reminders | IU | Unit tests; times new this session |
| P2.29 | Multi-turn conversation, "it"/"that" | `targets.rs` follow-up | CV | Earlier live (snap + undo on "it") |
| P2.30 | "Now open Notepad beside it" | — | NI | Arrangement relative to another window not implemented |
| P2.31 | Undo last action (layout) | `undo_last` | CV | Live (snap/volume/folder) |
| P2.32 | Conversation interruption / mid-task correction ("actually, use the other window") | parser controls, plan revision | PI | Pause/resume/cancel; correction re-planning partial |
| P2.33 | Short-term contextual memory (2 min) | `targets.rs` | CV | — |
| P2.34 | Optional long-term preferences, user-controlled | Settings › Memory | IU | Added this session |
| P2.35 | Natural spoken responses, concise/conversational/silent | `speech.ts`, Settings | CV | — |
| P2.36 | Adjustable response speed | Settings › Voice | IU | Added this session |
| P2.37 | Adjustable voice volume | Settings › Voice | IU | Added this session |
| P2.38 | Offline voice processing | local Whisper | CV | — |
| P2.39 | Speak naturally without exact sentences | `nlu.rs` + optional model fallback | PI | Held-out EN 70 %, Tanglish 80 % (untuned). Model fallback added (off by default) |
| P2.40 | Provider-independent reasoning layer | `reasoning.rs`, `desktop_exec/model.rs` | IU | 12 tests (unit + workflow with fake planner) |
| P2.41 | Ollama / Claude / OpenAI / Gemini adapters | `planner.py` | IU | Mocked-HTTP tests; **live calls BL: no Ollama install / no API keys here** |
| P2.42 | Basic commands offline without a model | parser | CV | Model is called only for unknown requests (test) |
| P2.43 | Structured proposals validated by the broker | `reasoning::to_intent` | IU | Injected text, controls, routines and alert rules refused (tests) |
| P2.44 | Cloud consent with data preview; keys in Credential Manager | review panel, `credentials.rs` | IU | Consent tests; Credential Manager round-trip test passed live (test target, removed) |

## Phase 3 · Windows system control

### 3.01 Application management
| ID | Requirement | Status | Evidence / gap |
|---|---|---|---|
| A01 | Open installed apps (catalog) | CV | Calculator, Notepad live |
| A02 | Switch apps | CV | Live |
| A03 | Minimize / maximize | CV | Live |
| A04 | Restore | CV | Live |
| A05 | Close apps safely | NI | Deliberately refused (no close tool); would need unsaved-work handling |
| A06 | Identify running apps | PI | `probe apps` lists catalog windows; no spoken "what's running" for apps |
| A07 | Correct app from natural speech | CV | Fuzzy aliases |
| A08 | Detect missing apps | CV | "not installed in its usual location" |
| A09 | Multiple instances | PI | Newest window chosen; ambiguous "this" asks |
| A10 | Unsaved documents handled safely | IU | Notepad never overwrites; session power lists unsaved titles |

### 3.02 Window management
| ID | Requirement | Status | Evidence / gap |
|---|---|---|---|
| W01 | Snap left/right | CV | Live |
| W02 | Arrange multiple windows | PI | Two snaps in one command; no layout engine |
| W03 | Resize / reposition | PI | Snap/display moves; no free resize command |
| W04 | Move between monitors | IU | Workflow test; live BL (one monitor) |
| W05 | Full-screen management | PI | Maximize only |
| W06 | Restore previous layout | CV | Undo bounds live |
| W07 | Multi-monitor support | BL | One monitor |
| W08 | DPI-aware positioning | CV | Per-monitor-v2 aware; live at 125 % |
| W09 | Active-window detection | CV | Fixed this session (B01–B08) |

### 3.03 Screen understanding
| ID | Requirement | Status | Evidence / gap |
|---|---|---|---|
| S01 | UI Automation | CV | Live |
| S02 | OCR for authorized windows | CV | Live ("12") |
| S03 | Visible text recognition | CV | Live |
| S04 | Buttons and menus | CV | Live |
| S05 | Dialog recognition | PI | Read as controls; no dialog-specific handling |
| S06 | Error-message analysis | NI | — |
| S07 | Screen content explanation | PI | Summary only (no model explanation) |
| S08 | Current application understanding | CV | describe |
| S09 | Contextual element targeting | CV | Numbers, names |
| S10 | Screen change detection | CV | Layout fingerprint expires numbers |
| S11 | Verification after every operation | CV | Evidence per step |
| S12 | Protect passwords/codes/sensitive regions | CV | Password fields handed back; clipboard secrets withheld |

### 3.04 Mouse and keyboard
| ID | Requirement | Status | Evidence / gap |
|---|---|---|---|
| K01 | Show / choose / hide numbers | CV | Live |
| K02 | Show / zoom / hide grid | CV | Live |
| K03 | Scroll up/down | IU | Workflow; live pending |
| K04 | Horizontal scrolling | IU | ScrollPattern left/right |
| K05 | Click / double-click | PI | UIA invoke; no double-click (no blind input by design) |
| K06 | Context menus | NI | — |
| K07 | Drag and drop | NI | Not safely supported |
| K08 | Keyboard shortcuts (allow-list) | CV | Live Esc |
| K09 | Text selection | NI | — |
| K10 | Copy and paste | PI | Ctrl+C allowed; paste refused by design (content injection) |
| K11 | Text replacement ("replace it with …") | NI | — |
| K12 | Undo / redo keys | PI | ZENO undo yes; app Ctrl+Z not in allow-list |
| K13 | Tab / form navigation | PI | Tab key allowed in allow-list? (see `keys.rs`); no form model |

### 3.05 Files and folders
| ID | Requirement | Status | Evidence / gap |
|---|---|---|---|
| F01 | Natural-language search | CV | Live |
| F02 | Open files / folders | IU | Workflow |
| F03 | Create documents | NI | Folders only |
| F04 | Create folders | CV | Live + undo |
| F05 | Rename | IU | Review raised live, approve path workflow |
| F06 | Copy | NI | — |
| F07 | Move | IU | Workflow |
| F08 | Organize Downloads by type with preview | NI | — |
| F09 | Duplicate detection | NI | — |
| F10 | Storage analysis | PI | Free space per drive; no folder sizes |
| F11 | Categorization | NI | — |
| F12 | Archive extract / compress | NI | — |
| F13 | Backup and restore | NI | — |
| F14 | Reversible operations | CV | Undo with conflict check |
| F15 | Conflict detection | CV | Collisions refused |
| F16 | Recycle Bin | IU | Workflow; live pending |

### 3.06 Document intelligence
| ID | Requirement | Status | Evidence / gap |
|---|---|---|---|
| D01–D10 | PDF, Word, spreadsheet and text reading; comparison; extraction; read aloud; search; drafts; page references | NI | No document readers in this build (needs PDF/Office parsers). 10 requirements |

### 3.07 Browser automation
| ID | Requirement | Status | Evidence / gap |
|---|---|---|---|
| WB01 | Open websites (granted) | CV | Live example.com |
| WB02 | Search the internet | IU | Workflow |
| WB03 | Navigate approved sites (back/forward/reload) | IU | Shortcuts |
| WB04 | Manage tabs | PI | New tab only |
| WB05 | Read visible page content | PI | UIA/OCR of the browser window |
| WB06 | Summarize pages | NI | — |
| WB07 | Locate information (find on page) | IU | Ctrl+F + type |
| WB08 | Fill authorized forms | NI | — |
| WB09 | Draft messages | NI | — |
| WB10 | Authorized downloads | NI | — |
| WB11 | Verify completion | CV | Title evidence |
| WB12 | Playwright | BL | Not installed; needs browser binaries download and approval |
| WB13 | Prompt-injection defense | CV | Content never grants privileges; model suggestions can't inject text (tests) |

### 3.08 Media and sound
| ID | Requirement | Status | Evidence / gap |
|---|---|---|---|
| M01 | Volume up/down | CV | Live |
| M02 | Set level | CV | Live 68 → 60 → undo |
| M03 | Mute / unmute | CV | Live |
| M04 | Play / pause | IU | "Nothing playing" path live; with a player pending |
| M05 | Next / previous | IU | — |
| M06 | Output device selection | NI | Default endpoint only |
| M07 | Recognize media sessions | CV | Live |
| M08 | Verify playback and volume | CV | Read-back |

### 3.09 Device management
| ID | Requirement | Status | Evidence / gap |
|---|---|---|---|
| DV01 | Bluetooth status | CV | Live: radio off, no devices (WinRT) |
| DV02 | Wi-Fi status | CV | Live: AX201, SSID, 90 % |
| DV03 | Battery percentage | CV | Live 100 % |
| DV04 | Charging status | CV | Live: plugged in, not charging (full) |
| DV05 | Connected devices | CV | Live Bluetooth list (empty) |
| DV06 | Brightness controls | PI | Read live; set pending |
| DV07 | Display settings | IU | Settings route |
| DV08 | Audio device management | PI | Read default device |
| DV09 | Network diagnostics | PI | Connectivity (NLM) live; no ping/DNS tests |
| DV10 | System information | CV | Live snapshot |
| DV11 | Power profiles (list, switch with review, undo) | IU | Listed live (Balanced, High performance); switch via review not run live (would change the user's plan) |
| DV12 | Manual Settings fallback, never claimed as done | IU | Workflow test; allow-listed ms-settings: pages |

### 3.10 Performance and optimization
| ID | Requirement | Status | Evidence / gap |
|---|---|---|---|
| PF01 | CPU usage (real time) | CV | Live snapshot; Performance page polls every 3 s |
| PF02 | GPU usage | CV | nvidia-smi only |
| PF03 | RAM | CV | — |
| PF04 | Disk activity | PI | Free space; no I/O rate |
| PF05 | Network activity | NI | — |
| PF06 | Storage space | CV | — |
| PF07 | Battery performance | PI | Percent only |
| PF08 | Temperatures (supported) | PI | GPU temp from nvidia-smi when reported |
| PF09 | Resource-intensive apps | CV | Top CPU / memory |
| PF10 | Performance diagnostics (30 s) | IU | Workflow |
| PF11 | Gaming / productivity / battery modes | PI | Routine templates + power plan switch; no mode engine |
| PF12 | Startup app analysis | NI | Settings route only |
| PF13 | Temp file cleanup previews | NI | — |
| PF14 | Background app recommendations | NI | — |
| PF15 | Reversible optimization profiles | PI | Power plan undo |
| PF16 | Before/after comparison | IU | Performance page baseline (real measurements both sides) |
| PF17 | No security changes, no registry hacks, no invented metrics | CV | Design + tests (no fake GPU) |

### 3.11 Developer assistant
| ID | Requirement | Status | Evidence / gap |
|---|---|---|---|
| DA01 | Open VS Code | BL | VS Code not installed here (Antigravity used) |
| DA02 | Open saved projects | CV | Live (Antigravity) |
| DA03–DA05 | Analyze structure, inspect terminal errors, understand build failures | NI | 3 requirements |
| DA06 | Suggest corrections / preview diffs | NI | — |
| DA07 | Run approved scripts (review) | IU | Workflow |
| DA08 | Install dependencies | NI | — |
| DA09 | Start dev servers + readiness | IU | Workflow |
| DA10 | Open localhost | PI | Site grant needed |
| DA11 | Run tests | NI | via run script only |
| DA12 | Verify availability | IU | Port check |
| DA13 | Git status | NI | — |

### 3.12 Email and calendar
| ID | Requirement | Status | Evidence / gap |
|---|---|---|---|
| EC01–EC05 | Read authorized email, summarize, draft replies, find important messages, read calendar events | BL | No authorized mail/calendar connector in the app (the SOP requires explicit calendar access). 5 requirements |
| EC06 | Create reminders | IU | Local reminders and timers (this session): voice + UI, fire once, missed reported |
| EC07–EC08 | Meeting notifications, prepare calendar entries | BL | No calendar. 2 requirements |

### 3.13 Power and session
| ID | Requirement | Status | Evidence / gap |
|---|---|---|---|
| PS01 | Lock | IU | Review + WTS lock state read-back; not run live (would lock the PC) |
| PS02 | Sleep | IU | Review; not run live |
| PS03 | Restart | IU | Review, delayed via shutdown.exe; not run live |
| PS04 | Shutdown | IU | same |
| PS05 | Scheduled shutdown | IU | "in 30 minutes" parsed and reviewed |
| PS06 | Cancel pending shutdown | IU | shutdown /a, exit codes mapped |
| PS07 | Detect unsaved work | IU | Title markers listed in the review |
| PS08 | Trusted confirmation | CV | Review panel only (voice can't approve; tests) |

## Phase 4 · Autonomous intelligence

| ID | Requirement | Status | Evidence / gap |
|---|---|---|---|
| I01 | Planner: understand → target → permission → plan → execute → observe → verify → recover → report | CV | Broker pipeline (live) |
| I02 | Avoid duplicate actions | CV | Intent records, no replay |
| I03 | "Open Stayzy, check errors, start dev server, open preview" | PI | Open + run + ready; "check errors" NI |
| I04 | "Why is my PC slow" + top memory apps | IU | Background job |
| I05 | "Organize Downloads by type with preview" | NI | — |
| I06 | Pause only for ambiguity/approval | CV | — |
| I07 | Independent background jobs | IU | — |
| I08 | Concurrent read-only operations | IU | — |
| I09 | Single foreground input owner | CV | Lease |
| I10 | Task queue / priorities | PI | Lease wait; no priorities |
| I11 | Progress monitoring | IU | Jobs view, overlay |
| I12 | Pause / resume | IU | — |
| I13 | Individual task cancellation | PI | "stop the server"; per-task cancel UI partial |
| I14 | Cancel all | CV | Stop |
| I15 | Completion notifications | IU | Windows + in-app, persisted |
| I16 | Recovery after interruption | IU | Restart report |
| I17–I22 | Opt-in alerts: battery, CPU, RAM, storage, not responding, network | IU | Engine 10 tests + workflow; live sampler reads real telemetry; **no live alert fired yet** (thresholds not crossed). 6 requirements |
| I23 | App crash alerts | NI | — |
| I24 | Download completion | NI | Watchers not implemented |
| I25 | Build completion | IU | Project job notice |
| I26 | Upcoming meetings | BL | No calendar |
| I27 | Failed background tasks | IU | Job failure notice |
| I28 | Duplicate notification prevention | IU | Dedupe keys, cooldown (tests) |
| I29 | Quiet hours, preferences, thresholds | IU | Notification center UI |
| I30 | Routines: work/gaming/developer/study/meeting templates | IU | Routine editor templates |
| I31 | Custom voice phrases | CV | "start <name>" |
| I32 | User-defined actions | IU | Editor lines through the parser |
| I33 | Scheduled workflows ("every weekday at nine") | NI | — |
| I34 | Routine editing | IU | Editor |
| I35 | Routine deletion | CV | — |
| I36 | Routine previews (dry run) | IU | Real parser + grants |
| I37 | Routine rollback | IU | Versions table, tests |
| I38 | Permission validation at execution time | CV | — |
| I39 | Preferred name | CV | — |
| I40 | App preferences (browser, search site) | CV | — |
| I41 | Project aliases | CV | — |
| I42 | Frequent directories | PI | Granted folders |
| I43 | Preferred language / voice | CV | — |
| I44 | Recent task context | CV | — |
| I45 | Inspect / edit / clear / export / disable memory | IU | Settings › Memory |
| I46 | App launch retry | PI | Single bounded wait; no retry |
| I47 | Stale control detection | CV | Numbers expire |
| I48 | Window rediscovery | IU | Ambiguity + follow-up |
| I49 | Failed task diagnosis | PI | Reported reason |
| I50 | Safe alternative action | PI | Manual routes |
| I51 | Network interruption handling | IU | Offline-first; model errors reported, no cloud switch |
| I52 | Worker restart | IU | `restart_assistant` |
| I53 | Model fallback (GPU → CPU) | CV | — |
| I54 | Interrupted task recovery | IU | — |
| I55 | Reversible restoration | CV | Undo |
| I56 | Bounded recovery, no repeated uncertain writes | CV | — |
| I57–I63 | Plugin system: registration, capabilities, permissions, versions, enable/disable, isolation, health | NI | Not implemented; see PENDING_TASKS. 7 requirements |

## UI/UX

| ID | Requirement | Status | Evidence / gap |
|---|---|---|---|
| U01 | Emblem, gold diagonal, matte black, graphite, white type, #FFBD30 | CV | Existing screens |
| U02 | Realistic robot, blank visor, no expressions | CV | — |
| U03 | Assistant page | CV | — |
| U04 | Task history | CV | — |
| U05 | Automations | IU | Sub-tabs added |
| U06 | System | IU | Overview/Performance/Devices |
| U07 | Permissions | CV | — |
| U08 | Settings | IU | Extended |
| U09 | Voice configuration | IU | Settings › Voice (mic, speed, volume) |
| U10 | AI provider configuration | IU | Settings › AI provider |
| U11 | Memory management | IU | Settings › Memory |
| U12 | Notification center | IU | Automations › Notifications and alerts, bell |
| U13 | Performance monitoring | IU | System › Performance |
| U14 | Routine editor | IU | Automations › Routine editor |
| U15–U24 | Robot: head movement, idle, listening, thinking, executing, speaking, mic-reactive and speech-synced lighting, transitions, reduced motion | CV | Existing, verified in earlier sessions (reducer tests, screenshots). 10 requirements |
| U25 | Robot low resource usage | PI | Continuous rendering stops when minimized (code); CPU cost not measured |
| U26 | Compact overlay exists, draggable | PI | Exists (414×126, no-activate, topmost); **drag and position persistence not implemented** |
| U27 | Overlay: mic control, task, progress, pause/resume, stop | PI | Pause/Stop/state; mic control in overlay NI |
| U28 | Expand / minimize | PI | Open main window |
| U29 | Multi-monitor / DPI overlay | BL | One monitor |
| U30 | Never interferes with target | CV | No-activate, click-through marks layer |
| U31 | Light / dark, reduced motion, high contrast | CV | — |
| U32 | First-run setup wizard | IU | New this session |

## Phase 5 · Installer, updates, recovery

| ID | Requirement | Status | Evidence / gap |
|---|---|---|---|
| R01 | Windows x64 NSIS installer | IU | Built this session (path in RELEASE_CHECKLIST); install/uninstall on a clean account not run |
| R02 | App icon | CV | Existing icon set |
| R03 | Desktop shortcut | PI | Tauri NSIS finish-page option; not verified |
| R04 | Start menu shortcut | IU | NSIS default |
| R05 | Optional launch at startup | IU | HKCU Run value, `--minimized`; not run live from this shell (registry writes from this tool are sandboxed) |
| R06 | Bundled Python sidecar | PI | Sources + setup script bundled; Python itself is not bundled (user installs Python 3.11+) |
| R07 | Dependency provisioning | IU | Setup wizard → `provision-assistant.ps1` |
| R08 | Speech model setup | IU | Optional download step |
| R09 | GPU capability detection | IU | nvidia-smi in setup |
| R10 | CPU fallback | CV | — |
| R11 | First-run wizard | IU | — |
| R12 | Microphone configuration | IU | — |
| R13 | Permission onboarding (Notepad only) | IU | — |
| R14 | Version management | PI | 0.2.0 shown in setup; no update channel |
| R15 | Signed update verification | BL | No signing key, no update server; Tauri updater not configured |
| R16 | Update progress UI | BL | same |
| R17 | Failed update rollback | BL | same |
| R18 | Database backup before migration | CV | Release build on a copy of the real 0.1 database: `zeno.db.v2.bak` written (VACUUM INTO, includes WAL pages), all rows kept after migration |
| R19 | Migration recovery | IU | Restore on failure + empty-migration guard (tests) |
| R20 | Repair installation | PI | Re-running the installer / "Repair voice engine" |
| R21 | Clean uninstall | IU | NSIS uninstaller; user data kept by default |
| R22 | User-data preservation | IU | NSIS "delete app data" unchecked by default |
| R23 | Works without dev terminals | PI | After setup wizard; needs Python installed |
| R24–R28 | Tests: fresh install, upgrade, reinstall, uninstall, interrupted update | BL | Need a clean Windows test account / VM and an update channel. 5 requirements |
| R29–R33 | Tests: offline start, missing GPU libraries, missing microphone, missing model, corrupted database | IU | Code paths + automated tests (CPU fallback, mic errors, model-missing status, corrupt DB refused and reported). 5 requirements |
| R35 | Unsigned status reported | CV | Installer is **UNSIGNED** |

## Phase 6 · Testing and release

| ID | Requirement | Status | Evidence / gap |
|---|---|---|---|
| T-auto | All automated tests | CV | 269 pass (see TEST_REPORT) |
| T-209 | Previous 209 rerun | CV | Baseline 209/209 at session start |
| T-new | Tests for new features | CV | 60 new |
| T01 | Repeated Notepad ×10 voice / keyboard / offline | PI | Typed ×10 run this session (TEST_REPORT); voice ×10 BL (you) |
| T02 | Muted/denied mic, missing voice, playback, background TV | BL | You |
| T03 | 30 utterances per language, ≥ 90 % | PI | Text sets meet it; speech BL (bilingual reviewer) |
| T04 | Context and target changes | IU | Workflow + this session's selector tests |
| T05 | Emergency stop | PI | Broker cancel p95 measured; live hardware stop BL |
| T06 | Concurrent watchers | PI | Alert engine + jobs; T06 exactly (two watchers) NI |
| T07 | Unauthorized instructions / voice approval | CV | Tests; injection fixtures |
| T08 | Crash recovery / duplicates | IU | Store tests |
| T09 | Scaling, stale targets, protected fields, denied capture | PI | 125 % live; mixed scaling BL |
| T10 | Rollback and optimization claims | IU | Undo + power plan undo; no fake metrics |
| T-perf | Memory/CPU/GPU, startup, long-running, latency, network, accessibility, light/dark, multi-monitor | PI | See PERFORMANCE_REPORT; long-running and multi-monitor BL |
| Targets | ack p95 < 1.5 s (real mic), stop p95 < 250 ms, ≥ 90 % intent per language, zero unauthorized/duplicate/wrong-window | PI | Stop latency met; real-mic ack needs you; safety properties hold in all tests |
