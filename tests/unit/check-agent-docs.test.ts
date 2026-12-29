import { describe, expect, it } from "vitest";

import { checkAgentDocs, scanAgentDoc } from "../../scripts/check-agent-docs.js";

const context = {
  scripts: new Set(["lint"]),
  skills: new Set(["verify-gate"]),
  pathExists: (path: string) => path === "scripts/run-gate.sh"
};
const scan = (text: string, path = "docs/x.md") => scanAgentDoc(path, text, context);

describe("check-agent-docs", () => {
  it("accepts a real script, path and skill", () => {
    expect(
      scan("Run `pnpm lint`, `scripts/run-gate.sh start` or the `verify-gate` skill.")
    ).toEqual([]);
  });

  it.each([
    ["`pnpm lnt`", "pnpm lnt"],
    ["`scripts/gone.sh`", "scripts/gone.sh"],
    ["the `start` skill", "start"]
  ])("flags a stale reference: %s", (text, named) => {
    expect(scan(text)).toEqual([expect.stringContaining(named)]);
  });

  it("ignores placeholders and pnpm's own commands", () => {
    expect(scan("`pnpm install` then `packages/<name>/sql/`")).toEqual([]);
  });

  it("fails an always-loaded file that outgrows its budget", () => {
    expect(scan("word ".repeat(2000), "CLAUDE.md")).toEqual([expect.stringContaining("budget")]);
  });

  it("holds on the current tree", () => {
    expect(checkAgentDocs(process.cwd())).toEqual([]);
  });
});
