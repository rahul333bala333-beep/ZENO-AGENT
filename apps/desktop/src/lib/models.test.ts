import { expect, it } from "vitest";
import { modelName } from "./models";

it("shows readable model names", () => {
  expect(modelName("hf.co/MaziyarPanahi/gemma-3-4b-it-GGUF:Q4_K_M")).toBe("Gemma 3 4B");
  expect(modelName("qwen2.5:3b")).toBe("qwen2.5:3b");
});
