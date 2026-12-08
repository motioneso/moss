/**
 * Live proof for finished-job deletion. Real release moss-server, real sign-up, real scheduler
 * firing the real diagnostics purge job (retention 300 s). The row must stay while fresh, then go.
 * Run only through scripts/run-gate.sh; every account and row is disposable.
 */
import assert from "node:assert/strict";
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { mkdirSync, mkdtempSync, openSync, readFileSync, rmSync, writeFileSync } from "node:fs";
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
const base = "/mnt/unity-nvme2/work/moss/js-job-retention";
const root = mkdtempSync(join(base, "live-"));
const password = "temporary-job-retention-password-not-a-real-secret-1";
const port = spawnSync("devports", ["claim", `job-retention-${process.pid}`], {
  encoding: "utf8"
}).stdout.trim();
assert(port, "devports claim");
const origin = `https://localhost:${port}`;
let server: ChildProcess | undefined;

for (const [manifest, args] of [
  ["rust-spike/shell/Cargo.toml", ["build", "--release", "-p", "moss-server"]],
  ["rust-spike/network/Cargo.toml", ["build", "--release", "--bin", "moss-network"]]
] as const) {
  const r = spawnSync(
    "cargo",
    ["+1.95.0", ...args, "--offline", "--locked", "--manifest-path", manifest],
    { stdio: "inherit" }
  );
  assert.equal(r.status, 0, `build ${manifest}`);
}

function call(method: string, path: string, cookie?: string, body?: unknown) {
  return new Promise<{ status: number; data: Record<string, unknown>; cookie: string }>(
    (resolve, reject) => {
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
            let data: Record<string, unknown> = {};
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
    }
  );
}
async function start(withModules = false) {
  const args = ["--network", join(root, "network.json"), "--web", join(root, "web")];
  if (withModules) args.push("--modules", join(root, "modules.json"));
  const dbProgram = join(root, "moss-db-stand-in.sh");
  writeFileSync(
    dbProgram,
    `#!/bin/sh\necho '${JSON.stringify({ install_url: urls.bootstrap })}'\n`,
    { mode: 0o700 }
  );
  server = spawn(join(bin, "moss-server"), args, {
    stdio: ["ignore", "ignore", openSync(join(root, "server.log"), "a")],
    env: { PATH: process.env.PATH, MOSS_DB_PROGRAM: dbProgram, MOSS_TEST_REFRESH_DIAGNOSTICS: "1" }
  });
  for (let i = 0; i < 300; i++) {
    assert(server.exitCode === null, "server exited at start");
    if ((await call("GET", "/api/hello").catch(() => ({ status: 0 }))).status === 200) break;
    await delay(200);
    assert(i < 299, "server start deadline");
  }
  for (let i = 0; withModules && i < 150; i++) {
    if (readFileSync(join(root, "server.log"), "utf8").includes("module host is running")) return;
    await delay(1000);
  }
  if (withModules) {
    console.log(
      "DIAG server.log",
      spawnSync("tail", ["-n", "20", join(root, "server.log")], { encoding: "utf8" }).stdout.slice(
        -3000
      )
    );
    throw new Error("module host never came up");
  }
}
async function stop(p?: ChildProcess) {
  if (p && p.exitCode === null) {
    p.kill("SIGTERM");
    await Promise.race([new Promise((r) => p.once("exit", r)), delay(10000)]);
  }
}

const admin = new pg.Client({ connectionString: urls.bootstrap });
const QUEUE = "diagnostics.log_purge";
const jobs = async () =>
  (
    await admin.query(
      "SELECT id, state, retention_seconds, finished_at, round(extract(epoch FROM now()-finished_at)) AS age_s FROM moss_queue.jobs WHERE queue=$1 ORDER BY finished_at NULLS LAST",
      [QUEUE]
    )
  ).rows;
async function fire(label: string) {
  const r = await admin.query(
    "UPDATE moss_queue.schedules SET next_at = now() - interval '1 second' WHERE queue=$1",
    [QUEUE]
  );
  assert(r.rowCount, "a saved schedule for the purge job");
  for (let i = 0; i < 120; i++) {
    const rows = await jobs();
    if (rows.some((j) => j.state === "completed")) return rows;
    await delay(1000);
  }
  throw new Error(`${label}: the purge job never completed`);
}
try {
  mkdirSync(join(root, "web"));
  writeFileSync(join(root, "web/index.html"), "<!doctype html><title>retention proof</title>");
  writeFileSync(
    join(root, "credentials.json"),
    JSON.stringify({
      app_url: urls.app,
      auth_url: urls.auth,
      auth_secret: "temporary-disposable-job-retention-signing-secret-1",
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
  await start();
  const up = await call("POST", "/api/auth/sign-up/email", undefined, {
    name: "Retention owner",
    email: `owner-${process.pid}@example.test`,
    password
  });
  assert.equal(up.status, 200, "real sign-up");
  const owner = (await admin.query("SELECT id FROM app.users WHERE is_instance_admin=true")).rows[0]
    .id as string;
  await stop(server);
  // The queue as it was before this change (no retention columns). Starting the module host
  // upgrades it, which is the path an existing install takes.
  await admin.query(
    readFileSync(join(process.cwd(), "rust-spike/platform/jobs/sql/0001_queue.sql"), "utf8")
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
      ai_key: "cd".repeat(32),
      notes_base: join(root, "notes")
    }),
    { mode: 0o600 }
  );
  await start(true);
  const cookie = (
    await call("POST", "/api/auth/sign-in/email", undefined, {
      email: `owner-${process.pid}@example.test`,
      password
    })
  ).cookie;
  assert(cookie, "sign-in");
  for (let i = 0; i < 60; i++) {
    const n = (
      await admin.query("SELECT count(*)::int AS n FROM moss_queue.schedules WHERE queue=$1", [
        QUEUE
      ])
    ).rows[0].n;
    if (n) break;
    await delay(1000);
  }
  const first = await fire("first");
  console.log("RETENTION after first run:", JSON.stringify(first));
  assert.equal(first.length, 1);
  assert.equal(first[0].retention_seconds, 300, "the kind's declared retention is on the row");
  const firstId = first[0].id;
  const t0 = Date.now();
  await delay(150000);
  const mid = await jobs();
  console.log("RETENTION at ~150 s (still inside retention):", JSON.stringify(mid));
  assert(
    mid.some((j) => j.id === firstId),
    "row kept inside its retention"
  );
  while (Date.now() - t0 < 305000) await delay(1000);
  let gone = false;
  for (let i = 0; i < 150 && !gone; i++) {
    gone = !(await jobs()).some((j) => j.id === firstId);
    if (!gone) await delay(1000);
  }
  console.log(
    "RETENTION after retention passed:",
    JSON.stringify(await jobs()),
    `(${Math.round((Date.now() - t0) / 1000)} s after finishing)`
  );
  assert(gone, "the finished row is deleted once past retention");
  const second = await fire("second");
  console.log("RETENTION fresh row after deletion:", JSON.stringify(second));
  assert(second.length === 1 && second[0].id !== firstId, "a fresh row exists and stays");
  await delay(70000);
  assert(
    (await jobs()).some((j) => j.id === second[0].id),
    "fresh row survives a later sweep"
  );
  console.log(
    "PASS a finished purge job was kept inside its 300 s retention, deleted after it, and a fresh one survived the next sweeps"
  );
} finally {
  await stop(server);
  spawnSync("devports", ["release", port]);
  await admin.end().catch(() => {});
  rmSync(root, { recursive: true, force: true });
}
