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
| `bin/zeno-cli.rs` | interactive desktop harness (parse, run, t01, inspect, stop-latency) |

## Threads and stop

Commands run on Tauri's blocking pool. `stop_all` is one atomic epoch increment plus per-task flags. Adapters poll the token at every wait and immediately before the write, so no new step starts after a stop. Committed effects are reported, never reversed. If the global stop shortcut can't be registered, automation is disabled.
