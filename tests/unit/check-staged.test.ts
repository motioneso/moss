import { describe, expect, it } from "vitest";

import { findStagedProblems, parseAddedLines } from "../../scripts/check-staged.mjs";

const diff = (path: string, text: string) =>
  parseAddedLines(`+++ b/${path}\n@@ -0,0 +7 @@\n+${text}\n`);
const none = new Map();
const onMain = () => true;

describe("check-staged", () => {
  it.each([
    "/home/alex/Jarv1s",
    "/Users/Alex/x",
    "C:\\Users\\alex",
    "10.4.5.6",
    "http://192.168.7.9:5173",
    "ssh 100.99.1.2"
  ])("refuses a private value added to a public document: %s", (text) => {
    expect(findStagedProblems("", diff("docs/a.md", text), onMain)).toEqual([
      expect.stringContaining("docs/a.md:7")
    ]);
  });

  it.each([
    "~/Jarv1s",
    "/home/<user>/x",
    "192.0.2.1",
    "100.64.0.0/10",
    "100.64.0.9",
    "/Users/Shared",
    "10.0.0.0/8",
    "route /home/settings <!-- private-text-ok -->"
  ])("accepts: %s", (text) => {
    expect(findStagedProblems("", diff("docs/a.md", text), onMain)).toEqual([]);
  });

  it("leaves source files alone", () => {
    expect(findStagedProblems("", diff("a.ts", "192.168.7.9"), onMain)).toEqual([]);
  });

  it("refuses an edited or deleted migration that is already on main", () => {
    const path = "packages/tasks/sql/0001_tasks.sql";
    expect(findStagedProblems(`M\t${path}`, none, onMain)).toHaveLength(1);
    expect(findStagedProblems(`D\t${path}`, none, onMain)).toHaveLength(1);
  });

  it("covers external modules", () => {
    const path = "external-modules/finance/sql/0001_create.sql";
    expect(findStagedProblems(`M\t${path}`, none, onMain)).toHaveLength(1);
  });

  it("accepts a new migration, and one that only this branch has", () => {
    const path = "packages/tasks/sql/0999_new.sql";
    expect(findStagedProblems(`A\t${path}`, none, onMain)).toEqual([]);
    expect(findStagedProblems(`M\t${path}`, none, () => false)).toEqual([]);
  });
});
