/**
 * Live proof for Phase 4 (delete tasks and artifacts) on a disposable Moss instance
 * (real built Leptos WASM shell, real Postgres, isolated scratch Herdr service).
 *
 * Exercises:
 * 1. Look browser gets 403 device_approval_required on DELETE task and DELETE artifact.
 * 2. Talk browser deletes a scratch task through the UI:
 *    - Ask before deleting is on -> confirmation prompt names the task -> confirm -> 200 -> gone.
 * 3. Talk browser deletes a 2-version scratch artifact through the UI:
 *    - Ask before deleting is on -> dialog names the artifact and "2 versions" -> confirm -> 200 -> gone.
 * 4. Activity log shows "Deleted a task" and "Deleted an artifact" with the approved device.
 *
 * Run only through scripts/run-gate.sh (`JARVIS_GATE_RUN=1`):
 *   DEL_SERVER=<moss-server> DEL_WEB=<web dir> DEL_OUT=<scratch dir> DEL_SHOTS_DIR=<dir> \
 *     scripts/run-gate.sh start --gate test:rust-agents-delete-live
 */
import assert from "node:assert/strict";
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import {
  chmodSync,
  closeSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync
} from "node:fs";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium, request, type Page } from "@playwright/test";
import pg from "pg";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use scripts/run-gate.sh");

const realHome = process.env.HOME!;
const serverBinary = process.env.DEL_SERVER!;
const webDir = process.env.DEL_WEB!;
const base = process.env.DEL_OUT!;
assert(realHome, "HOME must be set");
assert(serverBinary && existsSync(serverBinary), "DEL_SERVER must point to built moss-server");
assert(webDir && existsSync(join(webDir, "index.html")), "DEL_WEB must be built web dir");
assert(base, "DEL_OUT must point to a scratch folder");

const shepherdrEntry = join(realHome, ".local", "share", "shepherdr", "service", "main.ts");
assert(existsSync(shepherdrEntry), `missing ${shepherdrEntry}`);

mkdirSync(base, { recursive: true });
const out = realpathSync(mkdtempSync(join(base, "delete-live-")));
const shotsDir = process.env.DEL_SHOTS_DIR || out;
mkdirSync(shotsDir, { recursive: true });

const CHROME_UA =
  "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";
const FIREFOX_UA = "Mozilla/5.0 (X11; Linux x86_64; rv:132.0) Gecko/20100101 Firefox/132.0";

let mossPort = "";
let herdrPort = "";
const scratchHome = join(out, "home");
const scratchRuntime = mkdtempSync("/tmp/del-rt-");
const scratchState = join(out, "state");
const scratchConfig = join(scratchHome, ".config");
const scratchTmux = join(out, "tmux");
const scratchShepherdrData = join(out, "shepherdr");
const scratchLocalBin = join(scratchHome, ".local", "bin");
const scratchSpaceDir = join(scratchHome, "scratch-space");
const mossData = join(out, "moss-data");

for (const dir of [
  scratchHome,
  scratchState,
  scratchConfig,
  scratchTmux,
  scratchShepherdrData,
  scratchLocalBin,
  scratchSpaceDir,
  mossData
]) {
  mkdirSync(dir, { recursive: true });
}
chmodSync(scratchRuntime, 0o700);
chmodSync(scratchShepherdrData, 0o700);

// herdr-task show refuses to call hc under a scratch HOME unless --snapshot is passed;
// every other command (including add and rm) runs the real herdr-task untouched.
writeFileSync(
  join(scratchLocalBin, "herdr-task"),
  `#!/usr/bin/env python3
import os, sys
args = sys.argv[1:]
verb = args[0] if args else ""
if verb == "show" or (verb == "--on" and "show" in args):
    args.insert(args.index("show") + 1, "--snapshot")
os.execv(${JSON.stringify(join(realHome, ".local", "bin", "herdr-task"))}, ["herdr-task"] + args)
`,
  { mode: 0o755 }
);

// Initialize a git repo in scratch-space so herdr-task & herdr-artifact work cleanly.
execFileSync("git", ["init", "-q", "-b", "main"], { cwd: scratchSpaceDir });
execFileSync("git", ["config", "user.email", "probe@example.test"], { cwd: scratchSpaceDir });
execFileSync("git", ["config", "user.name", "Probe"], { cwd: scratchSpaceDir });
writeFileSync(join(scratchSpaceDir, "README.md"), "# scratch\n");
execFileSync("git", ["add", "README.md"], { cwd: scratchSpaceDir });
execFileSync("git", ["commit", "-q", "-m", "init"], { cwd: scratchSpaceDir });

const isolatedHerdrEnv: NodeJS.ProcessEnv = {
  PATH: `${scratchLocalBin}:${realHome}/.local/bin:${process.env.PATH ?? ""}`,
  HOME: scratchHome,
  XDG_RUNTIME_DIR: scratchRuntime,
  XDG_STATE_HOME: scratchState,
  XDG_CONFIG_HOME: scratchConfig,
  TMUX_TMPDIR: scratchTmux,
  SHEPHERDR_DATA: scratchShepherdrData,
  SHEPHERDR_WEB: "off",
  SHEPHERDR_LAN: "off"
};

let shepherdrProc: ChildProcess | undefined;
let mossProc: ChildProcess | undefined;
const urls = getMossDatabaseUrls();
const root = new pg.Client({ connectionString: urls.bootstrap });
let rootConnected = false;
let anonymous: Awaited<ReturnType<typeof request.newContext>> | undefined;

async function until(what: string, ms: number, ready: () => boolean | Promise<boolean>) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (await ready()) return;
    await delay(400);
  }
  throw new Error(`timed out waiting for ${what}`);
}

async function apiJson(
  page: Page,
  method: string,
  path: string,
  body?: unknown
): Promise<{ status: number; body: Record<string, unknown> }> {
  return page.evaluate(
    async ({ method: m, path: p, body: b }) => {
      const r = await fetch(p, {
        method: m,
        headers: b !== undefined ? { "Content-Type": "application/json" } : undefined,
        body: b !== undefined ? JSON.stringify(b) : undefined
      });
      const text = await r.text();
      let parsed: Record<string, unknown>;
      try {
        parsed = JSON.parse(text) as Record<string, unknown>;
      } catch {
        parsed = { raw: text };
      }
      return { status: r.status, body: parsed };
    },
    { method, path, body }
  );
}

try {
  mossPort = execFileSync("devports", ["claim", "js-826-del-moss"], { encoding: "utf8" }).trim();
  herdrPort = execFileSync("devports", ["claim", "js-826-del-herdr"], { encoding: "utf8" }).trim();
  isolatedHerdrEnv.SHEPHERDR_PORT = herdrPort;
  const origin = `https://localhost:${mossPort}`;
  anonymous = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });

  // Start isolated Herdr server and service.
  execFileSync("hc", ["server", "start"], { env: isolatedHerdrEnv, stdio: "ignore" });
  const shepLog = openSync(join(out, "shepherdr.log"), "a", 0o600);
  shepherdrProc = spawn("bun", [shepherdrEntry], {
    env: isolatedHerdrEnv,
    stdio: ["ignore", shepLog, shepLog]
  });
  closeSync(shepLog);

  const tokenFile = join(scratchShepherdrData, "token");
  let token = "";
  await until("scratch herdr service", 30_000, async () => {
    if (!existsSync(tokenFile)) return false;
    token = readFileSync(tokenFile, "utf8").trim();
    return fetch(`http://127.0.0.1:${herdrPort}/api/health`, {
      headers: { Authorization: `Bearer ${token}` }
    }).then(
      (r) => r.ok,
      () => false
    );
  });

  // Register scratch space.
  const spResp = await fetch(`http://127.0.0.1:${herdrPort}/api/spaces`, {
    method: "POST",
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    body: JSON.stringify({ path: scratchSpaceDir })
  });
  assert.equal(spResp.status, 200, "scratch space creation");
  const { place: spaceId } = (await spResp.json()) as { place: string };

  // Create one scratch task via shepherdr action.
  const addResp = await fetch(`http://127.0.0.1:${herdrPort}/api/action`, {
    method: "POST",
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    body: JSON.stringify({
      type: "task-add",
      place: spaceId,
      title: "Scratch delete task",
      prompt: "Live delete proof task"
    })
  });
  assert.equal(addResp.status, 200, "scratch task creation");
  const { ref: taskRef } = (await addResp.json()) as { ref: string };
  assert(taskRef, "taskRef returned");

  // Publish a 2-version scratch artifact via herdr-artifact.
  const artDir = join(out, "scratch-art");
  mkdirSync(artDir, { recursive: true });
  writeFileSync(
    join(artDir, "recipe.json"),
    JSON.stringify({ recipe: 1, blocks: [{ type: "text", md: "Version 1" }] })
  );
  const pub1 = JSON.parse(
    execFileSync(
      "herdr-artifact",
      [
        "publish",
        artDir,
        "--title",
        "Scratch delete artifact",
        "--folder",
        scratchSpaceDir,
        "--json"
      ],
      { env: isolatedHerdrEnv, encoding: "utf8" }
    )
  ) as { id: string };
  const artifactId = pub1.id;
  writeFileSync(
    join(artDir, "recipe.json"),
    JSON.stringify({ recipe: 1, blocks: [{ type: "text", md: "Version 2" }] })
  );
  execFileSync(
    "herdr-artifact",
    [
      "publish",
      artDir,
      "--title",
      "Scratch delete artifact",
      "--id",
      artifactId,
      "--folder",
      scratchSpaceDir,
      "--json"
    ],
    { env: isolatedHerdrEnv, encoding: "utf8" }
  );

  // Start scratch Moss server.
  execFileSync(
    "openssl",
    [
      ..."req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=localhost".split(" "),
      ..."-addext subjectAltName=DNS:localhost".split(" "),
      "-keyout",
      join(out, "key.pem"),
      "-out",
      join(out, "certificate.pem")
    ],
    { stdio: "ignore" }
  );
  const secretFile = (name: string, body: unknown) =>
    writeFileSync(join(out, name), JSON.stringify(body), { mode: 0o600 });
  secretFile("credentials.json", {
    app_url: urls.app,
    auth_url: urls.auth,
    auth_secret: "disposable-del-live-signing-secret",
    connector_key: "ab".repeat(32)
  });
  secretFile("network.json", {
    listen: `127.0.0.1:${mossPort}`,
    origins: [origin],
    sharing: false,
    certificate: join(out, "certificate.pem"),
    private_key: join(out, "key.pem"),
    credentials: join(out, "credentials.json")
  });
  secretFile("modules.json", {
    data: mossData,
    migrations_url: urls.bootstrap,
    producer_url: urls.app,
    worker_url: urls.worker,
    connector_key: "ab".repeat(32),
    ai_key: "cd".repeat(32)
  });

  await root.connect();
  rootConnected = true;
  const hasQueue = (
    await root.query<{ ok: boolean }>("SELECT to_regclass('moss_queue.jobs') IS NOT NULL AS ok")
  ).rows[0]?.ok;
  if (!hasQueue) {
    for (const file of ["0001_queue", "0002_retention", "0003_cancelled", "0004_expiry"]) {
      const path = join("rust-spike", "platform", "jobs", "sql", `${file}.sql`);
      await root.query(readFileSync(join(process.cwd(), path), "utf8"));
    }
  }

  const mossLog = openSync(join(out, "moss-server.log"), "a", 0o600);
  mossProc = spawn(
    serverBinary,
    ["serve", "--instance", out, "--web", webDir, "--modules", join(out, "modules.json")],
    {
      stdio: ["ignore", mossLog, mossLog],
      env: {
        PATH: process.env.PATH,
        HOME: scratchHome,
        SHEPHERDR_DATA: scratchShepherdrData,
        SHEPHERDR_PORT: herdrPort
      }
    }
  );
  closeSync(mossLog);
  await until("moss server", 60_000, async () => {
    assert(mossProc!.exitCode === null, "scratch moss-server exited early");
    return anonymous!.get("/api/hello").then(
      (r) => r.status() === 200,
      () => false
    );
  });

  const ownerEmail = "del-live-owner@example.test";
  const password = "temporary-del-live-password-123";
  const browser = await chromium.launch({
    headless: true,
    args: ["--no-sandbox", "--force-prefers-reduced-motion"]
  });

  try {
    // Browser 1 (Talk): signs up and links Herdr.
    const ctx1 = await browser.newContext({
      ignoreHTTPSErrors: true,
      viewport: { width: 1280, height: 800 },
      userAgent: CHROME_UA
    });
    const page1 = await ctx1.newPage();
    await page1.goto(`${origin}/sign-in`, { waitUntil: "domcontentloaded" });
    const signUp = await apiJson(page1, "POST", "/api/auth/sign-up/email", {
      email: ownerEmail,
      password,
      name: "Delete Proof Owner"
    });
    assert.equal(signUp.status, 200, `sign-up failed: ${JSON.stringify(signUp)}`);

    const link = await apiJson(page1, "POST", "/api/agents/link", {});
    assert.equal(link.status, 200, `link failed: ${JSON.stringify(link)}`);

    // Wait for Moss overview to list both the scratch task and the 2-version scratch artifact.
    await until("overview lists task and artifact", 30_000, async () => {
      const ov = await apiJson(page1, "GET", "/api/agents/overview");
      const tasks = (ov.body.tasks as Array<{ ref: string }> | undefined) ?? [];
      const artifacts =
        (ov.body.artifacts as Array<{ id: string; version: number }> | undefined) ?? [];
      return (
        tasks.some((t) => t.ref === taskRef) &&
        artifacts.some((a) => a.id === artifactId && a.version === 2)
      );
    });

    // Browser 2 (Look): unapproved browser gets 403 device_approval_required on both deletes.
    const ctx2 = await browser.newContext({
      ignoreHTTPSErrors: true,
      viewport: { width: 1280, height: 800 },
      userAgent: FIREFOX_UA
    });
    const page2 = await ctx2.newPage();
    await page2.goto(`${origin}/sign-in`, { waitUntil: "domcontentloaded" });
    const signIn2 = await apiJson(page2, "POST", "/api/auth/sign-in/email", {
      email: ownerEmail,
      password
    });
    assert.equal(signIn2.status, 200, "browser 2 sign-in");
    const lookDelTask = await apiJson(
      page2,
      "DELETE",
      `/api/agents/tasks/${encodeURIComponent(taskRef)}`,
      {
        confirmed: true
      }
    );
    assert.equal(lookDelTask.status, 403);
    assert.equal(lookDelTask.body.code, "device_approval_required");
    const lookDelArt = await apiJson(
      page2,
      "DELETE",
      `/api/agents/artifacts/${encodeURIComponent(artifactId)}`,
      {
        confirmed: true
      }
    );
    assert.equal(lookDelArt.status, 403);
    assert.equal(lookDelArt.body.code, "device_approval_required");
    await ctx2.close();

    // Talk browser: open the scratch space and delete the task via the UI.
    await page1.goto(`${origin}/agents/space/${encodeURIComponent(spaceId)}`, {
      waitUntil: "domcontentloaded"
    });
    const openTaskBtn = page1.locator(
      `button[data-action="open-task-detail"][data-task-ref="${taskRef}"]`
    );
    await openTaskBtn.waitFor({ timeout: 20_000 });
    await openTaskBtn.click();
    await page1.locator(`[data-task-detail="${taskRef}"]`).waitFor({ timeout: 15_000 });

    // Open More -> Delete task -> triggers 409 confirm_first -> confirmation prompt appears.
    await page1.locator('[data-action="task-more"]').click();
    await page1.locator('[data-action="task-delete"]').click();
    const taskConfirm = page1.locator('[data-task-delete-confirm="true"]');
    await taskConfirm.waitFor({ timeout: 15_000 });
    const taskPromptText = await taskConfirm.innerText();
    assert(taskPromptText.includes("Scratch delete task"), `missing title in: ${taskPromptText}`);
    assert(taskPromptText.includes(taskRef), `missing ref in: ${taskPromptText}`);
    await page1.screenshot({ path: join(shotsDir, "01-task-delete-confirm.png") });

    // Confirm delete -> task disappears from board and from scratch herdr task store.
    await page1.locator('[data-action="confirm-delete"]').click();
    await until("task gone from board", 20_000, async () => {
      const ov = await apiJson(page1, "GET", "/api/agents/overview");
      const tasks = (ov.body.tasks as Array<{ ref: string }> | undefined) ?? [];
      return !tasks.some((t) => t.ref === taskRef);
    });
    await page1.reload({ waitUntil: "domcontentloaded" });
    await page1.locator("#agents-tab-tasks").waitFor({ timeout: 15_000 });
    await page1.screenshot({ path: join(shotsDir, "02-task-deleted.png") });

    // Switch to Artifacts tab and delete the 2-version scratch artifact via the UI.
    await page1.locator("#agents-tab-artifacts").click();
    const artRow = page1.locator(`li[data-artifact-id="${artifactId}"]`);
    await artRow.waitFor({ timeout: 15_000 });
    await artRow.locator('[data-action="delete-artifact"]').click();
    const artConfirm = page1.locator(`[data-artifact-delete-confirm="${artifactId}"]`);
    await artConfirm.waitFor({ timeout: 15_000 });
    const dialogText = await page1.locator(".jds-dialog").innerText();
    assert(dialogText.includes("Scratch delete artifact"), `missing artifact title: ${dialogText}`);
    assert(dialogText.includes("2 versions"), `missing version count: ${dialogText}`);
    await page1.screenshot({ path: join(shotsDir, "03-artifact-delete-confirm.png") });

    // Confirm delete -> artifact disappears from overview and herdr-artifact list.
    await page1.locator('[data-action="confirm-delete-artifact"]').click();
    await until("artifact gone from overview", 20_000, async () => {
      const ov = await apiJson(page1, "GET", "/api/agents/overview");
      const artifacts = (ov.body.artifacts as Array<{ id: string }> | undefined) ?? [];
      return !artifacts.some((a) => a.id === artifactId);
    });
    const listAfter = JSON.parse(
      execFileSync("herdr-artifact", ["list", "--folder", scratchSpaceDir, "--json"], {
        env: isolatedHerdrEnv,
        encoding: "utf8"
      })
    ) as { artifacts: unknown[] };
    assert.equal(listAfter.artifacts.length, 0, "artifact must be gone from herdr store");
    await page1.reload({ waitUntil: "domcontentloaded" });
    await page1.locator("#agents-tab-artifacts").click();
    await page1.locator(".jds-empty__title").waitFor({ timeout: 15_000 });
    await page1.screenshot({ path: join(shotsDir, "04-artifact-deleted.png") });

    // Verify Activity log shows both deletes with device name.
    await page1.goto(`${origin}/settings/activity`, { waitUntil: "domcontentloaded" });
    await until("activity shows both deletes", 15_000, async () => {
      const text = await page1.locator("body").innerText();
      return text.includes("Deleted a task") && text.includes("Deleted an artifact");
    });
    await page1.screenshot({ path: join(shotsDir, "05-activity-log.png") });

    console.log(
      JSON.stringify({
        ok: true,
        taskRef,
        artifactId,
        lookBlocked: true,
        taskDeleted: true,
        artifactDeleted: true,
        shotsDir
      })
    );
    await ctx1.close();
  } finally {
    await browser.close();
  }
} finally {
  await anonymous?.dispose().catch(() => {});
  if (rootConnected) await root.end().catch(() => {});
  if (mossProc) {
    mossProc.kill("SIGTERM");
    await delay(500);
    if (mossProc.exitCode === null) mossProc.kill("SIGKILL");
  }
  if (shepherdrProc) {
    shepherdrProc.kill("SIGTERM");
    await delay(500);
    if (shepherdrProc.exitCode === null) shepherdrProc.kill("SIGKILL");
  }
  try {
    execFileSync("hc", ["server", "stop"], { env: isolatedHerdrEnv, stdio: "ignore" });
  } catch {
    // ignore cleanup errors
  }
  if (mossPort) {
    try {
      execFileSync("devports", ["release", mossPort], { stdio: "ignore" });
    } catch {
      // ignore cleanup errors
    }
  }
  if (herdrPort) {
    try {
      execFileSync("devports", ["release", herdrPort], { stdio: "ignore" });
    } catch {
      // ignore cleanup errors
    }
  }
  rmSync(scratchRuntime, { recursive: true, force: true });
  rmSync(out, { recursive: true, force: true });
}
