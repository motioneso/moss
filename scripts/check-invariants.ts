import { existsSync } from "node:fs";
import { readdir, readFile } from "node:fs/promises";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

/**
 * Executable form of the repository's hard invariants that no other gate covers.
 *
 * Each rule lists the files that are allowed to break it and why. Adding a line to one of those
 * lists is the reviewable act; the failure message says what to do instead.
 */

export interface InvariantViolation {
  readonly rule: "vault-fs" | "raw-job-send" | "pgvector-image";
  readonly path: string;
  readonly line: number;
  readonly message: string;
}

/** Packages whose job is the filesystem itself, process hosting, or build tooling. */
const FILESYSTEM_PACKAGES = new Set([
  "ai",
  "cli-runner",
  "db",
  "module-registry",
  "settings-ui",
  "vault"
]);

/** Files outside those packages that may import `fs`, and what they touch with it. */
export const FILESYSTEM_ALLOWLIST: ReadonlyMap<string, string> = new Map([
  ["apps/api/src/computer/private-endpoint.ts", "helper socket"],
  ["apps/api/src/external-module-web-route.ts", "installed module's web files"],
  ["apps/api/src/herdr-install-port.ts", "helper install request"],
  ["apps/api/src/module-distribution-port.ts", "downloaded module packages"],
  ["apps/api/src/static-web.ts", "built web app"],
  ["apps/worker/src/module-build-live-agent.ts", "module build workspace"],
  ["packages/chat/src/attachments-service.ts", "deployment path probe"],
  ["packages/chat/src/live/chat-engine-rpc-client.ts", "runner socket paths"],
  ["packages/chat/src/live/claude-persistent-runtime.ts", "agent program lookup"],
  ["packages/chat/src/live/cli-structured-adapter.ts", "scratch folder for one agent call"],
  ["packages/chat/src/live/constrained-codex-profile.ts", "agent program lookup"],
  ["packages/chat/src/live/executable-digest-cache.ts", "agent program digest"],
  ["packages/chat/src/live/module-build-launch-commands.ts", "agent program lookup"],
  ["packages/chat/src/live/persistent-claude-permission-hook.ts", "source text of a hook"],
  ["packages/chat/src/live/persona.ts", "agent persona file"],
  ["packages/chat/src/live/runtime.ts", "scratch folder for one agent session"],
  ["packages/chat/src/live/structured-claude-engine.ts", "agent program lookup"],
  ["packages/memory/src/embedding-cache-lock.ts", "embedding model cache"],
  ["packages/notes/src/jobs.ts", "source folder resolution before a VaultContext exists"],
  ["packages/notes/src/write-tools.ts", "symlink check on a path VaultContext then writes"],
  ["packages/settings/src/app-action-tools.ts", "Moss reading its own source"],
  ["packages/settings/src/app-map.ts", "built app map file"],
  ["packages/settings/src/host-restart-routes.ts", "restart request file"],
  ["packages/settings/src/notes-source-routes.ts", "folder picker before a VaultContext exists"],
  ["packages/settings/src/source-inspector.ts", "Moss reading its own source"],
  ["packages/sports/src/source/browser-broker.ts", "browser helper socket"],
  ["packages/sports/src/source/browser-sidecar.ts", "browser helper socket"]
]);

/** Files that may call pg-boss directly, and what makes their payload safe. */
export const RAW_SEND_ALLOWLIST: ReadonlyMap<string, string> = new Map([
  ["packages/ai/src/jobs.ts", "schedules with an empty payload"],
  ["packages/connectors/src/email-refresh-jobs.ts", "schedules with an empty payload"],
  ["packages/jobs/src/pg-boss.ts", "sendJob itself"],
  ["packages/jobs/src/module-jobs.ts", "assertModuleControlPayload / assertModuleJobPayload"],
  ["packages/jobs/src/module-job-enqueue.ts", "assertModuleJobPayload"],
  ["packages/module-registry/src/external/job-reconciler.ts", "payload built from the manifest"]
]);

const FS_IMPORT =
  /(?:^(?!\s*(?:import|export)\s+type\b).*\bfrom\s+|import\s*\(\s*|require\s*\(\s*)["'](?:node:)?fs(?:\/promises)?["']/;
const RAW_SEND = /\b(?:boss|pgBoss)\s*\.\s*(send\w*|insert|schedule)\s*\(/g;
const PAYLOAD_CHECK = /\bassert\w*Payload\(/;
const COMMENT_LINE = /^\s*(?:\/\/|\*|\/\*)/;

export function scanSource(path: string, contents: string): InvariantViolation[] {
  const violations: InvariantViolation[] = [];
  const packageName = /^(?:packages|apps)\/([^/]+)\/src\//.exec(path)?.[1];
  if (!packageName) return violations;

  const checkFilesystem = !FILESYSTEM_PACKAGES.has(packageName) && !FILESYSTEM_ALLOWLIST.has(path);
  const lines = contents.split("\n");

  lines.forEach((text, index) => {
    if (COMMENT_LINE.test(text)) return;
    if (checkFilesystem && FS_IMPORT.test(text)) {
      violations.push({
        rule: "vault-fs",
        path,
        line: index + 1,
        message:
          "Reads or writes files directly. User files go through VaultContext from @moss/vault. " +
          "If this file never touches user files, add it to FILESYSTEM_ALLOWLIST with the reason."
      });
    }
  });

  if (RAW_SEND_ALLOWLIST.has(path)) return violations;
  for (const call of contents.matchAll(RAW_SEND)) {
    const line = contents.slice(0, call.index).split("\n").length;
    if (COMMENT_LINE.test(lines[line - 1] ?? "")) continue;
    if (call[1] === "schedule" && PAYLOAD_CHECK.test(contents)) continue;
    violations.push({
      rule: "raw-job-send",
      path,
      line,
      message:
        "Queues a job without the payload check. Use sendJob from @moss/jobs, or call " +
        "assertMetadataOnlyPayload before schedule. A payload holds only ids and small command " +
        "parameters. Private content is read again inside the worker."
    });
  }
  return violations;
}

/** Every Postgres service in a compose file must run a pgvector image. */
export function scanCompose(path: string, contents: string): InvariantViolation[] {
  const violations: InvariantViolation[] = [];
  contents.split("\n").forEach((text, index) => {
    const image = /^\s*image:\s*["']?([^\s"'#]+)/.exec(text)?.[1];
    if (image && /(?:^|\/|:-)postgres(?=[:@}]|$)/.test(image)) {
      violations.push({
        rule: "pgvector-image",
        path,
        line: index + 1,
        message: `${image} has no pgvector extension. Use a pgvector/pgvector image.`
      });
    }
  });
  return violations;
}

async function* walk(directory: string): AsyncGenerator<string> {
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (["node_modules", "dist", ".turbo", "__tests__", "tests"].includes(entry.name)) continue;
    const path = join(directory, entry.name);
    if (entry.isDirectory()) yield* walk(path);
    else if (/\.tsx?$/.test(entry.name) && !/\.(test|spec)\.tsx?$/.test(entry.name)) yield path;
  }
}

export async function checkInvariants(root: string): Promise<InvariantViolation[]> {
  const violations: InvariantViolation[] = [];
  for (const group of ["packages", "apps"]) {
    for (const entry of await readdir(join(root, group), { withFileTypes: true })) {
      const source = join(root, group, entry.name, "src");
      if (!entry.isDirectory() || !existsSync(source)) continue;
      for await (const file of walk(source)) {
        const path = relative(root, file).replaceAll("\\", "/");
        violations.push(...scanSource(path, await readFile(file, "utf8")));
      }
    }
  }
  for (const name of await readdir(join(root, "infra"))) {
    if (!/^docker-compose.*\.ya?ml$/.test(name)) continue;
    const contents = await readFile(join(root, "infra", name), "utf8");
    violations.push(...scanCompose(`infra/${name}`, contents));
  }
  return violations;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const violations = await checkInvariants(process.cwd());
  for (const { path, line, rule, message } of violations) {
    console.error(`${path}:${line} [${rule}] ${message}`);
  }
  if (violations.length > 0) process.exitCode = 1;
  else console.log("Hard invariants hold.");
}
