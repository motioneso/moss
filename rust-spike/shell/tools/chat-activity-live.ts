/**
 * Live proof for chat-turn activity rows. Real release moss-server, real sign-in, real database,
 * the real runner driving the real Claude CLI (the person's own sign-in, cheapest model).
 * Run only through scripts/run-gate.sh; every account and row is disposable.
 */
import assert from "node:assert/strict";
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import {
  mkdirSync,
  mkdtempSync,
  openSync,
  rmSync,
  writeFileSync,
  existsSync,
  realpathSync
} from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import https from "node:https";
import pg from "pg";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use verify-gate");
const target = process.env.CARGO_TARGET_DIR!;
assert(target, "Use a task-owned CARGO_TARGET_DIR");
const bin = join(target, "release");
const urls = getMossDatabaseUrls();
const base = "/mnt/unity-nvme2/work/moss/js-activity";
const root = mkdtempSync(join(base, "live-"));
const runnerDir = mkdtempSync(join("/mnt/unity-nvme2/work", "jr-"));
const tmpHome = realpathSync(mkdtempSync(join(base, "tmp-")));
const password = "temporary-chat-activity-password-not-a-real-secret-1";
const port = spawnSync("devports", ["claim", `chat-activity-${process.pid}`], {
  encoding: "utf8"
}).stdout.trim();
assert(port, "devports claim");
const origin = `https://localhost:${port}`;
let server: ChildProcess | undefined;
let runner: ChildProcess | undefined;

for (const [manifest, args] of [
  ["rust-spike/shell/Cargo.toml", ["build", "--release", "-p", "moss-server"]],
  ["rust-spike/network/Cargo.toml", ["build", "--release", "--bin", "moss-network"]],
  ["rust-spike/agents/Cargo.toml", ["build", "--release", "--bins"]]
] as const) {
  const r = spawnSync(
    "cargo",
    ["+1.95.0", ...args, "--offline", "--locked", "--manifest-path", manifest],
    { stdio: "inherit" }
  );
  assert.equal(r.status, 0, `build ${manifest}`);
}

function call(method: string, path: string, cookie?: string, body?: unknown) {
  return new Promise<{ status: number; data: unknown; cookie: string }>((resolve, reject) => {
    const bytes = body === undefined ? undefined : JSON.stringify(body);
    const req = https.request(
      origin + path,
      {
        rejectUnauthorized: false,
        agent: false,
        method,
        headers: {
          ...(cookie ? { cookie } : {}),
          ...(bytes
            ? {
                origin,
                "content-type": "application/json",
                "content-length": Buffer.byteLength(bytes)
              }
            : {})
        }
      },
      (res) => {
        const chunks: Buffer[] = [];
        res.on("data", (c: Buffer) => chunks.push(c));
        res.on("end", () => {
          const raw = Buffer.concat(chunks).toString();
          let data: unknown = {};
          try {
            data = JSON.parse(raw);
          } catch {
            /* not json */
          }
          resolve({
            status: res.statusCode!,
            data,
            cookie: res.headers["set-cookie"]?.[0]?.split(";")[0] ?? ""
          });
        });
      }
    );
    req.setTimeout(20000, () => req.destroy(new Error("HTTPS deadline")));
    req.on("error", reject);
    req.end(bytes);
  });
}
async function start(withRunner: boolean) {
  const args = ["--network", join(root, "network.json"), "--web", join(root, "web")];
  if (withRunner) args.push("--runner", runnerDir);
  server = spawn(join(bin, "moss-server"), args, {
    stdio: ["ignore", "ignore", openSync(join(root, "server.log"), "a")],
    env: { PATH: process.env.PATH }
  });
  for (let i = 0; i < 300; i++) {
    assert(server.exitCode === null, "server exited at start");
    if ((await call("GET", "/api/hello").catch(() => ({ status: 0 }))).status === 200) return;
    await delay(200);
  }
  throw new Error("server start deadline");
}
async function stop(p?: ChildProcess) {
  if (p && p.exitCode === null) {
    p.kill("SIGTERM");
    await Promise.race([new Promise((r) => p.once("exit", r)), delay(10000)]);
  }
}

const admin = new pg.Client({ connectionString: urls.bootstrap });
const app = new pg.Client({ connectionString: urls.app });
try {
  mkdirSync(join(root, "web"));
  writeFileSync(join(root, "web/index.html"), "<!doctype html><title>activity proof</title>");
  writeFileSync(
    join(root, "credentials.json"),
    JSON.stringify({
      app_url: urls.app,
      auth_url: urls.auth,
      auth_secret: "temporary-disposable-chat-activity-signing-secret-1",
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
  assert.equal(
    spawnSync(join(bin, "moss-network"), ["local-certificate", join(root, "tls"), origin], {
      stdio: "ignore"
    }).status,
    0,
    "certificate"
  );
  await admin.connect();
  await app.connect();

  await start(false);
  const up = await call("POST", "/api/auth/sign-up/email", undefined, {
    name: "Activity owner",
    email: `owner-${process.pid}@example.test`,
    password
  });
  assert.equal(up.status, 200, "real sign-up");
  const owner = (await admin.query("SELECT id FROM app.users WHERE is_instance_admin=true")).rows[0]
    .id as string;
  const second = (await admin.query("SELECT gen_random_uuid() AS id")).rows[0].id as string;
  const secondEmail = `second-${process.pid}@example.test`;
  await admin.query(
    "INSERT INTO app.users (id, name, email, email_verified, created_at, updated_at, is_instance_admin, status) VALUES ($1,'Second',$2,false,now(),now(),false,'active')",
    [second, secondEmail]
  );
  await admin.query(
    "INSERT INTO app.auth_accounts (id, account_id, provider_id, user_id, password, created_at, updated_at) SELECT gen_random_uuid(), $1::uuid::text, 'credential', $1::uuid, password, now(), now() FROM app.auth_accounts WHERE user_id=$2::uuid AND provider_id='credential'",
    [second, owner]
  );
  await stop(server);

  chmodSyncDir(runnerDir);
  writeFileSync(
    join(root, "runner.json"),
    JSON.stringify({
      root: runnerDir,
      gateway_bin: join(bin, "moss-tool-gateway"),
      confine_bin: null,
      accounts: {
        [owner]: {
          kind: "claude",
          program: join(homedir(), ".local/bin/claude"),
          sign_in_home: homedir(),
          person_home: true,
          model: "claude-haiku-5-5"
        }
      }
    }),
    { mode: 0o600 }
  );
  runner = spawn(join(bin, "moss-runner"), [join(root, "runner.json")], {
    stdio: ["ignore", "ignore", openSync(join(root, "runner.log"), "a")],
    env: { ...process.env, TMPDIR: tmpHome }
  });
  for (let i = 0; i < 100 && !existsSync(join(runnerDir, "runner.sock")); i++) await delay(200);
  assert(existsSync(join(runnerDir, "runner.sock")), "runner socket");
  await start(true);

  const cookie = (
    await call("POST", "/api/auth/sign-in/email", undefined, {
      email: `owner-${process.pid}@example.test`,
      password
    })
  ).cookie;
  const secondCookie = (
    await call("POST", "/api/auth/sign-in/email", undefined, { email: secondEmail, password })
  ).cookie;
  assert(cookie && secondCookie, "both sign-ins");
  const sent = await call("POST", "/api/chat/messages", cookie, {
    text: "Reply with the single word ok."
  });
  assert([200, 202].includes(sent.status), `send ${sent.status} ${JSON.stringify(sent.data)}`);
  let rows: { kind: string; input_tokens: number; output_tokens: number }[] = [];
  const scoped = async (who: string, sql: string) => {
    await app.query("BEGIN");
    try {
      await app.query(
        "SELECT set_config('app.actor_user_id',$1,true),set_config('app.request_id','chat-activity-proof',true)",
        [who]
      );
      return (await app.query(sql)).rows;
    } finally {
      await app.query("ROLLBACK");
    }
  };
  const logSql =
    "SELECT kind, action_code, outcome, model_name, input_tokens, output_tokens, fact_counts, turn_id FROM app.moss_model_activity_log ORDER BY occurred_at";
  for (let i = 0; i < 90 && rows.length === 0; i++) {
    await delay(2000);
    rows = await scoped(owner, logSql);
  }
  if (rows.length === 0) {
    const thread = await call("GET", "/api/chat/thread", cookie);
    console.log("DIAG send", sent.status, JSON.stringify(sent.data).slice(0, 300));
    console.log("DIAG thread", JSON.stringify(thread.data).slice(0, 1200));
    for (const f of ["server.log", "runner.log"]) {
      const t = spawnSync("tail", ["-n", "15", join(root, f)], { encoding: "utf8" }).stdout;
      console.log(`DIAG ${f}`, t.replace(/\s+$/, "").slice(-1500));
    }
  }
  console.log("ACTIVITY owner rows:", JSON.stringify(rows));
  const detail = await scoped(
    owner,
    "SELECT length(quote) AS quote_length, jsonb_array_length(steps) AS steps, expires_at > now() AS live FROM app.moss_activity_detail"
  );
  console.log("ACTIVITY owner detail:", JSON.stringify(detail));
  const theirs = await scoped(second, logSql);
  const theirDetail = await scoped(second, "SELECT 1 FROM app.moss_activity_detail");
  console.log(
    "ACTIVITY second account rows:",
    JSON.stringify(theirs),
    "detail:",
    JSON.stringify(theirDetail)
  );
  assert.equal(rows.length, 1, "one row for the one turn");
  assert.equal(rows[0].kind, "chat");
  assert(rows[0].input_tokens > 0 && rows[0].output_tokens > 0, "counts from the real Claude");
  assert.equal(detail.length, 1);
  assert.equal(theirs.length, 0);
  assert.equal(theirDetail.length, 0);
  console.log(
    "PASS real chat turn on the release build left one chat row with counts and a detail; a second account sees none"
  );
} finally {
  await stop(server);
  await stop(runner);
  spawnSync("devports", ["release", port]);
  await admin.end().catch(() => {});
  await app.end().catch(() => {});
  for (const d of [root, runnerDir, tmpHome]) rmSync(d, { recursive: true, force: true });
}
function chmodSyncDir(d: string) {
  mkdirSync(d, { recursive: true, mode: 0o700 });
}
