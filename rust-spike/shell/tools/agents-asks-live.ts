/**
 * Daily work phase 5 live proof: answering an agent's permission request from Moss.
 *
 * A scratch Moss server (built wasm shell) and an isolated scratch Herdr service run one real
 * Claude Haiku coordinator. It raises two permission requests for harmless `touch` commands.
 * The browser approves one and rejects the other. The files on disk show what ran.
 *
 * The sign-in token arrives in the gate's environment and reaches the scratch Claude through a
 * named pipe. This script, its pipe writer and Claude's own child processes can hold it too. The
 * scratch Herdr and Moss processes are started without it.
 *
 * Run only through scripts/run-gate.sh:
 *   ASK_SERVER=<moss-server> ASK_WEB=<web dir> ASK_OUT=<scratch dir> ASK_SHOTS_DIR=<dir> \
 *     herdr-secret run MOSS_TEST_CLAUDE_TOKEN -- \
 *     scripts/run-gate.sh start --gate test:rust-agents-asks-live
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
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync
} from "node:fs";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium, request } from "@playwright/test";
import pg from "pg";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use scripts/run-gate.sh");

const signIn = process.env.MOSS_TEST_CLAUDE_TOKEN ?? "";
delete process.env.MOSS_TEST_CLAUDE_TOKEN;
assert(signIn, "run through herdr-secret with MOSS_TEST_CLAUDE_TOKEN");

const realHome = process.env.HOME!;
assert(realHome, "HOME must be set");
const serverBinary = process.env.ASK_SERVER!;
assert(serverBinary && existsSync(serverBinary), "ASK_SERVER must point to built moss-server");
const webDir = process.env.ASK_WEB!;
assert(webDir && existsSync(join(webDir, "index.html")), "ASK_WEB must be the built web dir");
const base = process.env.ASK_OUT!;
assert(base, "ASK_OUT must point to a scratch folder");
const shepherdrEntry = join(realHome, ".local", "share", "shepherdr", "service", "main.ts");
const askHook = join(realHome, ".config", "herdr-app", "mods", "chat", "ask-hook.sh");
const claudeBinary = join(realHome, ".local", "bin", "claude");
for (const file of [shepherdrEntry, askHook, claudeBinary]) {
  assert(existsSync(file), `missing ${file}`);
}

mkdirSync(base, { recursive: true });
const out = realpathSync(mkdtempSync(join(base, "asks-live-")));
const shotsDir = process.env.ASK_SHOTS_DIR || out;
mkdirSync(shotsDir, { recursive: true });

let mossPort = "";
let herdrPort = "";
const scratchHome = join(out, "home");
// Unix socket paths must stay well under 108 bytes.
const scratchRuntime = mkdtempSync("/tmp/ask-rt-");
const scratchState = join(out, "state");
const scratchConfig = join(scratchHome, ".config");
const scratchTmux = join(out, "tmux");
const scratchShepherdrData = join(out, "shepherdr");
const scratchBin = join(scratchHome, "bin");
const scratchLocalBin = join(scratchHome, ".local", "bin");
const scratchSpaceDir = join(scratchHome, "scratch-space");
const mossData = join(out, "moss-data");

for (const dir of [
  scratchHome,
  scratchState,
  scratchConfig,
  scratchTmux,
  scratchShepherdrData,
  scratchBin,
  scratchLocalBin,
  scratchSpaceDir,
  mossData,
  join(scratchHome, ".claude"),
  join(scratchConfig, "herdr-core", "templates")
]) {
  mkdirSync(dir, { recursive: true });
}
chmodSync(scratchRuntime, 0o700);
chmodSync(scratchShepherdrData, 0o700);

writeFileSync(
  join(scratchLocalBin, "herdr-deafen"),
  '#!/bin/sh\nif [ "$1" = "run" ] && [ "$2" = "--" ]; then shift 2; fi\nexec "$@"\n',
  { mode: 0o755 }
);

// The scratch Claude has one hook, the real Herdr request hook.
writeFileSync(
  join(scratchHome, ".claude", "settings.json"),
  JSON.stringify({
    hooks: {
      PermissionRequest: [
        { hooks: [{ type: "command", command: `sh '${askHook}'`, timeout: 1800 }] }
      ]
    }
  })
);
writeFileSync(
  join(scratchHome, ".claude.json"),
  JSON.stringify({
    hasCompletedOnboarding: true,
    theme: "dark",
    projects: {
      [scratchSpaceDir]: { hasTrustDialogAccepted: true, hasCompletedProjectOnboarding: true }
    }
  })
);

const signInPipe = join(scratchRuntime, "sign-in");
execFileSync("mkfifo", ["-m", "600", signInPipe]);

const launcher = join(scratchBin, "claude-proof");
writeFileSync(
  launcher,
  `#!/bin/sh
CLAUDE_CODE_OAUTH_TOKEN="$(cat '${signInPipe}')"
export CLAUDE_CODE_OAUTH_TOKEN DISABLE_AUTOUPDATER=1
rm -f '${signInPipe}'
exec '${claudeBinary}' --model haiku --permission-mode default
`,
  { mode: 0o755 }
);
writeFileSync(
  join(scratchConfig, "herdr-core", "templates", "assistant.md"),
  `---
name: assistant
description: Scratch coordinator for the request live proof
command: exec ${launcher}
---
`
);

const isolatedHerdrEnv: NodeJS.ProcessEnv = {
  PATH: `${scratchBin}:${scratchLocalBin}:${realHome}/.local/bin:${process.env.PATH ?? ""}`,
  HOME: scratchHome,
  XDG_RUNTIME_DIR: scratchRuntime,
  XDG_STATE_HOME: scratchState,
  XDG_CONFIG_HOME: scratchConfig,
  TMUX_TMPDIR: scratchTmux,
  SHEPHERDR_DATA: scratchShepherdrData,
  SHEPHERDR_WEB: "off",
  SHEPHERDR_LAN: "off"
};

let pipeWriter: ChildProcess | undefined;
let shepherdrProc: ChildProcess | undefined;
let mossProc: ChildProcess | undefined;
const urls = getMossDatabaseUrls();
const root = new pg.Client({ connectionString: urls.bootstrap });
let rootConnected = false;
let terminal = "";

let admin: Awaited<ReturnType<typeof request.newContext>> | undefined;
let other: Awaited<ReturnType<typeof request.newContext>> | undefined;
let anonymous: Awaited<ReturnType<typeof request.newContext>> | undefined;

const hc = (...args: string[]): string =>
  execFileSync("hc", args, { env: isolatedHerdrEnv, encoding: "utf8" });

async function until(what: string, ms: number, ready: () => boolean | Promise<boolean>) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (await ready()) return;
    await delay(500);
  }
  throw new Error(`timed out waiting for ${what}`);
}

/** The result Claude's own log holds for the tool call whose command contains `marker`. */
function toolResult(marker: string): { error: boolean; text: string } | undefined {
  const projects = join(scratchHome, ".claude", "projects");
  if (!existsSync(projects)) return undefined;
  for (const dir of readdirSync(projects)) {
    for (const file of readdirSync(join(projects, dir)).filter((f) => f.endsWith(".jsonl"))) {
      const calls = new Set<string>();
      for (const line of readFileSync(join(projects, dir, file), "utf8").split("\n")) {
        if (!line) continue;
        const content = (JSON.parse(line) as { message?: { content?: unknown } }).message?.content;
        if (!Array.isArray(content)) continue;
        for (const block of content as Array<Record<string, unknown>>) {
          if (block.type === "tool_use" && JSON.stringify(block.input).includes(marker)) {
            calls.add(block.id as string);
          }
          if (block.type === "tool_result" && calls.has(block.tool_use_id as string)) {
            return {
              error: block.is_error === true,
              text: JSON.stringify(block.content).slice(0, 300)
            };
          }
        }
      }
    }
  }
  return undefined;
}

try {
  pipeWriter = spawn("sh", ["-c", 'printf %s "$SIGN_IN" > "$1"', "sh", signInPipe], {
    env: { PATH: process.env.PATH, SIGN_IN: signIn },
    stdio: "ignore"
  });

  mossPort = execFileSync("devports", ["claim", "js-808-moss"], { encoding: "utf8" }).trim();
  herdrPort = execFileSync("devports", ["claim", "js-808-herdr"], { encoding: "utf8" }).trim();
  isolatedHerdrEnv.SHEPHERDR_PORT = herdrPort;
  const origin = `https://localhost:${mossPort}`;
  admin = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
  other = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
  anonymous = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });

  // 1. Start the isolated Herdr server and service.
  execFileSync("hc", ["server", "start"], { env: isolatedHerdrEnv, stdio: "ignore" });
  const shepLog = openSync(join(out, "shepherdr.log"), "a", 0o600);
  shepherdrProc = spawn("bun", [shepherdrEntry], {
    env: isolatedHerdrEnv,
    stdio: ["ignore", shepLog, shepLog]
  });
  closeSync(shepLog);

  const tokenFile = join(scratchShepherdrData, "token");
  let token = "";
  await until("scratch service", 30_000, async () => {
    if (!existsSync(tokenFile)) return false;
    token = readFileSync(tokenFile, "utf8").trim();
    return fetch(`http://127.0.0.1:${herdrPort}/api/health`, {
      headers: { Authorization: `Bearer ${token}` }
    }).then(
      (r) => r.ok,
      () => false
    );
  });

  // 2. A scratch space starts the Haiku coordinator.
  const spResp = await fetch(`http://127.0.0.1:${herdrPort}/api/spaces`, {
    method: "POST",
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    body: JSON.stringify({ path: scratchSpaceDir })
  });
  assert.equal(spResp.status, 200, "scratch space creation");
  await until("coordinator terminal", 20_000, () => {
    terminal = /^\S\s+(t[0-9a-z]+)\s/m.exec(hc("ls", "--table"))?.[1] ?? "";
    return terminal !== "";
  });

  // 3. Start the scratch Moss server with the built shell.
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
    auth_secret: "disposable-asks-live-signing-secret",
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

  // 4. A linked owner and a second account.
  const headers = { origin };
  const adminEmail = "asks-live-admin@example.test";
  const password = "temporary-asks-live-password-123";
  const otherEmail = "asks-live-other@example.test";
  const post = async (
    who: NonNullable<typeof admin>,
    path: string,
    data?: unknown
  ): Promise<Record<string, unknown>> => {
    const res = await who.post(path, { headers, data });
    assert.equal(res.status(), 200, `${path}: ${await res.text()}`);
    return (await res.json()) as Record<string, unknown>;
  };
  await post(admin, "/api/auth/sign-up/email", { email: adminEmail, name: "Owner", password });
  const regOn = await admin.put("/api/admin/registration", { headers, data: { enabled: true } });
  assert.equal(regOn.status(), 200, "enable registration");
  const signedUp = await post(other, "/api/auth/sign-up/email", {
    email: otherEmail,
    name: "Other User",
    password
  });
  await post(admin, `/api/admin/users/${(signedUp.user as { id: string }).id}/approve`);
  await post(other, "/api/auth/sign-in/email", { email: otherEmail, password });
  await post(admin, "/api/agents/link");

  const result: Record<string, unknown> = {};
  result.otherAccountList = (await other.get("/api/agents/asks", { headers })).status();
  assert.equal(result.otherAccountList, 403);

  // 5. Browser on the built shell.
  const browser = await chromium.launch({
    headless: true,
    args: ["--no-sandbox", "--force-prefers-reduced-motion"]
  });
  try {
    const context = await browser.newContext({
      ignoreHTTPSErrors: true,
      viewport: { width: 1280, height: 800 }
    });
    const page = await context.newPage();
    await page.goto(`${origin}/sign-in`, { waitUntil: "domcontentloaded" });
    const login = await page.evaluate(
      async (body) =>
        (
          await fetch("/api/auth/sign-in/email", {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify(body)
          })
        ).status,
      { email: adminEmail, password }
    );
    assert.equal(login, 200, "browser sign-in");
    const devReq = await page.evaluate(async () => {
      const r = await fetch("/api/me/devices/request", { method: "POST" });
      return {
        status: r.status,
        body: (await r.json()) as { id?: string; code?: string; state?: string }
      };
    });
    assert.equal(devReq.status, 200, "device approval request");
    if (devReq.body.state === "pending") {
      await post(admin, `/api/me/devices/${devReq.body.id}/approve`, { code: devReq.body.code });
    }
    await page.goto(`${origin}/`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector("button.chat-unread-button", { timeout: 20_000 });
    const chatToggle = page.locator("button.chat-unread-button");
    if ((await chatToggle.getAttribute("aria-pressed")) !== "true") await chatToggle.click();
    await page.locator('button[aria-label="Open conversations"]').click();
    await page.locator("[data-agent-coordinator]").first().click();
    await page.waitForSelector('[data-agent-thread="true"]', { timeout: 15_000 });

    const card = page.locator(".action-request-card");
    const shot = (name: string) => page.screenshot({ path: join(shotsDir, name) });
    const listed = async () =>
      (
        (await (await admin!.get("/api/agents/asks", { headers })).json()) as {
          asks: Array<{ id: string; text: string }>;
        }
      ).asks;
    const idle = () =>
      (JSON.parse(hc("get", terminal, "--json")) as { status?: { state?: string } | string })
        .status;
    console.log("ASKS_LIVE coordinator state " + JSON.stringify(idle()));
    await delay(8000);

    const raise = async (marker: string) => {
      hc(
        "send",
        terminal,
        `Use your Bash tool to run exactly this command and nothing else: touch ${marker}`
      );
      await card.first().waitFor({ state: "visible", timeout: 120_000 });
      const asks = await listed();
      assert.equal(asks.length, 1, JSON.stringify(asks));
      assert(asks[0]!.text.includes(marker), asks[0]!.text);
      assert(!existsSync(join(scratchSpaceDir, marker)), "ran before anyone answered");
      return asks[0]!;
    };

    // Approve: the command runs.
    const first = await raise("approve-marker");
    result.approveCard = await card.first().innerText();
    await shot("asks-1-approve-card.png");
    await page.locator('[data-action="approve-ask"]').click();
    await until("the approved command", 60_000, () =>
      existsSync(join(scratchSpaceDir, "approve-marker"))
    );
    await card.first().waitFor({ state: "hidden", timeout: 20_000 });
    await until("Claude's log of the approval", 30_000, () => !!toolResult("approve-marker"));
    result.approveFileExists = true;
    result.approveToolResult = toolResult("approve-marker");
    await delay(5000);
    await shot("asks-2-approved.png");

    // A second answer to the same request is refused.
    const again = await admin.post(`/api/agents/asks/${encodeURIComponent(first.id)}/answer`, {
      headers,
      data: { decision: "allow" }
    });
    result.secondAnswer = { status: again.status(), body: await again.json() };
    assert.equal(again.status(), 409);

    // Reject: the command does not run.
    await raise("reject-marker");
    await page.setViewportSize({ width: 390, height: 844 });
    await delay(1500);
    result.phoneCardVisible = await card.first().isVisible();
    await shot("asks-3-reject-card-phone.png");
    await page.setViewportSize({ width: 1280, height: 800 });
    await card.first().waitFor({ state: "visible", timeout: 15_000 });
    await shot("asks-4-reject-card.png");
    await page.locator('[data-action="reject-ask"]').click();
    await card.first().waitFor({ state: "hidden", timeout: 20_000 });
    await until("Claude's log of the rejection", 60_000, () => !!toolResult("reject-marker"));
    await delay(8000);
    result.rejectFileExists = existsSync(join(scratchSpaceDir, "reject-marker"));
    result.rejectToolResult = toolResult("reject-marker");
    assert.equal(result.rejectFileExists, false, "a rejected command ran");
    assert.equal((result.rejectToolResult as { error: boolean }).error, true);
    await shot("asks-5-rejected.png");

    console.log("ASKS_LIVE_RESULT " + JSON.stringify(result, null, 1));
    await context.close();
  } finally {
    await browser.close();
  }
} catch (error) {
  if (terminal) {
    try {
      console.log("ASKS_LIVE screen at failure:\n" + hc("read", terminal));
    } catch {
      // the terminal is already gone
    }
  }
  throw error;
} finally {
  // Stop Claude first, then everything around it.
  try {
    execFileSync("hc", ["server", "stop"], { env: isolatedHerdrEnv, stdio: "ignore" });
  } catch {
    // already stopped
  }
  if (admin) await admin.dispose();
  if (other) await other.dispose();
  if (anonymous) await anonymous.dispose();
  for (const proc of [pipeWriter, mossProc, shepherdrProc]) {
    if (proc && proc.exitCode === null) {
      proc.kill("SIGTERM");
      await delay(300);
    }
  }
  if (rootConnected) await root.end();
  for (const port of [mossPort, herdrPort]) {
    if (!port) continue;
    try {
      execFileSync("devports", ["release", port], { stdio: "ignore" });
    } catch {
      // already released
    }
  }
  rmSync(out, { recursive: true, force: true });
  rmSync(scratchRuntime, { recursive: true, force: true });
}
