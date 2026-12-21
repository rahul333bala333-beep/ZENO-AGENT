# Architecture

```
 ┌──────────── apps/desktop (Tauri 2) ────────────────────────────────────┐
 │  React UI (TS, Tailwind, shadcn-style)                                 │
 │   Assistant · Task history · Automations · System · Permissions        │
 │   mic capture (push-to-talk) ──WAV──┐       Esc / Stop / Pause         │
 │                     invoke()/events │                                  │
 │  src-tauri (Rust)                   ▼                                  │
 │   commands · tray · global stop shortcut · sidecar pipe ───────────────┼──► workers/assistant (Python)
 │                     │                                                  │      Faster-Whisper (local)
 │   broker crate ◄────┘                                                  │      optional planner (proposals only)
 │    parser → registry → policy → target registry → lease/cancel →       │
 │    adapters (UIA Notepad, Win32 window) → evidence → SQLite store      │
 └────────────────────────────────────────────────────────────────────────┘
```

## Flow: Listen → Resolve → Authorize → Act → Verify

1. **Listen.** Typed text or a WAV clip. Audio goes to the sidecar over a private pipe and the clip is deleted right after transcription. The reserved stop phrase is checked on the transcript before any planning.
2. **Resolve.** The deterministic parser (v1.0.0) produces an `Intent`. An optional model planner may only produce an intent of the same closed shape. It cannot name tools, targets, approvals or shell text.
3. **Authorize.** The broker builds `Proposal`s itself, validates each against the registry (unknown tools and fields fail closed) and decides with the policy (grant, risk class, confidence).
4. **Act.** One foreground lease. Before every dispatch the broker rechecks cancellation, the automation-enabled flag, plan revision, deadline, grant, target liveness (session, pid + process start time, window, editor, document runtime id) and that the target is not ZENO itself. Each write persists an operation intent record first.
5. **Verify.** The result comes from reading the target back. "Verified" appears only on matching evidence. A write whose read-back fails is `unverified` and is never retried blindly.

## Key modules (broker crate)

| Module | Responsibility |
|---|---|
| `contracts.rs` | Rust mirror of `packages/contracts/schemas` (`deny_unknown_fields`) |
| `parser.rs` | versioned deterministic grammar (EN + experimental TA-EN) |
| `registry.rs` | tool specs: args, resolver, risk, scope, timeout, effects, evidence, rollback |
| `policy.rs` | grants, decisions, approval book (bound, expiring, single use, trusted channel only) |
| `targets.rs` | broker-minted target references; 2-minute follow-up window |
| `cancel.rs` | global stop epoch, cancel tokens, single foreground lease |
| `task.rs` | 14-state machine, user-facing status words |
| `store.rs` | SQLite: migrations up/down, FKs, transactional transitions, intent records, restart recovery, retention |
| `adapters/` | trait interfaces + real Windows adapters (`uia.rs`, `windows_notepad.rs`, `windows_window.rs`) |
| `broker.rs` | orchestration and events |
| `winselect.rs` | which window "this" means: exclusion reasons, last-foreground memory, ambiguity (0.2.0) |
| `proactive.rs` | opt-in alert rules: thresholds, consecutive readings, re-arm, cooldown, dedupe, quiet hours (0.2.0) |
| `reminders.rs` | reminder/timer phrases → local due times, duplicate guard (0.2.0) |
| `reasoning.rs` | optional model fallback: a model may only suggest one ZENO command, re-parsed and checked (0.2.0) |
| `desktop_exec/assist.rs` | devices, power plans, session power, Settings routes, reminders, alerts, briefing, background ticker (0.2.0) |
| `desktop_exec/model.rs` | consent preview for cloud providers, model suggestion → intent (0.2.0) |
| `adapters/win_devices.rs` | Native Wifi, WinRT radios/Bluetooth, Network List Manager, power schemes, LockWorkStation, SetSuspendState, shutdown.exe (0.2.0) |
| `bin/zeno-cli.rs` | interactive desktop harness (parse, run, session, t01, inspect, windows, probe, stop-latency, stop-inflight) |

## Threads and stop

Commands run on Tauri's blocking pool. `stop_all` is one atomic epoch increment plus per-task flags. Adapters poll the token at every wait and immediately before the write, so no new step starts after a stop. Committed effects are reported, never reversed. If the global stop shortcut can't be registered, automation is disabled.


## 0.2.0 additions

```
 desktop shell (src-tauri)                       broker crate
  credentials.rs ── Windows Credential Manager    reasoning.rs ── validate model suggestion
  setup.rs ── Python/GPU/model detection,         desktop_exec/model.rs ── consent review → planner
              provisioning, HKCU Run              desktop_exec/assist.rs ── devices, power, reminders,
  sidecar_planner() ── key per call → pipe                                  alerts, briefing, ticker
        │                                         proactive.rs / reminders.rs / winselect.rs
        ▼
 workers/assistant planner.py: Ollama (localhost only), Claude, OpenAI, Gemini via stdlib HTTP,
 strict JSON {command, clarification, confidence}
```

* **Model fallback.** Only when the deterministic parser returns *unknown* and a provider is chosen. Cloud: a trusted review shows the exact text first (unless "always allow"). The suggestion is parsed by the same parser (`parser::parse`), literal text must appear in the user's words, and the resulting intent goes through `handle_intent` like any command. Keys are read from Credential Manager per call and sent over the private pipe; never stored, logged or exported.
* **Background ticker.** `Broker::start_proactive` (only with a database file) runs every 2 s: fires due reminders once (settled in SQLite before notifying), marks long-overdue ones missed, and samples telemetry at the alert interval only when a rule is on. Notices are stored in `notifications` and emitted; they never act.
* **"This" window.** `DesktopAdapter::this_window` → foreground if eligible, else the remembered last foreground (hwnd + pid + process start), else Z order with ambiguity rules. Policy then refuses unapproved apps by name.
* **Installed speech engine.** The installer ships `assistant/` sources and `scripts/provision-assistant.ps1`; the setup wizard runs it into `%LOCALAPPDATA%\ZENO\engine\.venv`; `sidecar::locate` prefers that environment.
* **Database.** Migrations 3 (notifications, reminders) and 4 (routine versions). `Store::open` copies an existing database to `zeno.db.v<N>.bak` before migrating and restores it if the migration fails.
