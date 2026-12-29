/**
 * Settings / You, Activity and What's new, and This server / Server log, on a real Rust server
 * and a disposable database. Use verify-gate.
 *
 * Proves a real chat turn shows up in the person's own Activity and nobody else's, that the
 * server log names who signed in, changed a setting and when the server was updated without
 * carrying private content, that a member is refused the server log, and that What's new reads
 * the notes shipped with the server. The chat runs the real runner and the real Claude CLI on its
 * cheapest model. No request interception or rewriting.
 *
 * ACTIVITY_SERVER   built moss-server (release)
 * ACTIVITY_BIN      folder with release moss-runner and moss-tool-gateway
 * ACTIVITY_WEB      web bundle (wasm, CSS, index.html)
 * ACTIVITY_OUT      scratch folder; screenshots land in ACTIVITY_OUT/shots
 * ACTIVITY_RUNNER   short scratch folder for the runner socket (not under /tmp)
 * ACTIVITY_CLAUDE   the Claude CLI; it signs in with the current home folder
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
  readFileSync,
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
const serverBinary = process.env.ACTIVITY_SERVER!;
const bin = process.env.ACTIVITY_BIN!;
const web = process.env.ACTIVITY_WEB!;
const claude = process.env.ACTIVITY_CLAUDE!;
assert(serverBinary && existsSync(serverBinary), "ACTIVITY_SERVER names a built moss-server");
assert(bin && existsSync(join(bin, "moss-runner")), "ACTIVITY_BIN holds moss-runner");
assert(web && existsSync(join(web, "index.html")), "ACTIVITY_WEB names a built web bundle");
assert(claude && existsSync(claude), "ACTIVITY_CLAUDE names the Claude CLI");
const base = process.env.ACTIVITY_OUT!;
assert(base, "ACTIVITY_OUT names a scratch folder");
assert(process.env.ACTIVITY_RUNNER, "ACTIVITY_RUNNER names a short scratch folder");
mkdirSync(base, { recursive: true });
const out = mkdtempSync(join(base, "run-"));
const shots = join(base, "shots");
mkdirSync(shots, { recursive: true });
const runnerRoot = process.env.ACTIVITY_RUNNER!;
const runnerDirs: string[] = [];
let runnerDir = "";
const tmpHome = realpathSync(mkdtempSync(join(base, "tmp-")));

const urls = getMossDatabaseUrls();
const port = execFileSync("devports", ["claim", `js701-activity-${process.pid}`], {
  encoding: "utf8"
}).trim();
const origin = `https://localhost:${port}`;
const password = "temporary-activity-fixture-701-password";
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
    auth_secret: "disposable-activity-signing-fixture-701",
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
// Meetings needs a database address for its install; this stand-in hands it over.
const dbProgram = join(out, "moss-db-stand-in.sh");
writeFileSync(dbProgram, `#!/bin/sh\necho '${JSON.stringify({ install_url: urls.bootstrap })}'\n`, {
  mode: 0o700
});

let server: ChildProcess | undefined;
let runner: ChildProcess | undefined;
async function start(withRunner: boolean) {
  const args = ["serve", "--instance", out, "--web", web, "--modules", modules];
  if (withRunner) args.push("--runner", runnerDir);
  const log = openSync(join(out, "server.log"), "a", 0o600);
  server = spawn(serverBinary, args, {
    stdio: ["ignore", log, log],
    env: { PATH: process.env.PATH, MOSS_DB_PROGRAM: dbProgram }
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
// Installs Meetings the way an administrator does on the Modules screen: review, then install.
async function installMeetings() {
  const step = async (path: string, data?: object) => {
    const reply = data ? await admin.post(path, { headers, data }) : await admin.get(path);
    assert([200, 202].includes(reply.status()), `${path}: ${reply.status()} ${await reply.text()}`);
    return (await reply.json()) as { id: string; stage: string };
  };
  const settle = async (id: string, done: (stage: string) => boolean) => {
    for (let attempt = 0; attempt < 240; attempt++) {
      const operation = await step(`/api/modules/operations/${id}`);
      if (done(operation.stage)) return operation.stage;
      await delay(1_000);
    }
    throw new Error("Meetings install did not settle");
  };
  // The list answers 503 until the first-start install has finished.
  let catalog = await admin.get("/api/modules/catalog-view");
  for (let attempt = 0; catalog.status() === 503 && attempt < 90; attempt++) {
    await delay(2_000);
    catalog = await admin.get("/api/modules/catalog-view");
  }
  assert.equal(catalog.status(), 200, `module catalog: ${await catalog.text()}`);
  const listed = (await catalog.json()) as { modules: { id: string; source: string }[] };
  const meetings = listed.modules.find((m) => m.id === "meetings");
  assert(meetings, "Meetings is in the module catalog");
  const reviewed = await step("/api/modules/review", {
    module: "meetings",
    source: meetings.source
  });
  assert.equal(
    await settle(reviewed.id, (stage) => stage !== "queued" && stage !== "checking"),
    "reviewed"
  );
  const started = await step(`/api/modules/operations/${reviewed.id}/execute`, { approve: true });
  assert.equal(
    await settle(started.id, (stage) => stage === "succeeded" || stage === "failed"),
    "succeeded",
    "Meetings installs"
  );
}
async function stop(p?: ChildProcess) {
  if (p && p.exitCode === null && p.signalCode === null) {
    const ended = once(p, "exit");
    p.kill("SIGTERM");
    await Promise.race([ended, delay(10_000)]);
  }
}

// The runner serves one person per AI sign-in, so each person's chat gets its own runner.
async function startRunner(person: string) {
  runnerDir = mkdtempSync(join(runnerRoot, "r-"));
  runnerDirs.push(runnerDir);
  writeFileSync(
    join(out, "runner.json"),
    JSON.stringify({
      root: runnerDir,
      gateway_bin: join(bin, "moss-tool-gateway"),
      confine_bin: null,
      accounts: {
        [person]: {
          kind: "claude",
          program: claude,
          sign_in_home: homedir(),
          person_home: true,
          model: "claude-haiku-5-5"
        }
      }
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
}

const headers = { origin };
const failures: string[] = [];
function check(ok: boolean, label: string) {
  console.log(`${ok ? "PASS" : "FAIL"}: ${label}`);
  if (!ok) failures.push(label);
}
type Calls = { items: { label: string; model: string; durationMs: number | null }[] };
type Log = { items: { text: string; at: string }[] };
type Notes = { version: string; groups: { label: string; items: { title: string }[] }[] };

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
    data: { email: "activity-admin@example.test", name: "Ada", password }
  });
  assert.equal(signup.status(), 200, "owner sign-up");
  const adminId = (await signup.json()).user.id as string;
  const memberId = randomUUID();
  await root.query(
    "INSERT INTO app.users(id,name,email,email_verified,created_at,updated_at,is_instance_admin,status) VALUES($1,'Basil','activity-member@example.test',false,now(),now(),false,'active')",
    [memberId]
  );
  await root.query(
    "INSERT INTO app.auth_accounts(id,account_id,provider_id,user_id,password,created_at,updated_at) SELECT $1::uuid,$2::uuid::text,'credential',$2::uuid,password,now(),now() FROM app.auth_accounts WHERE user_id=$3 AND provider_id='credential'",
    [randomUUID(), memberId, adminId]
  );
  const signin = await member.post("/api/auth/sign-in/email", {
    headers,
    data: { email: "activity-member@example.test", password }
  });
  assert.equal(signin.status(), 200, "member sign-in");
  await stop(server);

  // The server recorded its version on the first start. An older recorded version makes the
  // next start an update, the same way a real install of a new build finds it.
  const version = readFileSync(join(out, "last-version"), "utf8").trim();
  check(version.length > 0, `the server recorded its running version (${version})`);
  writeFileSync(join(out, "last-version"), "0.0.1");

  // The owner chats through the real runner and the real Claude CLI.
  await startRunner(adminId);
  await start(true);

  // A server setting change for the log.
  const instance = await admin.put("/api/admin/yolo/instance", {
    headers,
    data: { enabled: true }
  });
  assert(instance.ok(), "administrator turns auto-approve on for the server");
  await installMeetings();

  // 1. The server keeps the log to administrators and each person's activity to themselves.
  const refused = await member.get("/api/admin/server-log", { headers });
  check(refused.status() === 403, `a member is refused the server log (${refused.status()})`);
  const badFilter = await member.get("/api/me/activity?show=everyone", { headers });
  check(badFilter.status() === 400, "activity refuses an unknown filter");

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
  const navLink = (page: Page, label: string) =>
    page.locator(".settings-frame").getByRole("link", { name: label, exact: true });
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
  const ask = async (page: Page, text: string) => {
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
        check(!last.failed, `chat turn "${text}" succeeds`);
        return last.text;
      }
    }
    check(false, `chat turn "${text}" settles`);
    return "";
  };

  const context = (width: number, height: number) =>
    browser!.newContext({
      ignoreHTTPSErrors: true,
      viewport: { width, height },
      colorScheme: "light"
    });

  // The owner signs in through the screen and asks one real question.
  const adminPage = await (await context(1440, 900)).newPage();
  watch(adminPage, "administrator");
  await signIn(adminPage, "activity-admin@example.test");
  await adminPage.goto(origin + "/");
  await openChat(adminPage);
  const reply = await ask(adminPage, "Reply with only the word ACORN.");
  console.log(`reply: ${JSON.stringify(reply.slice(0, 120))}`);

  // Activity, as the owner.
  const ownCalls = (await (await admin.get("/api/me/activity", { headers })).json()) as Calls;
  const chatLine = ownCalls.items.find((c) => c.label === "Chat answer");
  check(Boolean(chatLine), `the owner's chat turn is in their activity (${ownCalls.items.length})`);
  check(
    /^claude-haiku/.test(chatLine?.model ?? "") && (chatLine?.durationMs ?? 0) > 0,
    `the chat line names the model and its time (${chatLine?.model}, ${chatLine?.durationMs} ms)`
  );
  check(
    !JSON.stringify(ownCalls).includes("ACORN"),
    "activity carries no words of the question or answer"
  );
  await open(adminPage, "/settings/activity", "Activity");
  const items = adminPage.locator(".settings-pane .jds-rows > li");
  await items.first().waitFor({ timeout: 30_000 });
  const firstLine = (await items.first().innerText()).replace(/\s+/g, " ").trim();
  check(
    /^Chat answer .*claude-haiku\S* · \d+(\.\d)? (s|ms)$/.test(firstLine),
    `the Activity screen shows the chat line ("${firstLine}")`
  );
  await shot(adminPage.locator(".you-pane"), "admin-activity");
  const jobs = (await (await admin.get("/api/me/activity?show=jobs", { headers })).json()) as Calls;
  check(
    jobs.items.every((c) => c.label !== "Chat answer"),
    `the Jobs filter leaves out chat answers (${jobs.items.length} jobs)`
  );
  await adminPage.getByRole("button", { name: "Jobs", exact: true }).click();
  await adminPage
    .locator(".settings-pane")
    .locator(jobs.items.length ? ".jds-rows > li" : ".jds-empty")
    .first()
    .waitFor({ timeout: 15_000 });
  check(
    !(await adminPage.locator(".settings-pane").innerText()).includes("Chat answer"),
    "the Jobs screen shows no chat answer"
  );
  await shot(adminPage.locator(".you-pane"), "admin-activity-jobs");

  // Server log, as the owner.
  const log = (await (await admin.get("/api/admin/server-log", { headers })).json()) as Log;
  const lines = log.items.map((e) => e.text);
  console.log(`server log: ${JSON.stringify(lines)}`);
  for (const expected of [
    "Ada created an account",
    "Basil signed in",
    "Ada signed in",
    "Ada turned on auto-approve for this server",
    `Moss updated to ${version}`
  ]) {
    check(lines.includes(expected), `the server log says "${expected}"`);
  }
  check(
    lines.some((line) => /^Ada installed Meetings \d+\.\d+\.\d+/.test(line)),
    "the server log says Ada installed Meetings with its version"
  );
  const raw = JSON.stringify(log);
  check(
    !raw.includes("@example.test") && !raw.includes(password) && !raw.includes("ACORN"),
    "the server log carries no email address, password or chat words"
  );
  check(
    (await navLink(adminPage, "Server log").count()) === 1,
    "the owner's list shows Server log"
  );
  await open(adminPage, "/settings/log", "Server log");
  await adminPage.locator(".settings-pane .jds-rows > li").first().waitFor({ timeout: 30_000 });
  const shown = await adminPage.locator(".settings-pane .jds-rows__title").allInnerTexts();
  check(shown.includes("Basil signed in"), "the Server log screen lists the events");
  await shot(adminPage.locator(".you-pane"), "admin-server-log");

  // What's new, as the owner.
  const notes = (await (await admin.get("/api/whats-new", { headers })).json()) as Notes;
  check(
    notes.version === version && notes.groups.length > 0 && notes.groups[0]!.items.length > 0,
    `What's new reads the shipped notes (${notes.groups.length} dates)`
  );
  await open(adminPage, "/settings/whatsnew", "What's new");
  await adminPage
    .locator(".settings-pane")
    .getByRole("heading", { name: notes.groups[0]!.label, exact: true })
    .waitFor({ timeout: 30_000 });
  check(true, `What's new opens on the newest date (${notes.groups[0]!.label})`);
  await shot(adminPage.locator(".you-pane"), "admin-whats-new");

  // The member: empty activity until they chat, no server log, the same What's new.
  const memberPage = await (await context(1440, 900)).newPage();
  watch(memberPage, "member");
  await signIn(memberPage, "activity-member@example.test");
  const memberCalls = (await (await member.get("/api/me/activity", { headers })).json()) as Calls;
  check(memberCalls.items.length === 0, "the member does not see the owner's chat");
  await open(memberPage, "/settings/activity", "Activity");
  await memberPage
    .locator(".settings-pane")
    .getByText("No model calls yet", { exact: true })
    .waitFor({ timeout: 15_000 });
  check(true, "the member's Activity screen is empty");
  check(
    (await navLink(memberPage, "Server log").count()) === 0 &&
      (await navLink(memberPage, "Activity").count()) === 1 &&
      (await navLink(memberPage, "What's new").count()) === 1,
    "the member's list has Activity and What's new but not Server log"
  );
  await shot(memberPage.locator(".settings-frame"), "member-activity-empty");
  await memberPage.goto(origin + "/settings/log");
  await memberPage.locator(".settings-frame").waitFor();
  await delay(2000);
  check(
    (await memberPage
      .locator(".settings-pane")
      .getByRole("heading", { name: "Server log", exact: true })
      .count()) === 0,
    "the member's Server log address does not open the log"
  );
  await shot(memberPage.locator(".settings-frame"), "member-server-log-address");
  await open(memberPage, "/settings/whatsnew", "What's new");
  await memberPage.locator(".settings-pane .jds-rows > li").first().waitFor({ timeout: 30_000 });
  await shot(memberPage.locator(".you-pane"), "member-whats-new");

  // The member chats on their own runner; their line is theirs alone.
  await stop(server);
  await stop(runner);
  await startRunner(memberId);
  await start(true);
  await memberPage.goto(origin + "/");
  await openChat(memberPage);
  await ask(memberPage, "Reply with only the word BIRCH.");
  const memberOwn = (await (await member.get("/api/me/activity", { headers })).json()) as Calls;
  const adminOwn = (await (await admin.get("/api/me/activity", { headers })).json()) as Calls;
  const chats = (c: Calls) => c.items.filter((i) => i.label === "Chat answer").length;
  check(chats(memberOwn) === 1, `the member sees their own chat line (${chats(memberOwn)})`);
  check(
    chats(adminOwn) === 1,
    `the owner still sees only their own chat line (${chats(adminOwn)})`
  );
  await open(memberPage, "/settings/activity", "Activity");
  await memberPage.locator(".settings-pane .jds-rows > li").first().waitFor({ timeout: 30_000 });
  await shot(memberPage.locator(".you-pane"), "member-activity-own");

  // Phone width.
  const phone = await (await context(390, 844)).newPage();
  watch(phone, "phone");
  await signIn(phone, "activity-admin@example.test");
  for (const [path, heading, name] of [
    ["/settings/activity", "Activity", "activity-phone"],
    ["/settings/log", "Server log", "server-log-phone"],
    ["/settings/whatsnew", "What's new", "whats-new-phone"]
  ] as const) {
    await open(phone, path, heading);
    await phone.locator(".settings-pane .jds-rows > li").first().waitFor({ timeout: 30_000 });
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
  for (const dir of runnerDirs) rmSync(dir, { recursive: true, force: true });
  rmSync(tmpHome, { recursive: true, force: true });
}
if (failures.length) {
  console.log(`FAILED ${failures.length}: ${failures.join("; ")}`);
  process.exit(1);
}
console.log("activity-log-live PASS");
