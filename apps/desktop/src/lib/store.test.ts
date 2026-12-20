import { describe, expect, it } from "vitest";
import { initialState, isBusy, onDevice, reduce, statusLabel, type UiState } from "./store";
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
});
