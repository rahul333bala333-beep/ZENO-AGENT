import { describe, expect, it } from "vitest";
import { initialState, reduce as reducer } from "./store";
import { completeSentences, langOf } from "./speech";

describe("streamed conversation replies", () => {
  it("accumulates chunks for one turn and the final reply replaces them", () => {
    let s = reducer(initialState, { type: "broker", event: { type: "reply_chunk", turn_id: "t1", text: "Vanakkam! " }, now: 1 });
    s = reducer(s, { type: "broker", event: { type: "reply_chunk", turn_id: "t1", text: "Naan ready." }, now: 2 });
    expect(s.streaming).toEqual({ turnId: "t1", text: "Vanakkam! Naan ready." });
    // A new turn starts fresh.
    const s2 = reducer(s, { type: "broker", event: { type: "reply_chunk", turn_id: "t2", text: "Hi" }, now: 3 });
    expect(s2.streaming?.text).toBe("Hi");
    s = reducer(s, { type: "broker", event: { type: "reply", task_id: null, kind: "info", text: "Vanakkam! Naan ready." }, now: 4 });
    expect(s.streaming).toBeNull();
    expect(s.log.at(-1)?.text).toBe("Vanakkam! Naan ready.");
  });

  it("speaks only complete sentences while streaming", () => {
    expect(completeSentences("RAM is storage for running apps. Storage keeps")).toEqual({ done: "RAM is storage for running apps. ", rest: "Storage keeps" });
    expect(completeSentences("no end yet")).toEqual({ done: "", rest: "no end yet" });
    expect(completeSentences("இது சரி. மேலும்").done).toBe("இது சரி. ");
  });

  it("picks a Tamil voice for Tamil script", () => {
    expect(langOf("சரி, சோதிக்கிறேன்.")).toBe("ta");
    expect(langOf("Seri, check panren.")).toBe("en");
  });
});
