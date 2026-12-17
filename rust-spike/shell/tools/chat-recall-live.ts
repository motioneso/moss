/**
 * Live proof for per-message memory recall. Real moss-server, real sign-in, real database, a stand-in agent
 * program behind the real runner. No request interception or response rewriting.
 * CHAT_RECALL_CONTROL=memory runs the same flow against a server built with the old in-memory list.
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
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import pg from "pg";
import { chromium, expect as pwExpect, request, type Page } from "@playwright/test";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

const expect = pwExpect.configure({ timeout: 45_000 });
assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use verify-gate");
const target = process.env.CARGO_TARGET_DIR!;
const dist = process.env.CHAT_RECALL_DIST!;
const out = process.env.CHAT_RECALL_OUT!;
const control = process.env.CHAT_RECALL_CONTROL ?? "";
const server = process.env.CHAT_RECALL_SERVER ?? join(dist, "moss-server");
const meetTarget = process.env.CHAT_RECALL_MEET_TARGET ?? target;
mkdirSync(out, { recursive: true });
const root = join(out, `run-${control || "real"}`);
// Unix sockets need a short path, and the runner refuses system folders such as /tmp.
const runnerDir = mkdtempSync(
  join(process.env.CHAT_RECALL_RUNNER_BASE ?? tmpdir(), "jr-")
);
rmSync(root, { recursive: true, force: true });
mkdirSync(root, { recursive: true, mode: 0o700 });
mkdirSync(root, { recursive: true, mode: 0o700 });
const urls = getMossDatabaseUrls();
const password = "temporary-chat-recall-password-not-a-real-secret-1";
const results = join(out, `results-${control || "real"}.txt`);
writeFileSync(results, "");
const note = (line: string) => {
  console.log(line);
  appendFileSync(results, `${line}\n`);
};

function claim(): string {
  const r = spawnSync("devports", ["claim", `chat-recall-${process.pid}`], { encoding: "utf8" });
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
      auth_secret: "temporary-disposable-chat-recall-signing-secret-1",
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
  const stand = join(process.cwd(), "rust-spike/shell/tools/chat_recall_stand_in_agent.py");
  chmodSync(stand, 0o755);
  mkdirSync(runnerDir, { recursive: true, mode: 0o700 });
  mkdirSync(join(root, "signin"), { recursive: true, mode: 0o700 });
  mkdirSync(join(root, "signin-b"), { recursive: true, mode: 0o700 });
  const account = (home: string) => ({
    kind: "claude",
    program: stand,
    sign_in_home: join(root, home),
    person_home: false,
    model: null
  });
  writeFileSync(
    join(root, "runner.json"),
    JSON.stringify({
      root: runnerDir,
      gateway_bin: join(target, "debug/moss-tool-gateway"),
      confine_bin: null,
      accounts: { [idA]: account("signin"), [idB]: account("signin-b") }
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
  const shot = (p: Page, name: string) => p.screenshot({ path: join(out, `${name}.png`) });
  const save = (owner: string, content: string) =>
    db.query(
      "INSERT INTO app.chat_memory_facts (owner_user_id, category, content) VALUES ($1,'fact',$2)",
      [owner, content]
    );

  await page.goto(`${origin}/`);
  await open(page);
  await ask(page, "hello there", /Prompt held a memory block: no\. Biscuit: no/);
  await expect(page.getByText(/Recalled \d+ memor/)).toHaveCount(0);
  await shot(page, "1-nothing-saved-no-step");
  note(
    "PASS with nothing saved, a message shows no Recalled step and the prompt has no memory block"
  );

  await save(idA, "The owner's dog is called Biscuit");
  await save(idB, "The other person's cat is called Mittens");
  await ask(
    page,
    "What is my dog called?",
    /Prompt held a memory block: yes\. Biscuit: yes\. Mittens: no/
  );
  await page.getByText("1 step", { exact: true }).click();
  await expect(page.getByText("Recalled 1 memory")).toBeVisible();
  await shot(page, "2-fact-recalled-on-a-later-message");
  note(
    "PASS a fact saved after the first message is recalled on the next message in the same chat, shown as a Recalled step"
  );
  note("PASS the other account's saved fact never reached the owner's prompt");

  const ctxB = await login(emailB);
  const pageB = await ctxB.newPage();
  await pageB.goto(`${origin}/`);
  await open(pageB);
  await ask(
    pageB,
    "What is my dog called?",
    /Prompt held a memory block: yes\. Biscuit: no\. Mittens: yes/
  );
  await shot(pageB, "3-second-account");
  note("PASS the second account recalls only its own fact and never the owner's");
  await browser.close();
  await db.end();
} finally {
  current?.kill("SIGTERM");
  runner?.kill("SIGTERM");
  rmSync(runnerDir, { recursive: true, force: true });
  spawnSync("devports", ["release", port]);
}
