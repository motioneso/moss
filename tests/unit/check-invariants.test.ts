import { describe, expect, it } from "vitest";

import { checkInvariants, scanCompose, scanSource } from "../../scripts/check-invariants.js";

const rules = (path: string, text: string) => scanSource(path, text).map((v) => v.rule);

describe("check-invariants", () => {
  it.each([
    'import { readFile } from "node:fs/promises";',
    'import fs from "fs";',
    'const fs = await import("node:fs");'
  ])("flags direct file access in a module: %s", (line) => {
    expect(rules("packages/notes/src/new-export.ts", line)).toEqual(["vault-fs"]);
  });

  it("flags file access in an app, and ignores a type-only import", () => {
    expect(rules("apps/api/src/new.ts", 'import { rm } from "node:fs/promises";')).toEqual([
      "vault-fs"
    ]);
    expect(rules("packages/notes/src/x.ts", 'import type { Stats } from "node:fs";')).toEqual([]);
  });

  it("leaves the vault package and allowlisted files alone", () => {
    const line = 'import { readFile } from "node:fs/promises";';
    expect(rules("packages/vault/src/new.ts", line)).toEqual([]);
    expect(rules("packages/notes/src/jobs.ts", line)).toEqual([]);
  });

  it("flags a job sent around sendJob, but not a comment about it", () => {
    expect(rules("packages/notes/src/x.ts", 'await boss.send("q", { body });')).toEqual([
      "raw-job-send"
    ]);
    expect(rules("packages/notes/src/x.ts", "// never call boss.send() here")).toEqual([]);
  });

  it.each([
    "boss\n  .send(q, { body })",
    "boss.sendAfter(q, { body })",
    "boss.schedule(q, c, data)"
  ])("flags every way of queueing without the check: %s", (text) => {
    expect(rules("packages/notes/src/x.ts", text)).toEqual(["raw-job-send"]);
  });

  it("accepts a schedule whose file checks its payload", () => {
    const text = "assertMetadataOnlyPayload(data);\nawait boss.schedule(q, cron, data);";
    expect(rules("packages/notes/src/x.ts", text)).toEqual([]);
  });

  it("flags a plain Postgres image and accepts pgvector", () => {
    expect(scanCompose("infra/c.yml", "    image: postgres:17")).toHaveLength(1);
    expect(scanCompose("infra/c.yml", "    image: ${PG_IMAGE:-postgres:17}")).toHaveLength(1);
    expect(scanCompose("infra/c.yml", "    image: pgvector/pgvector:pg17")).toEqual([]);
  });

  it("holds on the current tree", async () => {
    expect(await checkInvariants(process.cwd())).toEqual([]);
  });
});
