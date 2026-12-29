#!/usr/bin/env node
// PreToolUse(Bash) guard: stops git commands that sweep up or destroy another session's work.
//
// Every worktree shares one stash, so an unnamed stash is refused everywhere. The other rules hold
// only in the main checkout, where several sessions edit one tree. A folder this cannot resolve, such
// as $W, counts as another checkout. It reads the command, so a script or `bash -c` hides from it.
//
// Contract: stdin is the PreToolUse JSON payload. Exit 0 allows. Exit 2 refuses and sends stderr to
// the model. The prefix MOSS_ALLOW_TREE_GIT=1 lets one command through.

import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, statSync } from "node:fs";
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

const OPEN = Symbol("(");
const CLOSE = Symbol(")");

/**
 * Splits a shell line into simple commands, each a list of words. Quotes, escapes, comments and
 * here-documents are read as the shell reads them, and redirections are dropped. OPEN and CLOSE mark
 * a subshell, whose `cd` ends with it.
 */
function parseShell(source) {
  const out = [];
  let at = 0;

  function commands(nested) {
    let words = [];
    let word = null;
    let redirect = null;
    let heredocs = [];

    const endWord = () => {
      if (word === null) return;
      if (redirect === "<<") heredocs.push(word);
      else if (redirect === null) words.push(word);
      redirect = null;
      word = null;
    };
    const endCommand = () => {
      endWord();
      redirect = null;
      if (words.length > 0) out.push(words);
      words = [];
    };
    const add = (text) => (word = (word ?? "") + text);

    while (at < source.length) {
      const char = source[at];
      if (char === "\\") {
        if (source[at + 1] !== "\n") add(source[at + 1] ?? "");
        at += 2;
      } else if (char === "'") {
        const end = source.indexOf("'", at + 1);
        add(source.slice(at + 1, end < 0 ? undefined : end));
        at = end < 0 ? source.length : end + 1;
      } else if (char === '"') {
        at += 1;
        add(doubleQuoted());
      } else if (source.startsWith("$'", at)) {
        const text = /^\$'((?:\\[^]|[^'\\])*)'?/.exec(source.slice(at));
        add(text[1]);
        at += text[0].length;
      } else if (source.startsWith("$(", at)) {
        add(substitution());
      } else if (char === "#" && word === null) {
        while (at < source.length && source[at] !== "\n") at += 1;
      } else if (char === "\n") {
        endCommand();
        at += 1;
        for (const mark of heredocs) skipHeredoc(mark);
        heredocs = [];
      } else if (/\s/.test(char)) {
        endWord();
        at += 1;
      } else if (/^(?:&>|[<>](?!\())/.test(source.slice(at, at + 2))) {
        if (/^\d+$/.test(word ?? "")) word = null;
        endWord();
        const [operator] = /^(?:&>>?|<<<|<<-?|[<>]&|>>|>\||<>|[<>])/.exec(source.slice(at));
        redirect = /^<<-?$/.test(operator) ? "<<" : operator;
        at += operator.length;
      } else if (char === "(") {
        endCommand();
        at += 1;
        subshell();
      } else if (char === ")") {
        endCommand();
        at += 1;
        if (nested) return;
      } else if (/[;|&]/.test(char)) {
        endCommand();
        at += 1;
      } else {
        add(char);
        at += 1;
      }
    }
    endCommand();
  }

  function subshell() {
    out.push(OPEN);
    commands(true);
    out.push(CLOSE);
  }

  function substitution() {
    const start = at;
    at += 2;
    subshell();
    return source.slice(start, at);
  }

  function doubleQuoted() {
    let text = "";
    while (at < source.length && source[at] !== '"') {
      if (source.startsWith("$(", at)) text += substitution();
      else if (source[at] === "\\") {
        text += source[at + 1] ?? "";
        at += 2;
      } else text += source[at++];
    }
    at += 1;
    return text;
  }

  function skipHeredoc(mark) {
    while (at < source.length) {
      const end = source.indexOf("\n", at);
      const line = source.slice(at, end < 0 ? undefined : end);
      at = end < 0 ? source.length : end + 1;
      if (line.trim() === mark) return;
    }
  }

  commands(false);
  return out;
}

const KEYWORDS = /^(?:if|then|elif|else|while|until|do|!|\{)$/;
const WRAPPERS = /^(?:timeout|nice|ionice|env|nohup|command|exec|time|sudo|xargs)$/;
const ASSIGNMENT = /^\w+=/;

/** Drops what may stand before a program's name. Returns true when the override is among it. */
function dropPrefixes(words) {
  let allowed = false;
  for (;;) {
    const word = words[0] ?? "";
    if (WRAPPERS.test(word)) {
      words.shift();
      while (/^(?:-|\d)/.test(words[0] ?? "")) words.shift();
    } else if (KEYWORDS.test(word) || ASSIGNMENT.test(word)) {
      allowed ||= word === "MOSS_ALLOW_TREE_GIT=1";
      words.shift();
    } else return allowed;
  }
}

/** Drops git's own options and returns the folder it will work in. */
function dropGitOptions(words, folder) {
  let target = folder;
  while (words[0]?.startsWith("-")) {
    const option = words.shift();
    if (option === "-C") target = resolve(target, home(words.shift() ?? "."));
    else if (/^(?:-c|--git-dir|--work-tree|--namespace)$/.test(option)) words.shift();
  }
  return target;
}

const home = (path) => path.replace(/^(?:~|\$HOME|\$\{HOME\})(?=\/|$)/, homedir());

/** Options whose value is the next word. */
const COMMIT_VALUES =
  /^(?:-[a-zA-Z]*[mFCct]|--(?:message|file|author|date|template|trailer|fixup|squash|cleanup))$/;
const RESTORE_VALUES = /^(?:-s|--source)$/;

const NO_VALUES = /^$/;

function operands(args, values = NO_VALUES) {
  return args.filter((word, i) => !word.startsWith("-") && !values.test(args[i - 1] ?? ""));
}

/** Arguments that take in more than named files. */
const SWEEPS = /^(?:\.\/?|.*\*.*|:.*)$/;
const ADD_ALL = /^(?:-[a-zA-Z]*[Au][a-zA-Z]*|--all|--update)$/;

function isFolder(path) {
  return statSync(path, { throwIfNoEntry: false })?.isDirectory() ?? false;
}

/** Discarding edits to named files is deliberate. A folder or a variable can hold anyone's. */
function namesFiles(paths, folder) {
  const vague = (path) =>
    SWEEPS.test(path) || /\$|\/$/.test(path) || isFolder(resolve(folder, path));
  return paths.length > 0 && !paths.some(vague);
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

function sharedProblem(verb, args, folder, merging) {
  const marked = args.includes("--");
  const afterMark = marked ? args.slice(args.indexOf("--") + 1) : [];

  switch (verb) {
    case "add":
      return args.some((word) => ADD_ALL.test(word) || SWEEPS.test(word)) ? ADD : null;
    case "commit": {
      // Git refuses paths on the commit that ends a merge.
      const paths = operands(args, COMMIT_VALUES);
      return merging || (paths.length > 0 && !paths.some((path) => SWEEPS.test(path)))
        ? null
        : COMMIT;
    }
    case "stash":
      return /^(?:list|show)$/.test(args[0]) ? null : TREE;
    case "reset": {
      // `git reset <paths>` only unstages those files. With a commit it moves the branch.
      if (args.some((word) => /^--(?:hard|merge|keep)$/.test(word))) return TREE;
      const paths = marked
        ? afterMark
        : operands(args).filter((path) => existsSync(resolve(folder, path)));
      return paths.length > 0 && !paths.some((path) => SWEEPS.test(path)) ? null : TREE;
    }
    case "checkout":
      if (args.some((word) => /^--(?:ours|theirs|conflict)/.test(word))) return null;
      return namesFiles(afterMark, folder) ? null : TREE;
    case "restore": {
      const paths = operands(args, RESTORE_VALUES);
      const unstages = args.some((word) => /^(?:-S|--staged)$/.test(word));
      if (unstages && !args.some((word) => /^(?:-W|--worktree)$/.test(word)))
        return paths.some((path) => SWEEPS.test(path)) ? TREE : null;
      return namesFiles(paths, folder) ? null : TREE;
    }
    case "clean":
      return args.some((word) => /^(?:-[a-zA-Z]*n[a-zA-Z]*|--dry-run)$/.test(word)) ? null : TREE;
    case "switch":
      return TREE;
    default:
      return null;
  }
}

/** `look` maps a folder to { shared, merging }. Returns the reason to refuse, or null. */
export function findSharedGitProblem(line, cwd, look) {
  let place = { folder: cwd, previous: cwd, merge: false };
  const outer = [];
  for (const command of parseShell(line)) {
    if (command === OPEN) {
      outer.push({ ...place });
      continue;
    }
    if (command === CLOSE) {
      place = outer.pop();
      continue;
    }

    const words = [...command];
    const allowed = dropPrefixes(words);
    const program = words.shift()?.split("/").pop();
    if (/^(?:cd|pushd|popd)$/.test(program)) {
      const to = words.find((word) => !/^-./.test(word)) ?? "~";
      const back = program === "popd" || to === "-";
      const top = /^\$\(git rev-parse --show-toplevel/.test(to);
      const next = top ? place.folder : resolve(place.folder, home(to));
      place = { folder: back ? place.previous : next, previous: place.folder, merge: false };
      continue;
    }
    if (program !== "git" || allowed) continue;

    const target = dropGitOptions(words, place.folder);
    const [verb, ...args] = words;
    const stash = verb === "stash" ? stashProblem(args) : null;
    if (stash) return stash;

    const { shared, merging } = look(target);
    if (!shared) continue;
    if (verb === "merge")
      place.merge = !args.some((word) => /^--(?:abort|quit|ff-only)$/.test(word));
    const problem = sharedProblem(verb, args, target, merging || place.merge);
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
