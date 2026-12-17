/**
 * Settings / You, Assistant and Alerts, on a real Rust server and a disposable database.
 * Use verify-gate.
 *
 * Proves each save through the real screen settles into its saved line, that the saved name and
 * the person's own instructions reach a real chat reply from the next message, and that one
 * person's assistant settings never reach another's chat. The chat runs the real runner and the
 * real Claude CLI on its cheapest model. No request interception or rewriting.
 *
 * ASSISTANT_SERVER   built moss-server (release)
 * ASSISTANT_BIN      folder with release moss-runner and moss-tool-gateway
 * ASSISTANT_WEB      web bundle (wasm, CSS, index.html)
 * ASSISTANT_OUT      scratch folder; screenshots land in ASSISTANT_OUT/shots
 * ASSISTANT_RUNNER   short scratch folder for the runner socket (not under /tmp)
 * ASSISTANT_CLAUDE   the Claude CLI; it signs in with the current home folder
 */
import assert from "node:assert/strict";
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { randomUUID } from "node:crypto";
import {
  closeSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  realpathSync,
  rmSync,
  writeFileSync
} from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { once } from "node:events";
import { setTimeout as delay } from "node:timers/promises";
import { chromium, request, type Locator, type Page } from "@playwright/test";
import pg from "pg";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use scripts/run-gate.sh");
const serverBinary = process.env.ASSISTANT_SERVER!;
const bin = process.env.ASSISTANT_BIN!;
const web = process.env.ASSISTANT_WEB!;
const claude = process.env.ASSISTANT_CLAUDE!;
assert(serverBinary && existsSync(serverBinary), "ASSISTANT_SERVER names a built moss-server");
assert(bin && existsSync(join(bin, "moss-runner")), "ASSISTANT_BIN holds moss-runner");
assert(web && existsSync(join(web, "index.html")), "ASSISTANT_WEB names a built web bundle");
assert(claude && existsSync(claude), "ASSISTANT_CLAUDE names the Claude CLI");
const base = process.env.ASSISTANT_OUT!;
assert(base, "ASSISTANT_OUT names a scratch folder");
assert(process.env.ASSISTANT_RUNNER, "ASSISTANT_RUNNER names a short scratch folder");
mkdirSync(base, { recursive: true });
const out = mkdtempSync(join(base, "run-"));
const shots = join(base, "shots");
mkdirSync(shots, { recursive: true });
const runnerDir = mkdtempSync(join(process.env.ASSISTANT_RUNNER, "r-"));
const tmpHome = realpathSync(mkdtempSync(join(base, "tmp-")));

const urls = getMossDatabaseUrls();
const port = execFileSync("devports", ["claim", `js695-assistant-${process.pid}`], {
  encoding: "utf8"
}).trim();
const origin = `https://localhost:${port}`;
const password = "temporary-assistant-fixture-695-password";
const root = new pg.Client({ connectionString: urls.bootstrap });
const admin = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
const member = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
const anonymous = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
execFileSync(
  "openssl",
  [
    "req",
    "-x509",
    "-newkey",
    "rsa:2048",
    "-nodes",
    "-days",
    "1",
    "-subj",
    "/CN=localhost",
    "-addext",
    "subjectAltName=DNS:localhost",
    "-keyout",
    join(out, "key.pem"),
    "-out",
    join(out, "certificate.pem")
  ],
  { stdio: "ignore" }
);
writeFileSync(
  join(out, "credentials.json"),
  JSON.stringify({
    app_url: urls.app,
    auth_url: urls.auth,
    auth_secret: "disposable-assistant-signing-fixture-695",
    connector_key: "cd".repeat(32)
  }),
  { mode: 0o600 }
);
writeFileSync(
  join(out, "network.json"),
  JSON.stringify({
    listen: `127.0.0.1:${port}`,
    origins: [origin],
    sharing: false,
    certificate: join(out, "certificate.pem"),
    private_key: join(out, "key.pem"),
    credentials: join(out, "credentials.json")
  }),
  { mode: 0o600 }
);
const modules = join(out, "modules.json");
writeFileSync(
  modules,
  JSON.stringify({
    data: join(out, "data"),
    migrations_url: urls.bootstrap,
    producer_url: urls.app,
    worker_url: urls.worker,
    connector_key: "cd".repeat(32),
    ai_key: "ef".repeat(32)
  }),
  { mode: 0o600 }
);

let server: ChildProcess | undefined;
let runner: ChildProcess | undefined;
async function start(withRunner: boolean) {
  const args = ["serve", "--instance", out, "--web", web, "--modules", modules];
  if (withRunner) args.push("--runner", runnerDir);
  const log = openSync(join(out, "server.log"), "a", 0o600);
  server = spawn(serverBinary, args, {
    stdio: ["ignore", log, log],
    env: { PATH: process.env.PATH }
  });
  closeSync(log);
  for (let attempt = 0; ; attempt++) {
    assert(attempt < 240 && server.exitCode === null, "Rust server startup");
    try {
      if ((await anonymous.get("/api/hello")).status() === 200) return;
    } catch (error) {
      if (attempt === 239) throw error;
    }
    await delay(250);
  }
}
async function stop(p?: ChildProcess) {
  if (p && p.exitCode === null && p.signalCode === null) {
    const ended = once(p, "exit");
    p.kill("SIGTERM");
    await Promise.race([ended, delay(10_000)]);
  }
}

const headers = { origin };
const failures: string[] = [];
function check(ok: boolean, label: string) {
  console.log(`${ok ? "PASS" : "FAIL"}: ${label}`);
  if (!ok) failures.push(label);
}

let connected = false;
let browser: Awaited<ReturnType<typeof chromium.launch>> | undefined;
try {
  await root.connect();
  connected = true;
  await start(false);

  // The first account is the owner and administrator. The member is added inside
  // PostgreSQL with a copy of the disposable hash, so no credential leaves the database.
  const signup = await admin.post("/api/auth/sign-up/email", {
    headers,
    data: { email: "assistant-admin@example.test", name: "Ada", password }
  });
  assert.equal(signup.status(), 200, "owner sign-up");
  const adminId = (await signup.json()).user.id as string;
  const memberId = randomUUID();
  await root.query(
    "INSERT INTO app.users(id,name,email,email_verified,created_at,updated_at,is_instance_admin,status) VALUES($1,'Basil','assistant-member@example.test',false,now(),now(),false,'active')",
    [memberId]
  );
  await root.query(
    "INSERT INTO app.auth_accounts(id,account_id,provider_id,user_id,password,created_at,updated_at) SELECT $1::uuid,$2::uuid::text,'credential',$2::uuid,password,now(),now() FROM app.auth_accounts WHERE user_id=$3 AND provider_id='credential'",
    [randomUUID(), memberId, adminId]
  );
  const signin = await member.post("/api/auth/sign-in/email", {
    headers,
    data: { email: "assistant-member@example.test", password }
  });
  assert.equal(signin.status(), 200, "member sign-in");
  await stop(server);

  // Both people chat through the real runner and the real Claude CLI.
  writeFileSync(
    join(out, "runner.json"),
    JSON.stringify({
      root: runnerDir,
      gateway_bin: join(bin, "moss-tool-gateway"),
      confine_bin: null,
      accounts: Object.fromEntries(
        [adminId, memberId].map((id) => [
          id,
          {
            kind: "claude",
            program: claude,
            sign_in_home: homedir(),
            person_home: true,
            model: "claude-haiku-5-5"
          }
        ])
      )
    }),
    { mode: 0o600 }
  );
  const runnerLog = openSync(join(out, "runner.log"), "a", 0o600);
  runner = spawn(join(bin, "moss-runner"), [join(out, "runner.json")], {
    stdio: ["ignore", "ignore", runnerLog],
    env: { ...process.env, TMPDIR: tmpHome }
  });
  closeSync(runnerLog);
  for (let i = 0; i < 100 && !existsSync(join(runnerDir, "runner.sock")); i++) await delay(200);
  assert(existsSync(join(runnerDir, "runner.sock")), "runner socket");
  await start(true);

  // 1. The server keeps each person to their own assistant and alert settings.
  const tooLong = await member.put("/api/me/assistant", {
    headers,
    data: { name: "x".repeat(81) }
  });
  check(
    tooLong.status() === 400 &&
      (await tooLong.json()).error === "Name is too long. Use 80 characters or fewer.",
    "server refuses an 81-character assistant name"
  );
  const aimed = await member.put("/api/me/assistant", {
    headers,
    data: { name: "Taken", userId: adminId }
  });
  check(aimed.status() === 400, `assistant save refuses a target id (${aimed.status()})`);
  const badLevel = await member.put("/api/me/notification-sensitivity", {
    headers,
    data: { sensitivity: "loud" }
  });
  check(badLevel.status() === 400, "server refuses an unknown alert level");

  // The digest schedule saves in the shape the Alerts screen sends. A throwaway server has no
  // email account, so the digest itself stays off.
  const digestBody = {
    digest: {
      enabled: false,
      cadence: "weekly",
      scheduleMetadata: { targetTime: "07:30", timezone: "Europe/London", dayOfWeek: 3 }
    }
  };
  const digestPut = await member.put("/api/me/notification-digest-preference", {
    headers,
    data: digestBody
  });
  const digest = (await (
    await member.get("/api/me/notification-digest-preference", { headers })
  ).json()) as {
    digest: {
      cadence: string;
      available: boolean;
      unavailableReason: string | null;
      scheduleMetadata: { targetTime: string; timezone: string; dayOfWeek?: number };
    };
  };
  check(
    digestPut.status() === 200 &&
      digest.digest.cadence === "weekly" &&
      digest.digest.scheduleMetadata.targetTime === "07:30" &&
      digest.digest.scheduleMetadata.timezone === "Europe/London" &&
      digest.digest.scheduleMetadata.dayOfWeek === 3,
    `digest schedule round-trips in the screen's shape (${digestPut.status()})`
  );
  console.log(
    `digest available=${digest.digest.available} reason=${digest.digest.unavailableReason}`
  );

  // The administrator turns auto-approve on for the server and allows the member.
  const instance = await admin.put("/api/admin/yolo/instance", {
    headers,
    data: { enabled: true }
  });
  const allow = await admin.put(`/api/admin/yolo/users/${memberId}`, {
    headers,
    data: { allowed: true }
  });
  assert(instance.ok() && allow.ok(), "administrator allows auto-approve for the member");

  // 2. The real screen.
  browser = await chromium.launch({ args: ["--no-sandbox", "--force-prefers-reduced-motion"] });
  const signIn = async (page: Page, email: string) => {
    await page.goto(origin + "/sign-in");
    await page.getByLabel("Email", { exact: true }).fill(email);
    await page.getByLabel("Password", { exact: true }).fill(password);
    await page.getByRole("button", { name: "Sign in", exact: true }).click();
    await page.waitForURL((url) => !url.pathname.startsWith("/sign-in"), {
      waitUntil: "commit",
      timeout: 60_000
    });
    await page
      .locator("button[aria-haspopup=menu]")
      .first()
      .waitFor({ state: "attached", timeout: 60_000 });
  };
  const open = async (page: Page, path: string, heading: string) => {
    await page.goto(origin + path);
    await page.locator(".settings-frame").waitFor();
    await page
      .locator(".settings-pane")
      .getByRole("heading", { name: heading, exact: true })
      .first()
      .waitFor({ timeout: 30_000 });
  };
  const watch = (page: Page, who: string) =>
    page.on("pageerror", (e) =>
      check(false, `${who} page has no script error (${e.message.slice(0, 200)})`)
    );
  const shot = async (target: Page | Locator, name: string) => {
    await target.screenshot({ path: join(shots, `${name}.png`) });
  };
  // A save shows what changed, then settles into "Saved" with the time.
  const settles = async (page: Page, row: Locator, done: string, label: string) => {
    const line = row.locator(".jds-action-status");
    try {
      await line.filter({ hasText: done }).first().waitFor({ timeout: 15_000 });
      await row
        .locator(".jds-action-status--settled", { hasText: /Saved/ })
        .first()
        .waitFor({ timeout: 15_000 });
      const text = (await line.first().innerText()).replace(/\s+/g, " ").trim();
      check(/^Saved \d{1,2}:\d{2}/.test(text), `${label} settles into "${text}"`);
    } catch {
      check(false, `${label} settles (${(await line.allInnerTexts()).join(" | ")})`);
      await page.screenshot({ path: join(out, `failed-${label.replace(/\W+/g, "-")}.png`) });
    }
  };
  const row = (page: Page, label: string) =>
    page.locator(".you-row").filter({ has: page.locator(".you-row__label", { hasText: label }) });
  const section = (page: Page, title: string) =>
    page
      .locator(".you-section")
      .filter({ has: page.getByRole("heading", { name: title, exact: true }) });
  const openChat = async (page: Page) => {
    if (
      !(await page
        .getByRole("button", { name: "Open conversations" })
        .isVisible()
        .catch(() => false))
    ) {
      await page.getByRole("button", { name: /^Chat with/ }).click();
    }
    await page.getByRole("button", { name: "Open conversations" }).waitFor({ timeout: 30_000 });
  };
  // Sends through the drawer and returns the reply's text once the turn settles.
  const ask = async (page: Page, text: string) => {
    const before = await page.locator(".chatd__body").innerText();
    await page.getByRole("textbox", { name: /^Message/ }).fill(text);
    await page.getByRole("button", { name: "Send", exact: true }).click();
    for (let i = 0; i < 120; i++) {
      await delay(1000);
      const thread = (await (await page.request.get(origin + "/api/chat/thread")).json()) as {
        running: boolean;
        messages: { role: string; text: string; failed: boolean }[];
      };
      const last = thread.messages.at(-1);
      if (!thread.running && last?.role === "assistant") {
        await page
          .locator(".chatd__body")
          .filter({ hasText: last.text.split("\n")[0]!.slice(0, 40) })
          .waitFor({ timeout: 15_000 })
          .catch(() => undefined);
        check(!last.failed, `chat turn "${text}" succeeds`);
        return last.text;
      }
    }
    check(false, `chat turn "${text}" settles (${before.length})`);
    return "";
  };

  // The member's settings first, so the owner's later rename has another person to miss.
  const memberContext = await browser.newContext({
    ignoreHTTPSErrors: true,
    viewport: { width: 1440, height: 900 },
    colorScheme: "light"
  });
  const memberPage = await memberContext.newPage();
  watch(memberPage, "member");
  await signIn(memberPage, "assistant-member@example.test");
  await open(memberPage, "/settings/assistant", "Assistant");
  const approvals = row(memberPage, "Auto-approve actions");
  await approvals.locator(".jds-switch").click();
  const dialog = memberPage.getByRole("dialog", { name: "Turn on auto-approve?" });
  await dialog.waitFor({ timeout: 15_000 });
  await shot(memberPage, "assistant-auto-approve-asks");
  await dialog.getByRole("button", { name: "Turn on", exact: true }).click();
  await settles(memberPage, approvals, "Auto-approve on", "personal auto-approve");
  const memberYolo = (await (await member.get("/api/me/yolo", { headers })).json()) as {
    self: { enabled: boolean; active: boolean };
  };
  check(
    memberYolo.self.enabled && memberYolo.self.active,
    "member's auto-approve is on and active"
  );
  await shot(section(memberPage, "Approvals"), "assistant-auto-approve-saved");
  await memberPage.goto(origin + "/settings/ai");
  await memberPage.locator(".settings-pane .jds-brief").first().waitFor({ timeout: 30_000 });
  check(
    (await memberPage.getByLabel("Auto-approve actions", { exact: true }).count()) === 0,
    "Settings / AI no longer shows the personal auto-approve switch"
  );

  // Alerts.
  await open(memberPage, "/settings/alerts", "Alerts");
  const level = row(memberPage, "How often Moss speaks up");
  await level.getByRole("button", { name: "Proactive", exact: true }).click();
  await settles(memberPage, level, "Alert level saved", "alert level");
  check(
    (await (await member.get("/api/me/notification-sensitivity", { headers })).json())
      .sensitivity === "proactive",
    "alert level is saved on the server"
  );
  const digestRow = row(memberPage, "Email digest");
  await digestRow.locator(".jds-caption").first().waitFor({ timeout: 15_000 });
  check(
    (await digestRow.getByLabel("Email digest", { exact: true }).isDisabled()) &&
      (await digestRow.innerText()).includes("Connect an email account first."),
    "digest switch is off with its reason when no email account is connected"
  );
  await shot(memberPage.locator(".you-pane"), "alerts-level-saved");
  await memberPage.reload();
  await level.locator("button[aria-pressed=true]").waitFor({ timeout: 30_000 });
  check(
    (await level
      .getByRole("button", { name: "Proactive", exact: true })
      .getAttribute("aria-pressed")) === "true",
    "alert level survives a reload"
  );

  // The owner chats as Moss, renames the assistant and adds an instruction, then chats again
  // in the same conversation. The rename must reach the session that already started.
  const adminContext = await browser.newContext({
    ignoreHTTPSErrors: true,
    viewport: { width: 1440, height: 900 },
    colorScheme: "light"
  });
  const adminPage = await adminContext.newPage();
  watch(adminPage, "administrator");
  await signIn(adminPage, "assistant-admin@example.test");
  await adminPage.goto(origin + "/");
  await openChat(adminPage);
  const first = await ask(adminPage, "What is your name? Reply with only your name.");
  console.log(`reply before rename: ${JSON.stringify(first.slice(0, 200))}`);
  check(/Moss/.test(first) && !/Juniper/.test(first), "before the rename the assistant is Moss");

  await open(adminPage, "/settings/assistant", "Assistant");
  await adminPage
    .waitForFunction(
      () =>
        (document.querySelector("#you-assistant-name") as HTMLInputElement | null)?.value === "Moss"
    )
    .catch(() => undefined);
  const nameRow = row(adminPage, "Assistant name");
  await adminPage.locator("#you-assistant-name").fill("Juniper");
  await nameRow.getByRole("button", { name: "Save", exact: true }).click();
  await settles(adminPage, nameRow, "Name saved", "assistant name");
  const answers = row(adminPage, "Answers");
  await answers.getByRole("button", { name: "Brief", exact: true }).click();
  await settles(adminPage, answers, "Answer length saved", "answer length");
  await shot(section(adminPage, "Name and voice"), "assistant-name-saved");
  const own = row(adminPage, "Your instructions");
  await adminPage.locator("#you-instructions").fill("End every reply with the word PINE.");
  await own.getByRole("button", { name: "Save", exact: true }).click();
  await settles(adminPage, own, "Instructions saved", "own instructions");
  await row(adminPage, "What Moss is told").getByRole("button", { name: "Show" }).click();
  const told = adminPage.locator("#you-told");
  await told.filter({ hasText: "You are Juniper" }).waitFor({ timeout: 30_000 });
  const toldText = await told.innerText();
  check(
    toldText.startsWith("You are Juniper, Ada's personal assistant."),
    "What Moss is told shows the new name"
  );
  check(
    toldText.includes("Answer as briefly as you can."),
    "What Moss is told shows the answer length"
  );
  check(!toldText.includes("PINE"), "the read-only text holds Moss's part only");
  await shot(section(adminPage, "Standing instructions"), "assistant-instructions-saved");

  // The chat labels pick up the name when the page loads.
  await adminPage.goto(origin + "/");
  await openChat(adminPage);
  check(
    (await adminPage.getByRole("textbox", { name: "Message Juniper" }).count()) === 1,
    "the chat box is labelled with the new name"
  );
  const second = await ask(adminPage, "What is your name? Reply with only your name.");
  console.log(`reply after rename: ${JSON.stringify(second.slice(0, 200))}`);
  check(/Juniper/.test(second), "after the rename the reply uses the new name");
  check(/PINE/.test(second), "the reply follows the person's own instruction");
  await shot(adminPage.locator(".chatd").first(), "chat-reply-new-name");

  // The member's chat never sees the owner's name or instruction.
  await memberPage.goto(origin + "/");
  await openChat(memberPage);
  check(
    (await memberPage.getByRole("textbox", { name: "Message Moss" }).count()) === 1,
    "the member's chat box keeps Moss"
  );
  const memberReply = await ask(memberPage, "What is your name? Reply with only your name.");
  console.log(`member reply: ${JSON.stringify(memberReply.slice(0, 200))}`);
  check(
    !/Juniper/.test(memberReply) && !/PINE/.test(memberReply),
    "the member's chat has neither the owner's name nor instruction"
  );
  const memberAssistant = await (await member.get("/api/me/assistant", { headers })).json();
  check(
    memberAssistant.name === "Moss" && !memberAssistant.instructions,
    "the member's assistant settings are untouched"
  );

  // Phone width.
  const phoneContext = await browser.newContext({
    ignoreHTTPSErrors: true,
    viewport: { width: 390, height: 844 },
    colorScheme: "light"
  });
  const phone = await phoneContext.newPage();
  watch(phone, "phone");
  await signIn(phone, "assistant-admin@example.test");
  for (const [path, heading, name] of [
    ["/settings/assistant", "Assistant", "assistant-phone"],
    ["/settings/alerts", "Alerts", "alerts-phone"]
  ] as const) {
    await open(phone, path, heading);
    check(
      await phone.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
      `phone ${heading} fits the screen`
    );
    await shot(phone, name);
  }
} finally {
  await browser?.close();
  await stop(server);
  await stop(runner);
  if (connected) await root.end();
  await Promise.all([admin.dispose(), member.dispose(), anonymous.dispose()]);
  execFileSync("devports", ["release", port], { stdio: "ignore" });
  rmSync(runnerDir, { recursive: true, force: true });
  rmSync(tmpHome, { recursive: true, force: true });
}
if (failures.length) {
  console.log(`FAILED ${failures.length}: ${failures.join("; ")}`);
  process.exit(1);
}
console.log("assistant-alerts-live PASS");
