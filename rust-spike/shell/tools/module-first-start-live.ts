/**
 * Times a new server's first-start module install on a real Rust server and a disposable
 * database. Use verify-gate.
 *
 * Starts the server, makes the owner account, then measures how long the module host takes to
 * answer and reads each module start step from the server log. Fails when the host is not up
 * within FIRST_START_LIMIT seconds (default 120), or when an install attempt fails.
 *
 * FIRST_START_SERVER  moss-server built with the module bundle (see people-devices-live.ts)
 * FIRST_START_OUT     scratch folder; each run keeps its server.log there
 */
import assert from "node:assert/strict";
import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import {
  closeSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  readFileSync,
  writeFileSync
} from "node:fs";
import { join } from "node:path";
import { once } from "node:events";
import { setTimeout as delay } from "node:timers/promises";
import { type APIRequestContext, request } from "@playwright/test";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use scripts/run-gate.sh");
const serverBinary = process.env.FIRST_START_SERVER!;
assert(serverBinary && existsSync(serverBinary), "FIRST_START_SERVER names a built moss-server");
const base = process.env.FIRST_START_OUT!;
assert(base, "FIRST_START_OUT names a scratch folder");
const limit = Number(process.env.FIRST_START_LIMIT ?? "120");
assert(Number.isFinite(limit) && limit > 0, "FIRST_START_LIMIT is a number of seconds");
mkdirSync(base, { recursive: true });
const out = mkdtempSync(join(base, "run-"));
const logPath = join(out, "server.log");

const urls = getMossDatabaseUrls();
const port = execFileSync("devports", ["claim", `js706-first-start-${process.pid}`], {
  encoding: "utf8"
}).trim();

let server: ChildProcess | undefined;
let owner: APIRequestContext | undefined;
let failed = false;
try {
  const origin = `https://localhost:${port}`;
  const headers = { origin };

  const web = join(out, "web");
  mkdirSync(web);
  writeFileSync(join(web, "index.html"), "<!doctype html><title>Moss</title>");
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
      auth_secret: "disposable-first-start-signing-fixture-706",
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
  // Hands the first-start install its database address, as the supervisor does.
  const dbProgram = join(out, "moss-db-stand-in.sh");
  writeFileSync(
    dbProgram,
    `#!/bin/sh\necho '${JSON.stringify({ install_url: urls.bootstrap })}'\n`,
    {
      mode: 0o700
    }
  );
  const emptyPath = join(out, "no-programs");
  mkdirSync(emptyPath, { mode: 0o700 });
  const log = openSync(logPath, "a", 0o600);
  server = spawn(serverBinary, ["serve", "--instance", out, "--web", web, "--modules", modules], {
    stdio: ["ignore", log, log],
    env: { PATH: emptyPath, MOSS_DB_PROGRAM: dbProgram, MOSS_TEST_REFRESH_DIAGNOSTICS: "1" }
  });
  closeSync(log);
  owner = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });

  for (let attempt = 0; ; attempt++) {
    assert(attempt < 480 && server.exitCode === null, "Rust server startup");
    try {
      if ((await owner.get("/api/hello")).status() === 200) break;
    } catch (error) {
      if (attempt === 479) throw error;
    }
    await delay(250);
  }
  const signedUp = Date.now();
  const first = await owner.post("/api/auth/sign-up/email", {
    headers,
    data: { email: "alex@example.test", name: "Alex Morgan", password: "temporary-first-start-706" }
  });
  assert.equal(first.status(), 200, "owner sign-up");
  let up: number | undefined;
  while (Date.now() - signedUp < Math.max(600, limit) * 1_000 && server.exitCode === null) {
    if ((await owner.get("/api/modules/catalog-view")).status() === 200) {
      up = Date.now();
      break;
    }
    await delay(1_000);
  }
  const seconds = up === undefined ? undefined : (up - signedUp) / 1000;
  console.log(`first-start: host answered ${seconds ?? "never"} s after the owner sign-up`);
  for (const line of readFileSync(logPath, "utf8").split("\n")) {
    if (
      /"component":"modules"|default module install failed|Module startup failed|module host is running|module_warm_up_done/.test(
        line
      )
    ) {
      console.log(`first-start log: ${line.slice(0, 300)}`);
    }
  }
  const startFailed =
    /default module install failed|"step":"startup-failed"|Module startup failed/.test(
      readFileSync(logPath, "utf8")
    );
  if (seconds === undefined || seconds > limit || startFailed) failed = true;
} finally {
  try {
    if (server && server.exitCode === null) {
      const ended = once(server, "exit");
      server.kill("SIGTERM");
      await ended;
    }
    await owner?.dispose();
  } finally {
    execFileSync("devports", ["release", port], { stdio: "ignore" });
  }
}
console.log(`first-start log kept at ${logPath}`);
if (failed) {
  console.log(`module-first-start FAIL (limit ${limit} s)`);
  process.exit(1);
}
console.log("module-first-start PASS");
