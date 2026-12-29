#!/usr/bin/env node
// Runs from .githooks/pre-commit, so it holds for every agent and works while CI is down.
// Looks only at what this commit adds.

import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const MIGRATION =
  /^(?:infra\/postgres\/migrations|packages\/[^/]+\/(?:src\/)?sql|(?:external-)?modules\/[^/]+\/sql)\/\d+_[^/]+\.sql$/;
const PUBLIC_TEXT = /\.(?:md|txt|html)$/;

/** Things a public document must not carry. Example ranges (RFC 5737, 10.0.0.x, 100.64.0.x) are fine. */
const PRIVATE_TEXT = [
  {
    pattern: /\/(?:home|Users)\/(?!<|(?:user|you|runner|node|Shared)\b)[A-Za-z][\w-]*/,
    fix: "write ~/ instead"
  },
  { pattern: /\b[A-Z]:\\Users\\(?!<|Public\b)\w+/, fix: "write %USERPROFILE% instead" },
  { pattern: /(?<![\d.])10\.(?!0\.0\.)\d{1,3}\.\d{1,3}\.\d{1,3}\b(?!\/\d)/, fix: "use 192.0.2.1" },
  { pattern: /\b192\.168\.\d{1,3}\.\d{1,3}\b/, fix: "name the machine's role, or use 192.0.2.1" },
  {
    pattern: /\b100\.(?!64\.0\.)(?:6[4-9]|[7-9]\d|1[01]\d|12[0-7])\.\d{1,3}\.\d{1,3}\b(?!\/\d)/,
    fix: "name the machine's role, or use 192.0.2.1"
  }
];

/** Put this on a line that only looks private, such as the route /home/settings. */
const EXCEPTION = "private-text-ok";

/** `status` is `git diff --name-status` output; `added` maps a path to its added lines. */
export function findStagedProblems(status, added, baseHas) {
  const problems = [];
  for (const row of status.split("\n").filter(Boolean)) {
    const [kind, ...paths] = row.split("\t");
    if (kind !== "A" && MIGRATION.test(paths[0]) && baseHas(paths[0])) {
      problems.push(
        `${paths[0]}: this migration is already on main. Installs hash-check applied files, so ` +
          "restore it and add a new numbered file in the owning module's sql/ folder."
      );
    }
  }
  for (const [path, lines] of added) {
    if (!PUBLIC_TEXT.test(path)) continue;
    for (const { line, text } of lines) {
      const hit = PRIVATE_TEXT.find(({ pattern }) => pattern.test(text));
      if (!hit || text.includes(EXCEPTION)) continue;
      problems.push(
        `${path}:${line}: private path or address in a public repo; ${hit.fix}. ` +
          `If it is not private, add <!-- ${EXCEPTION} --> to the line.`
      );
    }
  }
  return problems;
}

export function parseAddedLines(diff) {
  const added = new Map();
  let path = null;
  let line = 0;
  for (const row of diff.split("\n")) {
    if (row.startsWith("+++ ")) path = row === "+++ /dev/null" ? null : row.slice(6);
    else if (row.startsWith("@@")) line = Number(/\+(\d+)/.exec(row)[1]);
    else if (path && row.startsWith("+")) {
      if (!added.has(path)) added.set(path, []);
      added.get(path).push({ line: line++, text: row.slice(1) });
    }
  }
  return added;
}

const git = (...args) => execFileSync("git", args, { encoding: "utf8", maxBuffer: 1 << 28 });

/** Local main and origin/main can each be ahead of the other. */
function onMain(path) {
  return ["main", "origin/main"].some((branch) => {
    try {
      execFileSync("git", ["cat-file", "-e", `${branch}:${path}`], { stdio: "ignore" });
      return true;
    } catch {
      return false;
    }
  });
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const problems = findStagedProblems(
    git("diff", "--cached", "--name-status", "--no-renames"),
    parseAddedLines(git("diff", "--cached", "-U0", "--no-renames", "--no-ext-diff", "--no-color")),
    onMain
  );
  for (const problem of problems) console.error(`pre-commit: ${problem}`);
  if (problems.length > 0) process.exitCode = 1;
}
