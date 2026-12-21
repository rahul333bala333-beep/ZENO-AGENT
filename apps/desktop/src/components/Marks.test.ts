import { describe, expect, it } from "vitest";
import { toCss } from "./Marks";

describe("numbers layer geometry", () => {
  it("maps physical screen pixels into the layer at 125 % scaling", () => {
    const win = { left: 0, top: -9, right: 1920, bottom: 1080 };
    const seven = { left: 100, top: 591, right: 300, bottom: 691 };
    expect(toCss(seven, win, 1.25)).toEqual({ left: 80, top: 480, width: 160, height: 80 });
    expect(toCss(win, win, 1)).toEqual({ left: 0, top: 0, width: 1920, height: 1089 });
  });
});
