#!/usr/bin/env node
// PreToolUse(Bash) guard: stops git commands that sweep up or destroy another session's work.
//
// Every worktree shares one stash, so a bare stash is refused everywhere. The other rules hold only
// in the main checkout, where several sessions edit one tree. A folder this cannot resolve, such as
// $W, counts as another checkout.
//
// Contract: stdin is the PreToolUse JSON payload. Exit 0 allows. Exit 2 refuses and sends stderr to
// the model. The prefix MOSS_ALLOW_TREE_GIT=1 lets one command through.

import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const STASH =
  "every worktree shares one stash, so this can take another session's work. Commit to your branch instead.";
const ADD = "this checkout is shared, and this stages other sessions' files. Name your paths.";
const COMMIT =
  "this checkout is shared, and a commit without paths takes whatever is staged. " +
  'Use: git commit <paths> -m "..."';
const TREE =
  "this checkout is shared, and this changes the tree under other sessions. Use a separate worktree, " +
  "or prefix MOSS_ALLOW_TREE_GIT=1 once no other session is working here.";

/** Options of `git commit` whose value is the next word. */
const VALUE_OPTIONS = /^(?:-[a-zA-Z]*[mFCct]|--(?:message|file|author|date|template|trailer))$/;

/** `git add` arguments that take in more than named files. */
const SWEEPS = /^(?:-[a-zA-Z]*[Au][a-zA-Z]*|--all|--update|\.\/?|\*|:\/.*|:\(top\).*)$/;

const HEREDOC = /<<-?\s*(["']?)(\w+)\1([^\n]*)\n(?:[\s\S]*?\n)?\s*\2(?=\s|$)/g;

/** The words of each simple command. A quoted text is one word, so a message is never read as code. */
function commandsOf(line) {
  const quoted = [];
  const flat = line
    .replace(HEREDOC, "$3")
    .replace(/\\\n/g, " ")
    .replace(/"(?:\\.|[^"\\])*"|'[^']*'/gs, (text) => {
      quoted.push(text.slice(1, -1));
      return `\uE000${quoted.length - 1}\uE000`;
    });
  return flat.split(/[\n|&;()]+/).map((command) =>
    command
      .trim()
      .split(/\s+/)
      .filter((word) => word && !/^\d*[<>]/.test(word))
      .map((word) => word.replace(/\uE000(\d+)\uE000/g, (_, index) => quoted[index]))
  );
}

function namesPaths(args) {
  return args.some((word, i) => !word.startsWith("-") && !VALUE_OPTIONS.test(args[i - 1] ?? ""));
}

/** Restoring named files is deliberate. Restoring a folder is not. */
function restoresNamedFiles(args) {
  const paths = args.slice(args.indexOf("--") + 1);
  return args.includes("--") && paths.length > 0 && paths.every((path) => /[^/.]\.\w+$/.test(path));
}

/** A named stash can be found again. Popping, clearing or dropping the top one can lose another's. */
function stashProblem([action = "", ...rest]) {
  const saves = !action || action === "push" || action === "save" || action.startsWith("-");
  if (saves) return namesStash([action, ...rest]) ? null : STASH;
  if (action === "drop") return rest.some((word) => /\d|\$/.test(word)) ? null : STASH;
  return action === "pop" || action === "clear" ? STASH : null;
}

function namesStash([action, ...rest]) {
  if (action === "save") return rest.some((word) => !word.startsWith("-"));
  return [action, ...rest].some((word) => /^(?:-[a-zA-Z]*m|--message)/.test(word));
}

function sharedProblem(verb, args, merging) {
  switch (verb) {
    case "add":
      return args.some((word) => SWEEPS.test(word)) ? ADD : null;
    case "commit":
      // Git refuses paths on the commit that ends a merge.
      return merging || namesPaths(args) ? null : COMMIT;
    case "stash":
      return /^(?:list|show)$/.test(args[0]) ? null : TREE;
    case "reset":
      // `git reset -- <paths>` only unstages those files.
      return args.includes("--hard") || !namesPaths(args) ? TREE : null;
    case "checkout":
      if (args.some((word) => /^--(?:ours|theirs|conflict)/.test(word))) return null;
      return restoresNamedFiles(args) ? null : TREE;
    case "restore":
      return args.some((word) => /^(?:\.\/?|\*|:\/.*)$/.test(word)) ? TREE : null;
    case "switch":
    case "clean":
      return TREE;
    default:
      return null;
  }
}

/** `look` maps a folder to { shared, merging }. Returns the reason to refuse, or null. */
export function findSharedGitProblem(line, cwd, look) {
  let folder = cwd;
  let mergeStarted = false;
  for (const words of commandsOf(line)) {
    if (words[0] === "cd") {
      folder = resolve(folder, (words[1] ?? "~").replace(/^~/, homedir()));
      mergeStarted = false;
      continue;
    }
    if (words[0] === "MOSS_ALLOW_TREE_GIT=1") continue;
    while (/^\w+=/.test(words[0] ?? "")) words.shift();
    if (words.shift() !== "git") continue;

    let target = folder;
    while (/^-[Cc]$/.test(words[0] ?? "")) {
      const [option, value = "."] = words.splice(0, 2);
      if (option === "-C") target = resolve(target, value.replace(/^~/, homedir()));
    }
    const [verb, ...args] = words;
    const stash = verb === "stash" ? stashProblem(args) : null;
    if (stash) return stash;

    const { shared, merging } = look(target);
    if (!shared) continue;
    if (verb === "merge") mergeStarted = true;
    const problem = sharedProblem(verb, args, merging || mergeStarted);
    if (problem) return problem;
  }
  return null;
}

function gitDir(folder, kind) {
  try {
    const args = ["-C", folder, "rev-parse", "--path-format=absolute", kind];
    return execFileSync("git", args, {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"]
    }).trim();
  } catch {
    return null;
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const payload = JSON.parse(readFileSync(0, "utf8"));
  const line = payload.tool_name === "Bash" ? (payload.tool_input?.command ?? "") : "";
  if (/\bgit\b/.test(line)) {
    const here = dirname(fileURLToPath(import.meta.url));
    const project = gitDir(process.env.CLAUDE_PROJECT_DIR ?? here, "--git-common-dir");
    const look = (folder) => {
      const own = gitDir(folder, "--git-dir");
      const shared = own !== null && own === project;
      return { shared, merging: shared && existsSync(join(own, "MERGE_HEAD")) };
    };
    const problem = findSharedGitProblem(line, payload.cwd ?? process.cwd(), look);
    if (problem) {
      console.error(`BLOCKED: ${problem}`);
      process.exitCode = 2;
    }
  }
}
