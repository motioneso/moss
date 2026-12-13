/**
 * Live proof for saved chats. Real moss-server, real sign-in, real database, a stand-in agent
 * program behind the real runner. No request interception or response rewriting.
 * CHAT_SAVED_CONTROL=memory runs the same flow against a server built with the old in-memory list.
 */
import assert from "node:assert/strict";
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import {
  appendFileSync,
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  rmSync,
  writeFileSync
} from "node:fs";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import pg from "pg";
import { chromium, expect as pwExpect, request, type Page } from "@playwright/test";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

const expect = pwExpect.configure({ timeout: 45_000 });
assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use verify-gate");
const target = process.env.CARGO_TARGET_DIR!;
const dist = process.env.CHAT_SAVED_DIST!;
const out = process.env.CHAT_SAVED_OUT!;
const control = process.env.CHAT_SAVED_CONTROL ?? "";
const server = process.env.CHAT_SAVED_SERVER ?? join(dist, "moss-server");
const meetTarget = process.env.CHAT_SAVED_MEET_TARGET ?? target;
mkdirSync(out, { recursive: true });
const root = join(out, `run-${control || "real"}`);
// Unix sockets need a short path, and the runner refuses system folders such as /tmp.
const runnerDir = mkdtempSync(
  join(process.env.CHAT_SAVED_RUNNER_BASE ?? "/mnt/unity-nvme2/work", "jr-")
);
rmSync(root, { recursive: true, force: true });
mkdirSync(root, { recursive: true, mode: 0o700 });
mkdirSync(root, { recursive: true, mode: 0o700 });
const urls = getMossDatabaseUrls();
const password = "temporary-chat-saved-password-not-a-real-secret-1";
const results = join(out, `results-${control || "real"}.txt`);
writeFileSync(results, "");
const note = (line: string) => {
  console.log(line);
  appendFileSync(results, `${line}\n`);
};

function claim(): string {
  const r = spawnSync("devports", ["claim", `chat-saved-${process.pid}`], { encoding: "utf8" });
  assert.equal(r.status, 0, "devports claim");
  return r.stdout.trim();
}
const port = claim();
const origin = `https://localhost:${port}`;
let current: ChildProcess | undefined;
let runner: ChildProcess | undefined;

try {
  const cert = spawnSync(
    join(target, "debug/moss-network"),
    ["local-certificate", join(root, "tls"), origin],
    { stdio: "ignore" }
  );
  assert.equal(cert.status, 0, "certificate");
  writeFileSync(
    join(root, "credentials.json"),
    JSON.stringify({
      app_url: urls.app,
      auth_url: urls.auth,
      auth_secret: "temporary-disposable-chat-saved-signing-secret-1",
      connector_key: "ab".repeat(32)
    }),
    { mode: 0o600 }
  );
  writeFileSync(
    join(root, "network.json"),
    JSON.stringify({
      listen: `127.0.0.1:${port}`,
      origins: [origin],
      sharing: false,
      certificate: join(root, "tls/certificate.pem"),
      private_key: join(root, "tls/key.pem"),
      credentials: join(root, "credentials.json")
    }),
    { mode: 0o600 }
  );
  const api = await request.newContext({ ignoreHTTPSErrors: true });
  const log = (name: string) => {
    const fd = openSync(join(root, name), "a");
    return fd as number;
  };
  async function start(withRunner: boolean) {
    const args = ["--network", join(root, "network.json"), "--web", join(dist, "web")];
    if (withRunner) args.push("--runner", runnerDir);
    current = spawn(server, args, { stdio: ["ignore", "ignore", log("server.log")] });
    const until = Date.now() + 60_000;
    for (;;) {
      assert(current.exitCode === null, "server exited at start");
      const r = await api.get(`${origin}/api/hello`).catch(() => null);
      if (r?.ok()) return;
      assert(Date.now() < until, "server start deadline");
      await delay(200);
    }
  }
  async function stop() {
    const proc = current!;
    const done = new Promise((r) => proc.once("exit", r));
    proc.kill("SIGTERM");
    await Promise.race([done, delay(15_000)]);
    assert(proc.exitCode !== null || proc.signalCode !== null, "server stopped");
  }
  const db = new pg.Client({ connectionString: urls.bootstrap });
  await db.connect();

  // Two accounts. The second copies the first's password hash, as the other live proofs do.
  await start(false);
  const emailA = `owner-${process.pid}@example.test`;
  const emailB = `other-${process.pid}@example.test`;
  const up = await api.post(`${origin}/api/auth/sign-up/email`, {
    headers: { origin },
    data: { name: "Proof owner", email: emailA, password }
  });
  assert.equal(up.status(), 200, "first account created through the real sign-up");
  const idA = (await db.query("SELECT id FROM app.users WHERE email=$1", [emailA])).rows[0]
    .id as string;
  const idB = (await db.query("SELECT gen_random_uuid() AS id")).rows[0].id as string;
  await db.query(
    "INSERT INTO app.users (id, name, email, email_verified, created_at, updated_at, is_instance_admin, status) VALUES ($1,'Proof other',$2,false,now(),now(),false,'active')",
    [idB, emailB]
  );
  await db.query(
    "INSERT INTO app.auth_accounts (id, account_id, provider_id, user_id, password, created_at, updated_at) SELECT gen_random_uuid(), $1::uuid::text, 'credential', $1::uuid, password, now(), now() FROM app.auth_accounts WHERE user_id=$2::uuid AND provider_id='credential'",
    [idB, idA]
  );
  await stop();

  // The runner, with the stand-in agent program for both accounts.
  const stand = join(process.cwd(), "rust-spike/shell/tools/chat_saved_stand_in_agent.py");
  chmodSync(stand, 0o755);
  mkdirSync(runnerDir, { recursive: true, mode: 0o700 });
  mkdirSync(join(root, "signin"), { recursive: true, mode: 0o700 });
  const account = {
    kind: "claude",
    program: stand,
    sign_in_home: join(root, "signin"),
    person_home: false,
    model: null
  };
  writeFileSync(
    join(root, "runner.json"),
    JSON.stringify({
      root: runnerDir,
      gateway_bin: join(target, "debug/moss-tool-gateway"),
      confine_bin: null,
      accounts: { [idA]: account, [idB]: account }
    }),
    { mode: 0o600 }
  );
  runner = spawn(join(target, "debug/moss-runner"), [join(root, "runner.json")], {
    stdio: ["ignore", "ignore", log("runner.log")]
  });
  for (let i = 0; i < 100 && !existsSync(join(runnerDir, "runner.sock")); i++) await delay(200);
  assert(existsSync(join(runnerDir, "runner.sock")), "runner socket");
  await start(true);

  const browser = await chromium.launch({
    headless: true,
    args: ["--no-sandbox", "--force-prefers-reduced-motion"]
  });
  const login = async (email: string) => {
    const context = await browser.newContext({
      ignoreHTTPSErrors: true,
      viewport: { width: 1200, height: 800 },
      reducedMotion: "reduce"
    });
    const r = await context.request.post(`${origin}/api/auth/sign-in/email`, {
      headers: { origin },
      data: { email, password }
    });
    assert.equal(r.status(), 200, "real sign-in");
    return context;
  };
  const ctxA = await login(emailA);
  const page = await ctxA.newPage();
  const open = async (p: Page) => {
    if (
      !(await p
        .getByRole("button", { name: "Open conversations" })
        .isVisible()
        .catch(() => false))
    ) {
      await p.getByRole("button", { name: /^Chat with/ }).click();
    }
    await expect(p.getByRole("button", { name: "Open conversations" })).toBeVisible();
  };
  const ask = async (p: Page, text: string, reply: RegExp) => {
    await p.getByRole("textbox", { name: /^Message/ }).fill(text);
    await p.getByRole("button", { name: "Send", exact: true }).click();
    await expect(p.getByText(reply).last()).toBeVisible();
    await expect(p.getByRole("button", { name: "Send", exact: true })).toBeDisabled();
  };
  const shot = (p: Page, name: string) =>
    p.screenshot({ path: join(out, `${control || "real"}-${name}.png`) });
  const bodyText = (p: Page) => p.locator(".chatd__body").innerText();

  await page.goto(`${origin}/`);
  await open(page);
  await ask(page, "hello from the proof", /Stand-in reply 1/);
  await shot(page, "1-main-turn");
  note("PASS sent a turn in Main through the real app; the reply came back");

  if (control === "memory") {
    await page.close();
    await stop();
    await start(true);
    const again = await ctxA.newPage();
    await again.goto(`${origin}/`);
    await open(again);
    await delay(1500);
    await shot(again, "2-after-restart");
    const text = await bodyText(again);
    assert(
      !text.includes("hello from the proof"),
      "control: the in-memory list should have lost the message"
    );
    note(
      "CONTROL OBSERVED FAILING: with the old in-memory list the conversation is empty after a server restart"
    );
    await browser.close();
    await db.end();
    process.exitCode = 0;
  } else {
    // Messages the jobs write into Main.
    const jobs = spawnSync(
      "cargo",
      [
        "+1.95.0",
        "test",
        "--locked",
        "--offline",
        "--manifest-path",
        "modules/meetings/host/Cargo.toml",
        "--test",
        "chat_saved",
        "--",
        "--ignored",
        "--nocapture",
        "--test-threads=1",
        "live_jobs_post_into_main"
      ],
      {
        stdio: "inherit",
        env: {
          ...process.env,
          CARGO_TARGET_DIR: meetTarget,
          CHAT_SAVED_OWNER: idA,
          JS48_APP_URL: urls.app,
          JS48_BOOTSTRAP_URL: urls.bootstrap,
          JS48_WORKER_URL: urls.worker,
          JS48_AUTH_URL: urls.auth,
          MEETINGS_COMPONENT_WASM: `${meetTarget}/meetings.wasm`
        }
      }
    );
    assert.equal(jobs.status, 0, "job messages posted");
    await page.reload();
    await open(page);
    await expect(page.getByText("Reminder: call the dentist at 3")).toBeVisible();
    await expect(page.getByText("Recording notice: your 10am call was recorded")).toBeVisible();
    await shot(page, "2-job-messages");
    note("PASS a reminder and a recording notice written by jobs show in Main after a reload");

    // A side chat.
    await page.getByRole("button", { name: "Open conversations" }).click();
    await expect(page.getByText("Start a side chat to keep a topic together.")).toBeVisible();
    await page.getByRole("button", { name: "New side chat" }).click();
    await ask(page, "plan the trip. then book it", /Stand-in reply \d+/);
    await expect(page.getByText("plan the trip", { exact: false }).first()).toBeVisible();
    await shot(page, "3-side-chat");
    await page.getByRole("button", { name: "Open conversations" }).click();
    await expect(page.getByRole("button", { name: "plan the trip" })).toBeVisible();
    await shot(page, "4-conversation-list");
    await page.getByRole("button", { name: "Main chat" }).click();
    await expect(page.getByText("hello from the proof")).toBeVisible();
    await expect(page.getByText("plan the trip. then book it")).toHaveCount(0);
    note("PASS started a side chat and switched between it and Main");
    await page.getByRole("button", { name: "Open conversations" }).click();
    await page.getByRole("button", { name: "plan the trip" }).click();
    await expect(page.getByText("plan the trip. then book it")).toBeVisible();

    // The second account sees none of it.
    const ctxB = await login(emailB);
    const pageB = await ctxB.newPage();
    await pageB.goto(`${origin}/`);
    await open(pageB);
    await delay(1500);
    const textB = await bodyText(pageB);
    for (const word of ["hello from the proof", "plan the trip", "dentist", "Recording notice"]) {
      assert(!textB.includes(word), `second account must not see "${word}"`);
    }
    await pageB.getByRole("button", { name: "Open conversations" }).click();
    await expect(pageB.getByText("Start a side chat to keep a topic together.")).toBeVisible();
    await shot(pageB, "5-second-account");
    const listB = (await ctxB.request.get(`${origin}/api/chat/threads`)).json();
    const namesB = JSON.stringify(await listB);
    assert(!namesB.includes("plan the trip"), "second account's list shows only its own");
    const listA = (await (await ctxA.request.get(`${origin}/api/chat/threads`)).json()) as {
      id: string;
      is_main: boolean;
    }[];
    const sideA = listA.find((t) => !t.is_main)!;
    const probe = await ctxB.request.post(`${origin}/api/chat/threads/${sideA.id}/select`, {
      headers: { origin }
    });
    assert.equal(probe.status(), 404, "second account cannot switch to the first account's chat");
    note(
      "PASS a second account sees none of the first account's messages and cannot open its chats"
    );

    // Restart the server.
    await page.close();
    await stop();
    await start(true);
    const after = await ctxA.newPage();
    await after.goto(`${origin}/`);
    await open(after);
    await expect(after.getByText("plan the trip. then book it")).toBeVisible();
    await shot(after, "6-side-chat-after-restart");
    await after.getByRole("button", { name: "Open conversations" }).click();
    await after.getByRole("button", { name: "Main chat" }).click();
    for (const text of [
      "hello from the proof",
      "Stand-in reply 1",
      "Reminder: call the dentist at 3",
      "Recording notice: your 10am call was recorded"
    ]) {
      await expect(after.getByText(text).first()).toBeVisible();
    }
    await shot(after, "7-main-after-restart");
    // The agent starts a new session after a restart, so it is given the saved turns first.
    await ask(after, "what did I say first", /Replay: yes/);
    await shot(after, "8-replay-after-restart");
    note(
      "PASS after a server restart the agent was handed the saved turns before the next question"
    );
    note("PASS after a server restart Main still shows the turn, the reply and both job messages");
    note("PASS after a server restart the side chat is still there and still current when chosen");
    await browser.close();
    await db.end();
  }
} finally {
  current?.kill("SIGTERM");
  runner?.kill("SIGTERM");
  rmSync(runnerDir, { recursive: true, force: true });
  spawnSync("devports", ["release", port]);
}
