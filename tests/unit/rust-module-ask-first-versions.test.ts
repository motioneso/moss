import { readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";

import { describe, expect, it } from "vitest";

// Installed copies take new help text only from a package with a higher version.
// Each value is the version that shipped before the text named the ask-first switches.
const SHIPPED_WITH_OLD_WORDING: Record<string, string> = {
  backtrack: "0.1.1",
  finance: "0.6.2",
  meals: "0.3.1",
  memory: "0.1.2",
  notes: "0.1.26",
  sports: "0.1.1",
  tasks: "0.1.11"
};

const manifest = (id: string) =>
  readFileSync(resolve(__dirname, "../../modules", id, "moss.module.json"), "utf8");

const newer = (a: string, b: string) => a.localeCompare(b, undefined, { numeric: true }) > 0;

describe("module help about asking before a delete", () => {
  it.each(Object.entries(SHIPPED_WITH_OLD_WORDING))(
    "%s reaches installed copies",
    (id, shipped) => {
      expect(manifest(id)).toContain("Ask before deleting");
      expect(newer(JSON.parse(manifest(id)).version, shipped)).toBe(true);
    }
  );

  it("never promises that Moss always asks", () => {
    for (const id of readdirSync(resolve(__dirname, "../../modules"))) {
      expect(manifest(id), id).not.toMatch(/(delet|forget|remov)[^."]*always asks? first/i);
      expect(manifest(id), id).not.toMatch(/always asks? first[^."]*(delet|forget|remov)/i);
    }
  });
});
