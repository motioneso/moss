import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

/**
 * Keeps the text agents load honest and short.
 *
 *  - Every `pnpm` script, repository path and skill it names must exist.
 *  - Files loaded in every session have a word budget. A new rule that a program can check
 *    belongs in a check; a setup note for one gate belongs in scripts/gate-preflight.mjs.
 */

export const WORD_BUDGETS: ReadonlyMap<string, number> = new Map([
  ["CLAUDE.md", 900],
  ["AGENTS.md", 250]
]);

const ON_DEMAND = ["docs/DEVELOPMENT_STANDARDS.md", "docs/rust-gate-notes.md"];

/** `pnpm` words that are pnpm's own commands rather than package scripts. */
const PNPM_BUILTINS = new Set(["install", "exec", "add", "dlx", "store", "approve-builds"]);
/** Folders that exist only while agents run, so a clean checkout does not have them. */
const RUNTIME_PATHS = /^\.claude\/worktrees\//;
const PATH_ROOTS =
  "apps|packages|modules|external-modules|rust-spike|scripts|tests|tools|infra|docs|\\.claude|\\.agents|\\.github|\\.githooks";

export interface DocsContext {
  readonly scripts: ReadonlySet<string>;
  readonly skills: ReadonlySet<string>;
  readonly pathExists: (path: string) => boolean;
}

export function scanAgentDoc(path: string, text: string, context: DocsContext): string[] {
  const problems: string[] = [];
  text.split("\n").forEach((line, index) => {
    const at = `${path}:${index + 1}`;
    for (const [, code = ""] of line.matchAll(/`([^`]+)`/g)) {
      const script = /^pnpm (?:run )?([a-z][a-z0-9:-]*)/.exec(code)?.[1];
      if (script && !PNPM_BUILTINS.has(script) && !context.scripts.has(script)) {
        problems.push(`${at} names \`pnpm ${script}\`, which package.json does not have`);
      }
      const file = new RegExp(`^(?:~/Jarv1s/)?((?:${PATH_ROOTS})/[^\\s:#]*)`).exec(code)?.[1];
      if (
        file &&
        !/[<>*{}$…]/.test(file) &&
        !RUNTIME_PATHS.test(file) &&
        !context.pathExists(file)
      ) {
        problems.push(`${at} names \`${file}\`, which does not exist`);
      }
      const skill = new RegExp(`\`${escape(code)}\` skill\\b`).test(line) ? code : undefined;
      if (skill && /^[a-z-]+$/.test(skill) && !context.skills.has(skill)) {
        problems.push(`${at} names the \`${skill}\` skill, which .claude/skills does not have`);
      }
    }
  });

  const budget = WORD_BUDGETS.get(path);
  const words = text.split(/\s+/).filter(Boolean).length;
  if (budget !== undefined && words > budget) {
    problems.push(
      `${path} has ${words} words; its budget is ${budget}. Every session pays for this file. ` +
        "Turn the new rule into a check, or put a gate note in scripts/gate-preflight.mjs."
    );
  }
  return problems;
}

function escape(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export function checkAgentDocs(root: string): string[] {
  const packageJson = JSON.parse(readFileSync(join(root, "package.json"), "utf8")) as {
    scripts: Record<string, string>;
  };
  const skills = readdirSync(join(root, ".claude/skills"));
  // Skills installed for the whole machine, not kept in this repository.
  const machineSkills = ["herdr-handoff", "herdr-pane-message"];
  const context: DocsContext = {
    scripts: new Set(Object.keys(packageJson.scripts)),
    skills: new Set([...skills, ...machineSkills]),
    pathExists: (path) => existsSync(join(root, path))
  };
  const documents = [
    ...WORD_BUDGETS.keys(),
    ...ON_DEMAND,
    ...skills.map((name) => `.claude/skills/${name}/SKILL.md`)
  ];
  return documents
    .filter(context.pathExists)
    .flatMap((path) => scanAgentDoc(path, readFileSync(join(root, path), "utf8"), context));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const problems = checkAgentDocs(process.cwd());
  for (const problem of problems) console.error(problem);
  if (problems.length > 0) process.exitCode = 1;
  else console.log("Agent instructions name only things that exist, within budget.");
}
