import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

import { afterAll, beforeAll, describe, expect, it } from "vitest";

const HOOK = resolve(__dirname, "../../.claude/hooks/check-shared-git.sh");
let root: string;

/** A main checkout has a .git folder; a worktree has a .git file. */
beforeAll(() => {
  root = mkdtempSync(join(tmpdir(), "shared-git-"));
  spawnSync("git", ["init", "-q", join(root, "main")]);
  mkdirSync(join(root, "lane"));
  writeFileSync(join(root, "lane/.git"), `gitdir: ${join(root, "main/.git")}\n`);
});
afterAll(() => rmSync(root, { recursive: true, force: true }));

function run(command: string, where: "main" | "lane") {
  const input = JSON.stringify({
    tool_name: "Bash",
    cwd: join(root, where),
    tool_input: { command }
  });
  return spawnSync("bash", [HOOK], { input, encoding: "utf8" }).status;
}

describe("check-shared-git.sh", () => {
  it.each([
    "git add -A",
    "git add .",
    "cd x && git add --all",
    'git commit -m "docs/x.md changed"',
    "git commit -F /tmp/message",
    "git reset --hard HEAD~1",
    "git checkout other",
    "git -C . switch main"
  ])("blocks in the shared checkout only: %s", (command) => {
    expect(run(command, "main")).toBe(2);
    expect(run(command, "lane")).toBe(0);
  });

  it.each(["git stash", "git stash pop", "git status && git stash push"])(
    "blocks a bare stash everywhere: %s",
    (command) => {
      expect(run(command, "main")).toBe(2);
      expect(run(command, "lane")).toBe(2);
    }
  );

  it.each([
    "git add docs/x.md",
    'git commit docs/x.md -m "never git add -A"',
    "git stash list",
    "git status",
    'git log --grep "git stash"',
    "MOSS_ALLOW_TREE_GIT=1 git checkout main"
  ])("allows: %s", (command) => {
    expect(run(command, "main")).toBe(0);
  });
});
