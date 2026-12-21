import { describe, expect, it } from "vitest";
import { clear, ignoredCounts, recordIgnored, reportText } from "./latency";

describe("ignored segment counters (T02 false triggers)", () => {
  it("counts by reason only and resets", () => {
    clear();
    recordIgnored("no speech");
    recordIgnored("no speech");
    recordIgnored("too short");
    expect(ignoredCounts()).toEqual({ "no speech": 2, "too short": 1 });
    expect(reportText()).toContain("Ignored without acting: no speech 2, too short 1");
    clear();
    expect(ignoredCounts()).toEqual({});
    expect(reportText()).toContain("Ignored without acting: none");
  });
});
