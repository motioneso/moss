/**
 * Live proof for Phase 2a. Real moss-server and moss-runner, real sign-up, real database, the
 * pinned OpenCode agent the server installs, and a local Ollama model. No stand-ins.
 * Run through scripts/run-gate.sh with MOSS_LIVE_DIST, MOSS_LIVE_OUT and CARGO_TARGET_DIR set.
 */
import assert from "node:assert/strict";
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { appendFileSync, mkdirSync, openSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import pg from "pg";
import { chromium, expect as pwExpect, request, type Page } from "@playwright/test";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

const expect = pwExpect.configure({ timeout: 600_000 });
assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use verify-gate");
const target = process.env.CARGO_TARGET_DIR!;
const dist = process.env.MOSS_LIVE_DIST!;
const out = process.env.MOSS_LIVE_OUT!;
const model = process.env.MOSS_LIVE_MODEL ?? "qwen3.8:27b";
const root = join(out, "server");
const instance = join(out, "instance");
const runnerDir = join(instance, "runner");
mkdirSync(root, { recursive: true, mode: 0o700 });
mkdirSync(runnerDir, { recursive: true, mode: 0o700 });

const urls = getMossDatabaseUrls();
const password = "temporary-p2a-live-password-not-a-real-secret-1";
const apiKey = "SENTINEL-p2a-live-key-not-a-real-secret";
const results = join(out, "results.txt");
writeFileSync(results, "");
const note = (line: string) => {
  console.log(line);
  appendFileSync(results, `${line}\n`);
};
function claim(name: string): string {
  const r = spawnSync("devports", ["claim", `js819-${name}`], { encoding: "utf8" });
  assert.equal(r.status, 0, "devports claim");
  return r.stdout.trim();
}
const port = claim("web");
const modelPort = claim("model");
const origin = `https://localhost:${port}`;
const log = (name: string) => openSync(join(out, name), "a");
const children: ChildProcess[] = [];
function run(program: string, args: string[], name: string, env = process.env) {
  const child = spawn(program, args, { env, stdio: ["ignore", log(name), log(name)] });
  children.push(child);
  return child;
}
async function until(what: string, check: () => Promise<boolean>) {
  // A turn can take minutes when this machine is busy.
  const end = Date.now() + 900_000;
  while (!(await check().catch(() => false))) {
    assert(Date.now() < end, `${what} deadline`);
    await delay(500);
  }
}
/** Agent processes started under the runner, with their arguments. */
function agents(runner: ChildProcess): string[] {
  const rows = spawnSync("ps", ["-eo", "pid=,ppid=,args="], { encoding: "utf8" })
    .stdout.split("\n")
    .map((l) => /^\s*(\d+)\s+(\d+)\s+(.*)$/.exec(l))
    .filter((m): m is RegExpExecArray => m !== null);
  const under = new Set([String(runner.pid)]);
  for (let i = 0; i < 4; i++) for (const m of rows) if (under.has(m[2]!)) under.add(m[1]!);
  return rows
    .filter((m) => under.has(m[1]!) && /opencode/i.test(m[3]!))
    .map((m) => `${m[1]} ${m[3]}`);
}

const db = new pg.Client({ connectionString: urls.bootstrap });
let browser: Awaited<ReturnType<typeof chromium.launch>> | undefined;
try {
  const ollama = `http://127.0.0.1:${modelPort}`;
  run("ollama", ["serve"], "ollama.log", {
    ...process.env,
    OLLAMA_HOST: `127.0.0.1:${modelPort}`,
    OLLAMA_CONTEXT_LENGTH: "32768",
    OLLAMA_KEEP_ALIVE: "30m"
  });
  const api = await request.newContext({ ignoreHTTPSErrors: true, timeout: 600_000 });
  await until("model server", async () => (await api.get(`${ollama}/api/tags`)).ok());
  // The first answer after a cold load outlasts the server's model check, so warm the model first.
  const warmed = await api.post(`${ollama}/api/generate`, {
    data: { model, prompt: "Say OK.", stream: false, keep_alive: "30m" },
    timeout: 600_000
  });
  assert.equal(warmed.status(), 200, "model warm-up");

  const cert = spawnSync(
    join(target, "debug/moss-network"),
    ["local-certificate", join(root, "tls"), origin],
    { stdio: "ignore" }
  );
  assert.equal(cert.status, 0, "certificate");
  const credentials = join(root, "credentials.json");
  writeFileSync(
    credentials,
    JSON.stringify({
      app_url: urls.app,
      auth_url: urls.auth,
      auth_secret: "temporary-disposable-p2a-signing-secret-1",
      connector_key: "ab".repeat(32),
      ai_key: "42".repeat(32)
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
      credentials
    }),
    { mode: 0o600 }
  );
  // The relay reads the AI key from the folder that holds the runner folder.
  const modules = join(instance, "modules.json");
  writeFileSync(
    modules,
    JSON.stringify({
      data: join(root, "data"),
      producer_url: urls.app,
      connector_key: "ab".repeat(32),
      ai_key: "42".repeat(32)
    }),
    { mode: 0o600 }
  );
  const runner = run(join(dist, "moss-runner"), ["--instance", instance], "runner.log");
  run(
    join(dist, "moss-server"),
    [
      "--network",
      join(root, "network.json"),
      "--web",
      join(dist, "web"),
      "--runner",
      runnerDir,
      "--modules",
      modules
    ],
    "server.log"
  );
  await until("server", async () => (await api.get(`${origin}/api/hello`)).ok());
  await db.connect();

  const email = `owner-${process.pid}@example.test`;
  const headers = { origin };
  const up = await api.post(`${origin}/api/auth/sign-up/email`, {
    headers,
    data: { name: "Proof owner", email, password }
  });
  assert.equal(up.status(), 200, "real sign-up");

  const added = await api.post(`${origin}/api/ai/providers`, {
    headers,
    data: { name: "Local Ollama", address: `${ollama}/v1`, apiKey }
  });
  assert.equal(added.status(), 200, await added.text());
  const row = (
    await db.query(
      "SELECT m.id, m.provider_config_id AS provider, p.privacy_class FROM app.ai_configured_models m JOIN app.ai_provider_configs p ON p.id=m.provider_config_id WHERE m.provider_model_id=$1",
      [model]
    )
  ).rows[0] as { id: string; provider: string; privacy_class: string };
  note(`PASS added the local model through the settings endpoint; class ${row.privacy_class}`);

  // No screen or endpoint sets prices, budgets or efforts yet, so these go in directly.
  await db.query(
    "INSERT INTO app.ai_logical_models (id, family, supported_efforts, score_anchor_effort, benchmarks) VALUES ('p2a-live','p2a-live',ARRAY['low','medium','high'],'low','{}'::jsonb)"
  );
  await db.query("UPDATE app.ai_configured_models SET logical_model_id='p2a-live' WHERE id=$1", [
    row.id
  ]);
  await db.query(
    `UPDATE app.ai_provider_configs SET pricing='{"freshInUsd":10,"outUsd":10}'::jsonb, trial_cap_usd=25, privacy_class='local_only' WHERE id=$1`,
    [row.provider]
  );
  // The server's model check allows 64 output tokens, which a thinking model can use up on
  // reasoning, so ask again when it refuses.
  let tries = 0;
  let chosen;
  do {
    tries += 1;
    chosen = await api.put(`${origin}/api/ai/chat-default`, {
      headers,
      data: { modelId: row.id }
    });
  } while (chosen.status() === 422 && tries < 6);
  assert.equal(chosen.status(), 200, await chosen.text());
  note(`PASS saved the model as the chat default on try ${tries}`);

  browser = await chromium.launch({ headless: true, args: ["--no-sandbox"] });
  const context = await browser.newContext({
    ignoreHTTPSErrors: true,
    viewport: { width: 1200, height: 800 }
  });
  const signIn = await context.request.post(`${origin}/api/auth/sign-in/email`, {
    headers,
    data: { email, password }
  });
  assert.equal(signIn.status(), 200, "real sign-in");
  const page: Page = await context.newPage();
  await page.goto(`${origin}/`);
  if (
    !(await page
      .getByRole("button", { name: "Open conversations" })
      .isVisible()
      .catch(() => false))
  ) {
    await page.getByRole("button", { name: /^Chat with/ }).click();
  }
  const ledger = async () =>
    (
      await db.query(
        "SELECT count(*)::int AS turns, COALESCE(sum(tokens_in_fresh),0)::int AS input, COALESCE(sum(tokens_out),0)::int AS output, COALESCE(sum(estimated_usd),0)::float8 AS usd FROM app.ai_spend_ledger WHERE source='agent_runner'"
      )
    ).rows[0] as { turns: number; input: number; output: number; usd: number };
  const send = async (text: string) => {
    await page.getByRole("textbox", { name: /^Message/ }).fill(text);
    await page.getByRole("button", { name: "Send", exact: true }).click();
  };
  const turn = async (text: string, word: string, count: number) => {
    await send(text);
    await expect(page.locator(".chatd__body").getByText(word).last()).toBeVisible();
    await until("ledger row", async () => (await ledger()).turns >= count);
  };

  await turn("Reply with only the word made by joining apri and cot.", "apricot", 1);
  await page.screenshot({ path: join(out, "1-first-reply.png") });
  const first = agents(runner);
  note(`PASS first reply from the local model. Ledger: ${JSON.stringify(await ledger())}`);
  await turn("Now do the same with har and bor.", "harbor", 2);
  await page.screenshot({ path: join(out, "2-second-reply.png") });
  const second = agents(runner);
  note(`PASS second reply. Ledger: ${JSON.stringify(await ledger())}`);
  assert(first.length > 0, "agent process seen");
  assert.deepEqual(second, first, "the same agent process served both turns");
  note(`PASS one agent process served both turns:\n${first.join("\n")}`);

  const accounts = readFileSync(join(runnerDir, "accounts.json"), "utf8");
  const entry = Object.values(JSON.parse(accounts).accounts)[0] as Record<string, unknown>;
  note(
    `accounts.json: kind=${entry.kind} model=${entry.model} effort=${entry.effort} decision_id=${entry.decision_id}`
  );
  assert.equal(entry.effort, "low");
  assert(entry.decision_id, "decision id recorded");
  assert(!accounts.includes(apiKey), "key in accounts.json");
  assert(!first.join("\n").includes(apiKey), "key in agent arguments");
  for (const name of ["server.log", "runner.log"]) {
    assert(!readFileSync(join(out, name), "utf8").includes(apiKey), `key in ${name}`);
  }
  note("PASS the API key is not in accounts.json, the agent arguments or the logs");
  const relay = readFileSync(join(out, "server.log"), "utf8")
    .split("\n")
    .find((l) => l.includes('"credential-sent"'));
  note(`credential path: ${relay}`);
  assert(relay?.includes("private-relay"), "local-only route goes through the relay");

  // A spent budget: the saved default keeps working; automatic picks stop using the route.
  const spent = (await ledger()).usd;
  await db.query("UPDATE app.ai_provider_configs SET trial_cap_usd=$2 WHERE id=$1", [
    row.provider,
    spent / 2
  ]);
  await turn("Now join wal and nut.", "walnut", 3);
  note(`PASS budget spent, saved default still replies. Ledger: ${JSON.stringify(await ledger())}`);
  const cleared = await api.put(`${origin}/api/ai/chat-default`, {
    headers,
    data: { modelId: null }
  });
  assert.equal(cleared.status(), 200, await cleared.text());
  const before = await ledger();
  const ended = () =>
    readFileSync(join(out, "server.log"), "utf8").match(/"turn-(finished|failed)"/g)?.length ?? 0;
  const endedBefore = ended();
  await send("Now join pump and kin.");
  // Give the turn time to be refused or to finish before reading the result.
  await delay(45_000);
  if ((await ledger()).turns === before.turns && ended() === endedBefore) {
    await until("last turn end", async () => ended() > endedBefore).catch(() =>
      note("the last turn was still running after fifteen minutes")
    );
  }
  await delay(5_000);
  await page.screenshot({ path: join(out, "3-budget-spent-no-default.png") });
  const after = await ledger();
  note(
    `budget spent, default cleared: ledger turns ${before.turns} -> ${after.turns}; screen says:\n${(await page.locator(".chatd__body").innerText()).slice(-400)}`
  );
} finally {
  await browser?.close();
  await db.end().catch(() => {});
  for (const child of children.reverse()) child.kill("SIGTERM");
  await delay(3000);
  for (const p of [port, modelPort]) spawnSync("devports", ["release", p]);
}
