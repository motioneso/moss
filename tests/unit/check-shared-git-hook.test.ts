import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

import { afterAll, beforeAll, describe, expect, it } from "vitest";

const HOOK = resolve(__dirname, "../../.claude/hooks/check-shared-git.mjs");
let root: string;

function git(folder: string, ...args: string[]) {
  const run = spawnSync("git", [
    "-C",
    folder,
    "-c",
    "user.name=t",
    "-c",
    "user.email=t@t",
    ...args
  ]);
  expect(run.status, String(run.stderr)).toBe(0);
}

beforeAll(() => {
  root = mkdtempSync(join(tmpdir(), "shared-git-"));
  mkdirSync(join(root, "main/docs"), { recursive: true });
  mkdirSync(join(root, "other"));
  git(join(root, "other"), "init", "-q");
  git(join(root, "main"), "init", "-q");
  git(join(root, "main"), "commit", "-q", "--allow-empty", "-m", "start");
  git(join(root, "main"), "worktree", "add", "-q", join(root, "lane"));
});
afterAll(() => rmSync(root, { recursive: true, force: true }));

function run(command: string, where: "main" | "lane" | "other") {
  return spawnSync("node", [HOOK], {
    input: JSON.stringify({
      tool_name: "Bash",
      cwd: join(root, where),
      tool_input: { command: command.replaceAll("ROOT", root) }
    }),
    env: { ...process.env, CLAUDE_PROJECT_DIR: join(root, "lane") },
    encoding: "utf8"
  }).status;
}

describe("check-shared-git", () => {
  it.each([
    "git add -A",
    "git add .",
    "git add *",
    "git add ':/'",
    "git add -Av",
    "git add -u",
    "git restore .",
    "git restore docs/",
    "git restore docs",
    "git restore packages/$F",
    "git reset",
    "git reset HEAD~1",
    "git reset --soft HEAD~3",
    "git reset > /dev/null",
    "git commit . -m x",
    "git commit -m x 2> /dev/null",
    "git commit -m x > /tmp/log",
    "# don't touch\ngit add -A\necho 'done'",
    "echo it\\'s; git add -A; echo 'y'",
    "echo $'it\\'s'; git add -A",
    "if true; then git add -A; fi",
    "for f in a b; do git add -A; done",
    "{ git add -A; }",
    "timeout 5 git add -A",
    "nice -n 19 /usr/bin/git add -A",
    "git --no-pager add -A",
    "(cd /tmp && ls); git add -A",
    "cd /tmp; cd - && git add -A",
    'cd "$(git rev-parse --show-toplevel)" && git add -A',
    'echo "$(git reset --hard)"',
    "git merge --abort; git commit -m y",
    "git merge --ff-only lane && git commit -m y",
    "cd docs && git add --all",
    'git commit -m "docs/x.md changed"',
    "git commit -F /tmp/message",
    "git reset --hard HEAD~1",
    "git checkout other",
    "git checkout -- .",
    "git checkout -- docs/",
    "git -C docs switch main"
  ])("refuses in the main checkout only: %s", (command) => {
    expect(run(command, "main")).toBe(2);
    expect(run(command, "lane")).toBe(0);
    expect(run(command, "other")).toBe(0);
  });

  it.each([
    "git stash",
    "git stash pop",
    "git status && git stash push",
    "git stash -q",
    "git stash -u",
    "git stash push -u",
    "git stash drop",
    "git --no-pager stash pop",
    "# it's\ngit stash pop\n# that's all"
  ])("refuses a bare stash everywhere: %s", (command) => {
    expect(run(command, "main")).toBe(2);
    expect(run(command, "lane")).toBe(2);
  });

  it.each([
    "git add docs/x.md",
    'git commit docs/x.md -m "never git add -A"',
    'git commit -m "x" -- docs/x.md',
    "git checkout -q -- docs/x.md Cargo.lock 2>/dev/null",
    "git commit Makefile -m x",
    "git reset -- docs/x.md",
    "git restore docs/x.md",
    "git restore --staged docs/x.md",
    "git reset HEAD docs",
    "git checkout -- Makefile",
    "git checkout -- .gitignore",
    "git clean -nd",
    "# don't\necho 'a; git stash pop; b'",
    "git commit docs/x.md -m \"$(cat <<'EOF'\nDon't (git stash pop)\ngit add -A\nEOF\n)\"",
    "git log 2>&1 | grep 'git add -A' # git stash",
    "git stash list",
    "git status",
    'git log --grep "git stash"',
    "cat > note <<'EOF'\ndon't run\ngit add -A\nEOF",
    'git commit docs/x.md -m "first line\n; git add -A"',
    "git commit docs/x.md -F - <<'EOF'\nFix (git stash pop)\nEOF",
    "MOSS_ALLOW_TREE_GIT=1 git checkout main"
  ])("allows in the main checkout: %s", (command) => {
    expect(run(command, "main")).toBe(0);
  });

  it("allows a stash that can be told apart, in a worktree", () => {
    expect(run("git stash push -u -m lane-7", "lane")).toBe(0);
    expect(run("git stash drop stash@{2}", "lane")).toBe(0);
  });

  it("follows a command into the folder it works in", () => {
    expect(run('cd ROOT/lane && git add -A && git commit -qm "x"', "main")).toBe(0);
    expect(run("git -C ROOT/lane checkout -q --detach", "main")).toBe(0);
    expect(run("cd ROOT/main && git add -A", "lane")).toBe(2);
    expect(run("git -C ROOT/main add -A", "lane")).toBe(2);
  });

  it("allows the commit that ends a merge, which git refuses to split", () => {
    expect(run('git merge --no-ff --no-commit lane && git commit -m "Merge"', "main")).toBe(0);
    expect(run('git commit -m "Merge"', "main")).toBe(2);
    writeFileSync(join(root, "main/.git/MERGE_HEAD"), "");
    expect(run('git commit -m "Merge"', "main")).toBe(0);
    rmSync(join(root, "main/.git/MERGE_HEAD"));
  });
});
