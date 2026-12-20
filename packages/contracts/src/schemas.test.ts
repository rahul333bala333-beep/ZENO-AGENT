import { describe, expect, it } from "vitest";
import Ajv2020 from "ajv/dist/2020.js";
import addFormats from "ajv-formats";
import { readFileSync, readdirSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const schemaDir = join(here, "..", "schemas");
const fixtureDir = join(here, "..", "..", "..", "tests", "contract", "fixtures");

function load(name: string) {
  return JSON.parse(readFileSync(join(schemaDir, name), "utf8"));
}

const ajv = new Ajv2020({ allErrors: true, strict: false });
addFormats(ajv);
const validators = {
  proposal: ajv.compile(load("proposal.schema.json")),
  "step-result": ajv.compile(load("step-result.schema.json")),
  intent: ajv.compile(load("intent.schema.json")),
  "sidecar-message": ajv.compile(load("sidecar-message.schema.json")),
};

describe("contract fixtures", () => {
  const files = readdirSync(fixtureDir).filter((f) => f.endsWith(".json"));
  it("has fixtures", () => expect(files.length).toBeGreaterThan(5));
  for (const f of files) {
    // <schema>.<valid|invalid>.<name>.json
    const [schema, verdict] = f.split(".");
    it(`${f} is ${verdict}`, () => {
      const v = validators[schema as keyof typeof validators];
      expect(v, `no validator for ${schema}`).toBeTruthy();
      const data = JSON.parse(readFileSync(join(fixtureDir, f), "utf8"));
      const ok = v(data);
      expect(ok, JSON.stringify(v.errors)).toBe(verdict === "valid");
    });
  }
});
