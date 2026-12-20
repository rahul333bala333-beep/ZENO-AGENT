import { describe, expect, it } from "vitest";
import { initialState, isBusy, onDevice, reduce, robotState, statusLabel, type UiState } from "./store";
import type { BrokerEvent } from "@zeno/contracts";

const T = "task_0123456789abcdef0123456789abcdef";
const ev = (s: UiState, event: BrokerEvent, now = 1000) => reduce(s, { type: "broker", event, now });

describe("ui reducer", () => {
  it("idle by default and never claims the mic", () => {
    expect(statusLabel(initialState, 0)).toBe("Idle");
    expect(onDevice("Idle")).toBe(false);
  });

  it("follows the broker task lifecycle and shows Verified only from the broker", () => {
    let s = ev(initialState, { type: "task_state", task_id: T, state: "executing", label: "Acting", revision: 1 });
    expect(statusLabel(s, 1000)).toBe("Acting");
    expect(isBusy(s)).toBe(true);
    s = ev(s, { type: "task_state", task_id: T, state: "succeeded", label: "Verified", revision: 1 }, 2000);
    expect(statusLabel(s, 2500)).toBe("Verified");
    expect(statusLabel(s, 2000 + 9000)).toBe("Idle");
    expect(isBusy(s)).toBe(false);
  });

  it("listening overrides and paused is shown while a task waits", () => {
    let s = reduce(initialState, { type: "mic", mic: "listening" });
    expect(statusLabel(s, 0)).toBe("Listening");
    expect(onDevice("Listening")).toBe(true);
    s = reduce(s, { type: "mic", mic: "off" });
    s = ev(s, { type: "task_state", task_id: T, state: "executing", label: "Acting", revision: 1 });
    s = ev(s, { type: "paused", paused: true });
    expect(statusLabel(s, 1000)).toBe("Paused");
  });

  it("stop closes listening and records committed work", () => {
    let s = reduce(initialState, { type: "mic", mic: "listening" });
    s = ev(s, { type: "stopped", cancelled_tasks: 1, approvals_invalidated: 0, broker_cancel_us: 12, committed: ["opened a new Notepad window"] });
    expect(s.mic).toBe("off");
    expect(s.lastStop?.committed).toEqual(["opened a new Notepad window"]);
  });

  it("forget clears conversation memory", () => {
    let s = reduce(initialState, { type: "user", text: "hi", source: "typed", now: 1 });
    expect(s.log.length).toBe(1);
    s = reduce(s, { type: "forget" });
    expect(s.log.length).toBe(0);
  });

  it("ignores step events for other tasks", () => {
    let s = ev(initialState, { type: "task_state", task_id: T, state: "executing", label: "Acting", revision: 1 });
    s = ev(s, {
      type: "step",
      task_id: "task_ffffffffffffffffffffffffffffffff",
      ordinal: 1,
      tool: "notepad.open_new_document",
      result: { schema_version: "1.0.0", task_id: T, step_id: "s", operation_id: "o", status: "verified", observation: "", error_code: null, timestamp: "" },
    });
    expect(Object.keys(s.task!.steps)).toHaveLength(0);
  });

  it("tracks a trusted review until it closes, and Stop clears it", () => {
    let s = ev(initialState, { type: "review", review_id: "rev_1", task_id: T, title: "Rename?", details: ["a -> b"], expires_in_s: 60 }, 1000);
    expect(s.review?.expiresAt).toBe(61000);
    s = ev(s, { type: "review_closed", review_id: "rev_other", approved: false });
    expect(s.review).not.toBeNull();
    s = ev(s, { type: "review_closed", review_id: "rev_1", approved: true });
    expect(s.review).toBeNull();
    s = ev(s, { type: "review", review_id: "rev_2", task_id: T, title: "Delete?", details: [], expires_in_s: 60 });
    s = ev(s, { type: "stopped", cancelled_tasks: 1, approvals_invalidated: 1, broker_cancel_us: 1, committed: [] });
    expect(s.review).toBeNull();
  });

  it("shows one notice per event and groups repeats", () => {
    const n = { type: "notify", title: "Server ready", body: "x is ready", job_id: "j", rule: "r", measured_at: "" } as const;
    let s = ev(initialState, n, 1000);
    s = ev(s, n, 2000);
    expect(s.notices).toHaveLength(1);
    s = reduce(s, { type: "dismiss_notice", id: s.notices[0].id });
    expect(s.notices).toHaveLength(0);
  });

  it("robot states follow the real pipeline", () => {
    expect(robotState(initialState)).toBe("idle");
    let s = reduce(initialState, { type: "mic", mic: "listening" });
    expect(robotState(s)).toBe("listening");
    s = reduce(s, { type: "mic", mic: "off" });
    s = ev(s, { type: "task_state", task_id: T, state: "planning", label: "Planning", revision: 1 });
    expect(robotState(s)).toBe("thinking");
    s = ev(s, { type: "task_state", task_id: T, state: "executing", label: "Acting", revision: 1 });
    expect(robotState(s)).toBe("executing");
    s = reduce(s, { type: "speaking", speaking: true });
    expect(robotState(s)).toBe("speaking");
  });
});
