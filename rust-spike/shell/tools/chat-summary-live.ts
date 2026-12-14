/**
 * Live proof for summarising older chat turns on replay. Real moss-server, real sign-in, real
 * database and job queue, a stand-in agent behind the real runner, and a stand-in model
 * endpoint configured as the install's AI provider. No request interception or rewriting.
 * CHAT_SUMMARY_CONTROL=off runs the same setup (job queue, provider, model) but the model is not
 * marked as able to summarise, so the replay must be refused for that reason.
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
const off = process.env.CHAT_SUMMARY_CONTROL === "off";
const tag = off ? "off" : "on";
const server = process.env.CHAT_SAVED_SERVER ?? join(dist, "moss-server");
mkdirSync(out, { recursive: true });
const root = join(out, `summary-${tag}`);
const runnerDir = mkdtempSync(
  join(process.env.CHAT_SAVED_RUNNER_BASE ?? "/mnt/unity-nvme2/work", "jr-")
);
rmSync(root, { recursive: true, force: true });
mkdirSync(root, { recursive: true, mode: 0o700 });
const urls = getMossDatabaseUrls();
const password = "temporary-chat-summary-password-not-a-real-secret-1";
const aiKey = "cd".repeat(32);
const results = join(out, `results-summary-${tag}.txt`);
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
const port = claim("chat-summary");
const modelPort = claim("chat-summary-model");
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
      auth_secret: "temporary-disposable-chat-summary-signing-secret-1",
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
      apiKey: "TEST-NOT-A-REAL-KEY-SUMMARY"
    });
    const provider = (await db.query("SELECT gen_random_uuid() AS id")).rows[0].id as string;
    await db.query(
      "INSERT INTO app.ai_provider_configs(id,owner_user_id,provider_kind,display_name,base_url,encrypted_credential,is_instance_default) VALUES($1,$2,'openai-compatible','Stand-in provider',$3,$4,true)",
      [provider, owner, `http://127.0.0.1:${modelPort}`, JSON.stringify(sealed)]
    );
    await db.query(
      // This endpoint is for summary jobs; drawer chat uses the scripted runner below.
      // Advertising chat here instead selects this endpoint as an OpenCode agent.
      `INSERT INTO app.ai_configured_models(id,provider_config_id,owner_user_id,provider_model_id,display_name,capabilities,tier) VALUES(gen_random_uuid(),$1,$2,'stand-in-model','Stand-in model',${off ? "ARRAY['json']" : "ARRAY['json','summarization']"},'economy')`,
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
  await start(!off);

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
    p.screenshot({ path: join(out, `summary-${tag}-${name}.png`) });
  const state = async () =>
    (
      await db.query(
        "SELECT summary_revision AS revision, conversation_summary AS summary FROM app.chat_threads WHERE owner_user_id=$1 AND is_main",
        [owner]
      )
    ).rows[0] as { revision: number; summary: string | null };
  const messageCount = async () =>
    Number(
      (
        await db.query(
          "SELECT count(*) AS n FROM app.chat_messages m JOIN app.chat_threads t ON t.id=m.thread_id WHERE t.owner_user_id=$1 AND t.is_main AND m.role='user'",
          [owner]
        )
      ).rows[0].n
    );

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

  // A chat well past the replay budget: twelve long messages, about 48,000 characters.
  const filler = (n: number) => `Turn ${n} filler. `.repeat(250).slice(0, 3900);
  for (let n = 1; n <= 12; n++) {
    const mark =
      n === 1
        ? "EARLY-FACT-TEAL my favourite colour is teal. "
        : n === 12
          ? "NEWEST-TURN-MARK "
          : "";
    await ask(page, `${mark}${filler(n)}`, new RegExp(`Stand-in reply ${n}\\b`));
  }
  note(
    "PASS twelve long turns (about 48,000 characters) were sent and answered through the real app"
  );

  if (!off) {
    // Wait for the summary the turns queued, and for it to stop advancing.
    const until = Date.now() + 90_000;
    let last = -1;
    let steady = 0;
    for (;;) {
      const s = await state();
      if (s.revision >= 1 && s.revision === last) steady++;
      else steady = 0;
      last = s.revision;
      if (steady >= 4) break;
      assert(Date.now() < until, `summary never settled (revision ${s.revision})`);
      await delay(1000);
    }
    const s = await state();
    assert(s.summary?.includes("EARLY-FACT-TEAL"), "the saved summary carries the early fact");
    assert(modelSeen.length >= 1, "the stand-in model was asked to summarise");
    note(
      `PASS the job queue ran the summary through the router's model (${modelSeen.length} call(s), saved revision ${s.revision}); the saved text carries the early fact`
    );
  }

  // Restart: the agent starts a new session and must be handed the saved conversation.
  const before = await messageCount();
  await page.close();
  await stop();
  await start(!off);
  const again = await context.newPage();
  await again.goto(`${origin}/`);
  await open(again);
  const question = "WHAT-DID-I-HAND-OVER and what is my favourite colour?";
  if (off) {
    await send(again, question);
    await expect(again.getByText(/no AI model that can summarize is set up/)).toBeVisible();
    await shot(again, "refused-after-restart");
    await delay(1500);
    assert.equal(await messageCount(), before, "a refused question is not saved");
    await expect(again.getByText(question, { exact: false })).toHaveCount(0);
    await expect(again.getByText(/Stand-in reply 13/)).toHaveCount(0);
    note(
      "CONTROL OBSERVED FAILING: with summarising off the long chat cannot be handed to the agent after a restart; the person is told so, the agent receives nothing, and the question is not saved"
    );
  } else {
    await ask(
      again,
      question,
      /Summary block: yes\. Early fact in summary: yes\. Early fact in replayed turns: no\. Newest turn replayed: yes\./
    );
    await shot(again, "handed-summary-after-restart");
    const text = await again
      .getByText(/Handed tokens: \d+/)
      .last()
      .innerText();
    const tokens = Number(/Handed tokens: (\d+)/.exec(text)![1]);
    assert(tokens <= 10_500, `handed ${tokens} tokens, over the old app's budget`);
    note(
      `PASS after a restart the agent was handed the summary (with the early fact) plus the newest turns, ${tokens} tokens, within the old app's 10,500-token budget`
    );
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
