/**
 * Live proof that a saved drawer reply queues its follow-up jobs. Real moss-server, real sign-in, real
 * database and job queue, a stand-in agent behind the real runner, and a stand-in model
 * endpoint configured as the install's AI provider. No request interception or rewriting.
 * CHAT_FOLLOWUPS_CONTROL=off expects a server built without the queue call and checks the rows
 * are then absent (the proof row fails).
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
  readFileSync,
  rmSync,
  writeFileSync
} from "node:fs";
import http from "node:http";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import pg from "pg";
import { chromium, expect as pwExpect, request, type Page } from "@playwright/test";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";
import { createAiSecretCipher } from "../../../packages/ai/src/crypto.js";

const expect = pwExpect.configure({ timeout: 45_000 });
assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use verify-gate");
const target = process.env.CARGO_TARGET_DIR!;
const dist = process.env.CHAT_SAVED_DIST!;
const out = process.env.CHAT_SAVED_OUT!;
const off = process.env.CHAT_FOLLOWUPS_CONTROL === "off";
const tag = off ? "off" : "on";
const server = process.env.CHAT_SAVED_SERVER ?? join(dist, "moss-server");
mkdirSync(out, { recursive: true });
const root = join(out, `followups-${tag}`);
const runnerDir = mkdtempSync(
  join(process.env.CHAT_SAVED_RUNNER_BASE ?? "/mnt/unity-nvme2/work", "jr-")
);
rmSync(root, { recursive: true, force: true });
mkdirSync(root, { recursive: true, mode: 0o700 });
const urls = getMossDatabaseUrls();
const password = "temporary-chat-followups-password-not-a-real-secret-1";
const aiKey = "cd".repeat(32);
const results = join(out, `results-followups-${tag}.txt`);
writeFileSync(results, "");
const note = (line: string) => {
  console.log(line);
  appendFileSync(results, `${line}\n`);
};

function claim(what: string): string {
  const r = spawnSync("devports", ["claim", `${what}-${process.pid}`], { encoding: "utf8" });
  assert.equal(r.status, 0, "devports claim");
  return r.stdout.trim();
}
const port = claim("chat-followups");
const modelPort = claim("chat-followups-model");
const origin = `https://localhost:${port}`;
let current: ChildProcess | undefined;
let runner: ChildProcess | undefined;
let modelServer: http.Server | undefined;
const modelSeen: { early: boolean; chars: number }[] = [];

try {
  // The stand-in summarising model. It answers in the old app's summary shape and keeps the
  // early fact only when the text it was asked to condense carries it.
  modelServer = http.createServer((req, res) => {
    let body = "";
    req.on("data", (c) => (body += c));
    req.on("end", () => {
      const early = body.includes("EARLY-FACT-TEAL");
      modelSeen.push({ early, chars: body.length });
      const summary = early
        ? "Earlier the person said EARLY-FACT-TEAL: their favourite colour is teal, then talked at length about other things."
        : "Earlier the person talked at length about other things.";
      const answer = JSON.stringify({
        choices: [{ message: { content: JSON.stringify({ summary }) } }]
      });
      res.writeHead(200, { "content-type": "application/json" }).end(answer);
    });
  });
  await new Promise<void>((ok) => modelServer!.listen(Number(modelPort), "127.0.0.1", ok));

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
      auth_secret: "temporary-disposable-chat-followups-signing-secret-1",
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
  const log = (name: string) => openSync(join(root, name), "a") as number;
  async function start(withModules: boolean) {
    const args = ["--network", join(root, "network.json"), "--web", join(dist, "web")];
    args.push("--runner", runnerDir);
    if (withModules) args.push("--modules", join(root, "modules.json"));
    // The module installer asks the database program for its install address. This disposable
    // database has no such program, so a stand-in prints the gate database's address.
    const dbProgram = join(root, "moss-db-stand-in.sh");
    writeFileSync(
      dbProgram,
      `#!/bin/sh\necho '${JSON.stringify({ install_url: urls.bootstrap })}'\n`,
      { mode: 0o700 }
    );
    current = spawn(server, args, {
      stdio: ["ignore", "ignore", log("server.log")],
      env: { ...process.env, MOSS_DB_PROGRAM: dbProgram }
    });
    const until = Date.now() + 60_000;
    for (;;) {
      assert(current.exitCode === null, "server exited at start");
      const r = await api.get(`${origin}/api/hello`).catch(() => null);
      if (r?.ok()) break;
      assert(Date.now() < until, "server start deadline");
      await delay(200);
    }
    if (withModules) {
      // The bundled modules install in the background. The app is not usable until they have.
      const ready = Date.now() + 300_000;
      while (!readFileSync(join(root, "server.log"), "utf8").includes("module host is running")) {
        assert(Date.now() < ready, "module host never came up");
        await delay(1000);
      }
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

  // One account, created through the real sign-up.
  await start(false);
  const email = `owner-${process.pid}@example.test`;
  const up = await api.post(`${origin}/api/auth/sign-up/email`, {
    headers: { origin },
    data: { name: "Proof owner", email, password }
  });
  assert.equal(up.status(), 200, "account created through the real sign-up");
  const owner = (await db.query("SELECT id FROM app.users WHERE email=$1", [email])).rows[0]
    .id as string;
  await stop();

  {
    // The job queue tables, then the install's AI provider and a summarising model.
    await db.query(
      readFileSync(join(process.cwd(), "rust-spike/platform/jobs/sql/0001_queue.sql"), "utf8")
    );
    const sealed = createAiSecretCipher({ JARVIS_AI_SECRET_KEY: aiKey }).encryptJson({
      apiKey: "TEST-NOT-A-REAL-KEY-FOLLOWUPS"
    });
    const provider = (await db.query("SELECT gen_random_uuid() AS id")).rows[0].id as string;
    await db.query(
      "INSERT INTO app.ai_provider_configs(id,owner_user_id,provider_kind,display_name,base_url,encrypted_credential,is_instance_default) VALUES($1,$2,'openai-compatible','Stand-in provider',$3,$4,true)",
      [provider, owner, `http://127.0.0.1:${modelPort}`, JSON.stringify(sealed)]
    );
    await db.query(
      // This endpoint is for summary jobs; drawer chat uses the scripted runner below.
      // Advertising chat here instead selects this endpoint as an OpenCode agent.
      `INSERT INTO app.ai_configured_models(id,provider_config_id,owner_user_id,provider_model_id,display_name,capabilities,tier) VALUES(gen_random_uuid(),$1,$2,'stand-in-model','Stand-in model',ARRAY['json','summarization'],'economy')`,
      [provider, owner]
    );
    mkdirSync(join(root, "data"), { recursive: true, mode: 0o700 });
    writeFileSync(
      join(root, "modules.json"),
      JSON.stringify({
        data: join(root, "data"),
        admin_user_id: owner,
        migrations_url: urls.bootstrap,
        producer_url: urls.app,
        worker_url: urls.worker,
        connector_key: "ab".repeat(32),
        ai_key: aiKey
      }),
      { mode: 0o600 }
    );
  }

  // The runner, with the stand-in agent program.
  const stand = join(process.cwd(), "rust-spike/shell/tools/chat_saved_stand_in_agent.py");
  chmodSync(stand, 0o755);
  mkdirSync(runnerDir, { recursive: true, mode: 0o700 });
  mkdirSync(join(root, "signin"), { recursive: true, mode: 0o700 });
  writeFileSync(
    join(root, "runner.json"),
    JSON.stringify({
      root: runnerDir,
      gateway_bin: join(target, "debug/moss-tool-gateway"),
      confine_bin: null,
      accounts: {
        [owner]: {
          kind: "claude",
          program: stand,
          sign_in_home: join(root, "signin"),
          person_home: false,
          model: null
        }
      }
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
  const context = await browser.newContext({
    ignoreHTTPSErrors: true,
    viewport: { width: 1200, height: 800 },
    reducedMotion: "reduce"
  });
  const signin = await context.request.post(`${origin}/api/auth/sign-in/email`, {
    headers: { origin },
    data: { email, password }
  });
  assert.equal(signin.status(), 200, "real sign-in");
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
  const send = async (p: Page, text: string) => {
    await p.getByRole("textbox", { name: /^Message/ }).fill(text);
    await p.getByRole("button", { name: "Send", exact: true }).click();
  };
  const ask = async (p: Page, text: string, reply: RegExp) => {
    await send(p, text);
    await expect(p.getByText(reply).last()).toBeVisible();
    await expect(p.getByRole("button", { name: "Send", exact: true })).toBeDisabled();
  };
  const shot = (p: Page, name: string) =>
    p.screenshot({ path: join(out, `followups-${tag}-${name}.png`) });
  const page = await context.newPage();
  page.on("console", (m) => console.log(`BROWSER ${m.type()}: ${m.text().slice(0, 300)}`));
  page.on("pageerror", (e) => console.log(`BROWSER ERROR: ${String(e).slice(0, 300)}`));
  page.on("requestfailed", (r) => console.log(`BROWSER REQUEST FAILED: ${r.url()}`));
  page.on("response", (r) => r.status() >= 400 && console.log(`BROWSER ${r.status()}: ${r.url()}`));
  await page.goto(`${origin}/`);
  try {
    await open(page);
  } catch (e) {
    await shot(page, "open-failed");
    console.log(`PAGE TEXT: ${(await page.locator("body").innerText()).slice(0, 600)}`);
    throw e;
  }

  // One long turn (about 19,000 characters) is past the replay budget, so its reply makes a
  // summary run due. Only ids and counters may sit in the queue.
  const jobs = async (queue: string) =>
    (
      await db.query(
        "SELECT id, state, idempotency_key, payload FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue=$2 ORDER BY run_at, id",
        [owner, queue]
      )
    ).rows as {
      id: string;
      state: string;
      idempotency_key: string;
      payload: { params: Record<string, string> };
    }[];
  const thread = async () =>
    (
      await db.query(
        "SELECT id, summary_revision AS revision, conversation_summary AS summary FROM app.chat_threads WHERE owner_user_id=$1 AND is_main",
        [owner]
      )
    ).rows[0] as { id: string; revision: number; summary: string | null };
  const long = `FOLLOWUP-TEXT-MARK ${"Long turn filler. ".repeat(1100)}`.slice(0, 19000);
  await ask(page, long, /Stand-in reply 1\b/);
  const t1 = await thread();
  const reply1 = (
    await db.query(
      "SELECT id FROM app.chat_messages WHERE thread_id=$1 AND role='assistant' ORDER BY created_at DESC LIMIT 1",
      [t1.id]
    )
  ).rows[0].id as string;
  await delay(3000);
  const embed1 = await jobs("chat.embed-turn");
  const sum1 = await jobs("chat.summarize-conversation");
  await shot(page, "after-first-turn");
  if (off) {
    assert.equal(embed1.length, 0, "control: no embed job without the queue call");
    assert.equal(sum1.length, 0, "control: no summarize job without the queue call");
    note(
      "CONTROL OBSERVED FAILING: with the queue calls removed the saved turn leaves no embed-turn job and no summarize job"
    );
  } else {
    assert.equal(embed1.length, 1, `one embed-turn job after the first turn, saw ${embed1.length}`);
    assert.deepEqual(
      embed1[0].payload.params,
      { threadId: t1.id, messageId: reply1 },
      "embed payload carries the thread and reply ids"
    );
    assert.equal(sum1.length, 1, `one summarize job after the first turn, saw ${sum1.length}`);
    assert.equal(sum1[0].payload.params.threadId, t1.id);
    for (const row of [...embed1, ...sum1]) {
      const text = JSON.stringify(row.payload);
      assert(
        !text.includes("FOLLOWUP-TEXT-MARK") && !text.includes("Long turn filler"),
        "payload holds ids only"
      );
    }
    note(
      `PASS one saved turn queued one embed-turn job (thread and reply ids only) and one summarize job`
    );
    // The summarize job then runs.
    const until = Date.now() + 90_000;
    for (;;) {
      const t = await thread();
      const j = await jobs("chat.summarize-conversation");
      if (t.revision >= 1 && j[0].state === "completed") break;
      assert(
        Date.now() < until,
        `summarize job never finished (state ${j[0]?.state}, revision ${t.revision})`
      );
      await delay(1000);
    }
    assert(modelSeen.length >= 1, "the stand-in model was asked to summarise");
    note(
      `PASS the summarize job ran through the router's model and saved revision ${(await thread()).revision}`
    );
    // A second turn adds one embed-turn job and does not repeat the first.
    await ask(page, "A short second question.", /Stand-in reply 2\b/);
    await delay(3000);
    const embed2 = await jobs("chat.embed-turn");
    assert.equal(embed2.length, 2, `two embed-turn jobs after two turns, saw ${embed2.length}`);
    assert.notEqual(embed2[0].idempotency_key, embed2[1].idempotency_key);
    const ids = new Set(embed2.map((r) => r.payload.params.messageId));
    assert.equal(ids.size, 2, "each embed-turn job names its own reply");
    assert(ids.has(reply1), "the first job is still the first reply's");
    note("PASS a second turn added one more embed-turn job and did not repeat the first");
  }
  await browser.close();
  await db.end();
} finally {
  current?.kill("SIGTERM");
  runner?.kill("SIGTERM");
  modelServer?.close();
  rmSync(runnerDir, { recursive: true, force: true });
  spawnSync("devports", ["release", port]);
  spawnSync("devports", ["release", modelPort]);
}
