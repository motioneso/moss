import { readFileSync } from "node:fs";

import { describe, expect, it } from "vitest";

import { NOTES, REQUIREMENTS, preflight } from "../../scripts/gate-preflight.mjs";

const gates = Object.keys(
  (JSON.parse(readFileSync("package.json", "utf8")) as { scripts: Record<string, string> }).scripts
);

describe("gate-preflight", () => {
  it("refuses a gate whose environment is missing, and says how to fix it", () => {
    const { missing } = preflight("test:rust-connectors-live", {});
    expect(missing).toEqual([
      { name: "RUSTUP_HOME", fix: expect.stringContaining("export RUSTUP_HOME=") }
    ]);
    expect(preflight("test:rust-connectors-live", { RUSTUP_HOME: "/r" }).missing).toEqual([]);
  });

  it("names a missing install", () => {
    expect(preflight("lint", {}, "/nonexistent").missing.map(({ name }) => name)).toEqual([
      "node_modules"
    ]);
  });

  it("stays quiet for a gate it has nothing to say about", () => {
    expect(preflight("verify:foundation", {})).toEqual({ missing: [], notes: [] });
  });

  it.each([...REQUIREMENTS, ...NOTES].map(({ gates: pattern }) => pattern))(
    "every pattern matches a real gate: %s",
    (pattern) => {
      expect(gates.some((gate) => pattern.test(gate))).toBe(true);
    }
  );
});
