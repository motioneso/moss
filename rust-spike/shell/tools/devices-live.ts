/**
 * Gate B2 live proof (phase 3): Look vs Talk device approval end-to-end on a disposable
 * Moss instance with real built shell, real Postgres, isolated scratch Herdr service, and
 * real Claude Haiku coordinator.
 *
 * Covers spec section 9.3 steps 1-6 (excluding Phase 4 delete, and respecting Ben's 2026-12-30
 * ruling 4: no extra lock/probe on unconfined servers).
 *
 * Run only through scripts/run-gate.sh:
 *   B2_SERVER=<moss-server> B2_WEB=<web dir> B2_OUT=<scratch dir> B2_SHOTS_DIR=<dir> \
 *     herdr-secret run MOSS_TEST_CLAUDE_TOKEN -- \
 *     scripts/run-gate.sh start --gate test:rust-devices-live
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

const signIn = process.env.MOSS_TEST_CLAUDE_TOKEN ?? "";
delete process.env.MOSS_TEST_CLAUDE_TOKEN;
assert(signIn, "run through herdr-secret with MOSS_TEST_CLAUDE_TOKEN");

const realHome = process.env.HOME!;
const serverBinary = process.env.B2_SERVER!;
const webDir = process.env.B2_WEB!;
const base = process.env.B2_OUT!;
assert(realHome, "HOME must be set");
assert(serverBinary && existsSync(serverBinary), "B2_SERVER must point to built moss-server");
assert(webDir && existsSync(join(webDir, "index.html")), "B2_WEB must be built web dir");
assert(base, "B2_OUT must point to a scratch folder");

const shepherdrEntry = join(realHome, ".local", "share", "shepherdr", "service", "main.ts");
const askHook = join(realHome, ".config", "herdr-app", "mods", "chat", "ask-hook.sh");
const claudeBinary = join(realHome, ".local", "bin", "claude");
for (const file of [shepherdrEntry, askHook, claudeBinary]) {
  assert(existsSync(file), `missing ${file}`);
}

mkdirSync(base, { recursive: true });
const out = realpathSync(mkdtempSync(join(base, "devices-live-")));
const shotsDir = process.env.B2_SHOTS_DIR || out;
mkdirSync(shotsDir, { recursive: true });

const CHROME_UA =
  "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";
const FIREFOX_UA = "Mozilla/5.0 (X11; Linux x86_64; rv:132.0) Gecko/20100101 Firefox/132.0";

let mossPort = "";
let herdrPort = "";
const scratchHome = join(out, "home");
const scratchRuntime = mkdtempSync("/tmp/b2-rt-");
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
description: Scratch coordinator for Gate B2 live proof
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

const authTries: number[] = [];
async function paceAuth() {
  if (authTries.length >= 5) {
    const waitMs = authTries[authTries.length - 5]! + 61_000 - Date.now();
    if (waitMs > 0) await delay(waitMs);
  }
  authTries.push(Date.now());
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

async function openCoordinatorChat(page: Page, origin: string) {
  await page.goto(`${origin}/`, { waitUntil: "domcontentloaded" });
  await page.waitForSelector("button.chat-unread-button", { timeout: 20_000 });
  const chatToggle = page.locator("button.chat-unread-button");
  if ((await chatToggle.getAttribute("aria-pressed")) !== "true") await chatToggle.click();
  await page.locator('button[aria-label="Open conversations"]').click();
  await page.locator("[data-agent-coordinator]").first().click();
  await page.waitForSelector('[data-agent-thread="true"]', { timeout: 15_000 });
}

try {
  pipeWriter = spawn("sh", ["-c", 'printf %s "$SIGN_IN" > "$1"', "sh", signInPipe], {
    env: { PATH: process.env.PATH, SIGN_IN: signIn },
    stdio: "ignore"
  });

  mossPort = execFileSync("devports", ["claim", "js-825-b2-moss"], { encoding: "utf8" }).trim();
  herdrPort = execFileSync("devports", ["claim", "js-825-b2-herdr"], { encoding: "utf8" }).trim();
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
    auth_secret: "disposable-b2-live-signing-secret",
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

  const ownerEmail = "b2-live-owner@example.test";
  const password = "temporary-b2-live-password-123";
  const markedText = "Reply with ok only. SECRET_LIVE_MARKER_825";
  const result: Record<string, unknown> = {};

  const browser = await chromium.launch({
    headless: true,
    args: ["--no-sandbox", "--force-prefers-reduced-motion"]
  });
  try {
    // Browser 1: first browser signs up (automatically approved as Talk).
    const ctx1 = await browser.newContext({
      ignoreHTTPSErrors: true,
      viewport: { width: 1280, height: 800 },
      userAgent: CHROME_UA
    });
    const page1 = await ctx1.newPage();
    await page1.goto(`${origin}/sign-in`, { waitUntil: "domcontentloaded" });
    await paceAuth();
    const signUp = await apiJson(page1, "POST", "/api/auth/sign-up/email", {
      email: ownerEmail,
      name: "B2 Owner",
      password
    });
    assert.equal(signUp.status, 200, `sign-up failed: ${JSON.stringify(signUp)}`);
    const link = await apiJson(page1, "POST", "/api/agents/link");
    assert.equal(link.status, 200, `link failed: ${JSON.stringify(link)}`);

    const ov1 = await apiJson(page1, "GET", "/api/agents/overview");
    assert.equal(ov1.status, 200);
    assert.equal(ov1.body.level, "talk");
    const spaces = ov1.body.spaces as Array<{ id: string; coordinator: string }>;
    assert(spaces.length >= 1, `expected at least one space: ${JSON.stringify(ov1.body)}`);
    const spaceId = spaces[0]!.id;
    const chatKey = spaces[0]!.coordinator;
    const encodedChat = encodeURIComponent(chatKey);

    // Browser 2: fresh browser signs in as same owner -> Look only.
    const ctx2 = await browser.newContext({
      ignoreHTTPSErrors: true,
      viewport: { width: 1280, height: 800 },
      userAgent: FIREFOX_UA
    });
    const page2 = await ctx2.newPage();
    await page2.goto(`${origin}/sign-in`, { waitUntil: "domcontentloaded" });
    await paceAuth();
    const signIn2 = await apiJson(page2, "POST", "/api/auth/sign-in/email", {
      email: ownerEmail,
      password
    });
    assert.equal(signIn2.status, 200, `browser 2 sign-in failed: ${JSON.stringify(signIn2)}`);

    // Step 1: Browser 2 reads a chat (Look only); send, accept, new task each get 403.
    const chatRead = await apiJson(page2, "GET", `/api/agents/chats/${encodedChat}`);
    assert.equal(chatRead.status, 200);
    assert.equal(chatRead.body.level, "look");
    assert.equal(chatRead.body.can_send, false);

    const lookSend = await apiJson(page2, "POST", `/api/agents/chats/${encodedChat}/send`, {
      text: "Blocked Look send"
    });
    const lookAccept = await apiJson(page2, "POST", "/api/agents/tasks/FAKE-1/accept", {});
    const lookTask = await apiJson(
      page2,
      "POST",
      `/api/agents/spaces/${encodeURIComponent(spaceId)}/tasks`,
      { title: "Blocked", brief: "Blocked" }
    );
    for (const [label, resp] of [
      ["send", lookSend],
      ["accept", lookAccept],
      ["newTask", lookTask]
    ] as const) {
      assert.equal(resp.status, 403, `Look ${label} must be 403: ${JSON.stringify(resp)}`);
      assert.equal(resp.body.code, "device_approval_required");
      assert.equal(resp.body.level, "look");
    }
    result.step1LookRefusals = {
      send: lookSend.status,
      accept: lookAccept.status,
      newTask: lookTask.status
    };

    // UI proof of Look-only screens on desktop and phone viewports.
    await page2.goto(`${origin}/agents`, { waitUntil: "domcontentloaded" });
    await page2.getByText("Look only").first().waitFor({ state: "visible", timeout: 15_000 });
    await page2.screenshot({ path: join(shotsDir, "b2-1-look-spaces.png") });
    await openCoordinatorChat(page2, origin);
    await page2
      .getByText("This browser can read only")
      .waitFor({ state: "visible", timeout: 15_000 });
    assert.equal(await page2.locator("textarea").count(), 0, "Look chat hides composer textarea");
    await page2.screenshot({ path: join(shotsDir, "b2-2-look-chat-desktop.png") });
    await page2.setViewportSize({ width: 390, height: 844 });
    await delay(500);
    await page2.screenshot({ path: join(shotsDir, "b2-3-look-chat-phone.png") });
    await page2.setViewportSize({ width: 1280, height: 800 });

    // Step 2: Browser 2 clicks Ask to approve -> enters password -> Browser 1 approves with code.
    await page2.getByRole("button", { name: "Ask to approve" }).first().click();
    await page2.waitForURL(/\/settings\/devices/, { timeout: 15_000 });
    const closeChat = page2.locator("button.chat-unread-button");
    if ((await closeChat.getAttribute("aria-pressed")) === "true") await closeChat.click();
    const askDeviceBtn = page2.locator(".you-pane").getByRole("button", { name: "Ask to approve" });
    await askDeviceBtn.waitFor({ state: "visible", timeout: 15_000 });
    await paceAuth();
    await askDeviceBtn.click();
    await page2.locator("#device-password").fill(password);
    await page2.getByRole("dialog").getByRole("button", { name: "Ask to approve" }).click();
    await page2.getByText("Waiting for approval").waitFor({ state: "visible", timeout: 15_000 });
    const code2 = (await page2.locator(".jds-keycode").first().innerText()).replace(/\s+/g, "");
    assert.match(code2, /^\d{6}$/, `expected 6-digit code, got ${code2}`);
    await page2.screenshot({ path: join(shotsDir, "b2-4-waiting-code.png") });

    await page1.goto(`${origin}/settings/devices`, { waitUntil: "domcontentloaded" });
    await page1.getByText("Waiting for you").waitFor({ state: "visible", timeout: 15_000 });
    await page1.getByRole("button", { name: "Approve" }).first().click();
    await page1.getByRole("dialog").getByText("Approve this device?").waitFor({ state: "visible" });
    const shownCode1 = (
      await page1.getByRole("dialog").locator(".jds-keycode").innerText()
    ).replace(/\s+/g, "");
    assert.equal(shownCode1, code2, "Approval dialog code must match waiting browser");
    await page1.screenshot({ path: join(shotsDir, "b2-5-approve-dialog.png") });
    await page1.getByRole("button", { name: "Codes match, approve" }).click();
    await page1.getByText("Firefox on Linux").waitFor({ state: "visible", timeout: 15_000 });

    // Same send on Browser 2 works immediately with NO reload of sign-in.
    await delay(500);
    const talkSend = await apiJson(page2, "POST", `/api/agents/chats/${encodedChat}/send`, {
      text: markedText
    });
    assert.equal(talkSend.status, 200, `Approved send must succeed: ${JSON.stringify(talkSend)}`);
    result.step2ApprovedSend = talkSend.status;
    await openCoordinatorChat(page2, origin);
    await page2.locator("textarea").first().waitFor({ state: "visible", timeout: 15_000 });
    assert.equal(await page2.getByText("This browser can read only").count(), 0);
    await page2.screenshot({ path: join(shotsDir, "b2-6-talk-chat-unlocked.png") });

    // Step 3: Browser 1 removes Browser 2 -> next request gets 401; re-sign-in gets 403 on send.
    await page1.goto(`${origin}/settings/devices`, { waitUntil: "domcontentloaded" });
    const firefoxRow = page1.locator("li", { hasText: "Firefox on Linux" }).first();
    await firefoxRow.waitFor({ state: "visible", timeout: 15_000 });
    await firefoxRow.getByRole("button", { name: "Remove" }).click();
    await page1.getByRole("dialog").getByRole("button", { name: "Remove" }).click();
    await firefoxRow.waitFor({ state: "hidden", timeout: 15_000 });

    const afterRemove = await apiJson(page2, "GET", "/api/me");
    assert.equal(
      afterRemove.status,
      401,
      `Removed browser must get 401: ${JSON.stringify(afterRemove)}`
    );
    await paceAuth();
    const reSignIn = await apiJson(page2, "POST", "/api/auth/sign-in/email", {
      email: ownerEmail,
      password
    });
    assert.equal(reSignIn.status, 200, `Re-sign-in failed: ${JSON.stringify(reSignIn)}`);
    const postRevokeSend = await apiJson(page2, "POST", `/api/agents/chats/${encodedChat}/send`, {
      text: "Blocked after removal"
    });
    assert.equal(postRevokeSend.status, 403);
    assert.equal(postRevokeSend.body.code, "device_approval_required");
    result.step3AfterRemove = {
      nextRequest: afterRemove.status,
      reSignInSend: postRevokeSend.status
    };

    // Step 4: Raise a real permission request; Look sees read-only card; approved gets 403 drive_required on always_allow, then approves.
    await delay(4000);
    hc(
      "send",
      terminal,
      "Use your Bash tool to run exactly this command and nothing else: touch b2-ask-marker"
    );
    let askId = "";
    await until("open permission request", 120_000, async () => {
      const asksRes = await apiJson(page1, "GET", "/api/agents/asks");
      if (asksRes.status !== 200) return false;
      const asks = asksRes.body.asks as Array<{ id: string; text: string }>;
      const found = asks.find((a) => a.text.includes("b2-ask-marker"));
      if (!found) return false;
      askId = found.id;
      return true;
    });

    // Browser 2 (Look) sees ask card with no action buttons.
    await openCoordinatorChat(page2, origin);
    await page2
      .getByText("Answer from an approved device.")
      .waitFor({ state: "visible", timeout: 15_000 });
    assert.equal(await page2.locator('[data-action="approve-ask"]').count(), 0);
    await page2.screenshot({ path: join(shotsDir, "b2-7-look-ask-card.png") });

    // Browser 1 (Talk) tries always_allow -> refused with 403 drive_required.
    const alwaysAllow = await apiJson(
      page1,
      "POST",
      `/api/agents/asks/${encodeURIComponent(askId)}/answer`,
      { decision: "always_allow" }
    );
    assert.equal(
      alwaysAllow.status,
      403,
      `always_allow must be 403: ${JSON.stringify(alwaysAllow)}`
    );
    assert.equal(alwaysAllow.body.code, "drive_required");
    assert.equal(alwaysAllow.body.level, "talk");
    assert(
      !existsSync(join(scratchSpaceDir, "b2-ask-marker")),
      "always_allow must not run command"
    );

    // Browser 1 approves the request via the UI -> marker file appears on disk.
    await openCoordinatorChat(page1, origin);
    await page1
      .locator('[data-action="approve-ask"]')
      .first()
      .waitFor({ state: "visible", timeout: 20_000 });
    await page1.locator('[data-action="approve-ask"]').first().click();
    await until("approved ask command ran", 60_000, () =>
      existsSync(join(scratchSpaceDir, "b2-ask-marker"))
    );
    result.step4Ask = { alwaysAllow: alwaysAllow.status, approvedMarkerExists: true };

    // Step 5: Activity list shows Agent actions above Model calls with right device and no message text.
    const actResp = await apiJson(page1, "GET", "/api/me/activity");
    assert.equal(actResp.status, 200);
    assert(
      !JSON.stringify(actResp.body).includes("SECRET_LIVE_MARKER_825"),
      "message text leaked in activity API"
    );
    const agentActions = actResp.body.agentActions as Array<{ label: string; device: string }>;
    assert(
      agentActions.some((a) => a.label === "Sent a message" && a.device === "Firefox on Linux"),
      JSON.stringify(agentActions)
    );
    assert(
      agentActions.some((a) => a.label === "Answered a request" && a.device === "Chrome on Linux"),
      JSON.stringify(agentActions)
    );

    await page1.goto(`${origin}/settings/activity`, { waitUntil: "domcontentloaded" });
    await page1
      .locator('[data-agent-actions="true"]')
      .waitFor({ state: "visible", timeout: 15_000 });
    const activityDom = await page1.locator(".you-pane").innerText();
    assert(!activityDom.includes("SECRET_LIVE_MARKER_825"), "message text leaked in activity DOM");
    const actionsPos = activityDom.indexOf("Agent actions");
    const modelsPos = activityDom.indexOf("Model calls");
    assert(
      actionsPos >= 0 && modelsPos > actionsPos,
      "Agent actions must appear above Model calls"
    );
    await page1.screenshot({ path: join(shotsDir, "b2-8-activity-agent-actions.png") });
    result.step5ActivityCount = agentActions.length;

    // Step 6: Remove the last approved device, then restore approval with `moss-server devices approve`.
    await page1.goto(`${origin}/settings/devices`, { waitUntil: "domcontentloaded" });
    const chromeRow = page1.locator("li", { hasText: "Chrome on Linux" }).first();
    await chromeRow.waitFor({ state: "visible", timeout: 15_000 });
    await chromeRow.getByRole("button", { name: "Remove" }).click();
    await page1.getByRole("dialog").getByRole("button", { name: "Remove" }).click();
    await delay(1000);

    // Browser 2 requests approval (its session from Step 3 is fresh, so /request works directly).
    const req2 = await apiJson(page2, "POST", "/api/me/devices/request");
    assert.equal(req2.status, 200, `Step 6 request failed: ${JSON.stringify(req2)}`);
    assert.equal(
      req2.body.state,
      "pending",
      "Must not auto-approve as first after first was removed"
    );
    const serverCode = req2.body.code as string;
    assert.match(serverCode, /^\d{6}$/);

    const cliOut = execFileSync(
      serverBinary,
      ["devices", "approve", "--account", ownerEmail, "--code", serverCode, "--instance", out],
      { encoding: "utf8" }
    );
    const restoredSend = await apiJson(page2, "POST", `/api/agents/chats/${encodedChat}/send`, {
      text: "Restored via server command"
    });
    assert.equal(
      restoredSend.status,
      200,
      `Send after server command failed: ${JSON.stringify(restoredSend)}`
    );
    const actAfterCli = await apiJson(page2, "GET", "/api/me/activity");
    const actionsAfterCli = actAfterCli.body.agentActions as Array<{
      label: string;
      device: string;
    }>;
    assert(
      actionsAfterCli.some((a) => a.label === "Approved a device" && a.device === "Server command"),
      JSON.stringify(actionsAfterCli)
    );
    result.step6ServerCommand = { cliOut: cliOut.trim(), restoredSend: restoredSend.status };

    console.log("B2_LIVE_RESULT " + JSON.stringify(result, null, 2));
    await ctx1.close();
    await ctx2.close();
  } finally {
    await browser.close();
  }
} catch (error) {
  if (terminal) {
    try {
      console.log("B2_LIVE coordinator screen at failure:\n" + hc("read", terminal));
    } catch {
      // already gone
    }
  }
  throw error;
} finally {
  try {
    execFileSync("hc", ["server", "stop"], { env: isolatedHerdrEnv, stdio: "ignore" });
  } catch {
    // already stopped
  }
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
