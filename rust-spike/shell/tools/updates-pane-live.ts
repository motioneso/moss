/**
 * This server / Updates on a real Rust server and a disposable database. Use verify-gate.
 *
 * The server runs from an installed layout (programs/versions/<v>) against a local signed feed
 * made by moss-app-update with its throwaway key. Proves Check now finds the signed release,
 * Install asks first and writes nothing when cancelled, a confirmed install runs the real
 * updater and reports its refusal next to the button while the server keeps running, health
 * carries only sizes and states, and a member is refused the pane and every update action.
 * No request interception or response rewriting.
 *
 * The disposable database is not an installed bundled database, so the real updater refuses
 * this server before it stops anything. The full switch is the update-switch CI runner's job.
 *
 * UPDATES_SERVER  built moss-server
 * UPDATES_TOOLS   folder with built moss-update and moss-app-update
 * UPDATES_WEB     web bundle (wasm, CSS, index.html)
 * UPDATES_OUT     scratch folder; screenshots land in UPDATES_OUT/shots when UPDATES_SHOTS=1
 */
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import {
  chmodSync,
  closeSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  readFileSync,
  realpathSync,
  writeFileSync
} from "node:fs";
import { createServer } from "node:https";
import { join, normalize } from "node:path";
import { once } from "node:events";
import { setTimeout as delay } from "node:timers/promises";
import { chromium, request, type Page } from "@playwright/test";
import pg from "pg";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use scripts/run-gate.sh");
const serverBinary = process.env.UPDATES_SERVER!;
const tools = process.env.UPDATES_TOOLS!;
const web = process.env.UPDATES_WEB!;
assert(serverBinary && existsSync(serverBinary), "UPDATES_SERVER names a built moss-server");
for (const tool of ["moss-update", "moss-app-update"])
  assert(tools && existsSync(join(tools, tool)), `UPDATES_TOOLS holds ${tool}`);
assert(web && existsSync(join(web, "index.html")), "UPDATES_WEB names a built web bundle");
const base = process.env.UPDATES_OUT!;
assert(base, "UPDATES_OUT names a scratch folder");
mkdirSync(base, { recursive: true });
const out = mkdtempSync(join(base, "run-"));
const shots = join(base, "shots");

// Installed layout: the server finds its program folder from its own path.
const programs = join(out, "programs");
const installed = join(programs, "versions", "7.0.0");
mkdirSync(installed, { recursive: true });
for (const [from, name] of [
  [serverBinary, "moss-server"],
  [join(tools, "moss-update"), "moss-update"]
]) {
  copyFileSync(from, join(installed, name));
  chmodSync(join(installed, name), 0o755);
}
writeFileSync(join(programs, "current"), "7.0.0");
// The updater writes its work folders beside the instance, so it gets a parent of its own.
const instance = join(out, "servers", "instance");
mkdirSync(instance, { recursive: true, mode: 0o700 });

// Register the server with its program folder, as a first install does, or the server refuses to start.
const realPrograms = realpathSync(programs);
const realInstance = realpathSync(instance);
writeFileSync(
  join(instance, "program-generation.json"),
  JSON.stringify({ programs: realPrograms, version: "7.0.0", instance: realInstance }),
  { mode: 0o600 }
);
mkdirSync(join(programs, "instances"), { mode: 0o700 });
writeFileSync(
  join(programs, "instances", `${createHash("sha256").update(realInstance).digest("hex")}.json`),
  JSON.stringify(realInstance),
  { mode: 0o600 }
);

const claim = (name: string) =>
  execFileSync("devports", ["claim", `${name}-${process.pid}`], { encoding: "utf8" }).trim();
const port = claim("js700-updates");
const feedPort = claim("js700-feed");
const origin = `https://localhost:${port}`;
const feedUrl = `https://127.0.0.1:${feedPort}`;
const openssl = (args: string[]) => execFileSync("openssl", args, { stdio: "ignore" });

// The feed: its own CA and server certificate, trusted by name from the program folder.
const feedDir = join(out, "feed");
mkdirSync(feedDir);
openssl([
  "req",
  "-x509",
  "-newkey",
  "rsa:2048",
  "-nodes",
  "-days",
  "1",
  "-subj",
  "/CN=Updates proof CA",
  "-addext",
  "basicConstraints=critical,CA:TRUE",
  "-addext",
  "keyUsage=critical,keyCertSign,cRLSign",
  "-keyout",
  join(out, "feed-ca.key"),
  "-out",
  join(out, "feed-ca.crt")
]);
openssl([
  "req",
  "-newkey",
  "rsa:2048",
  "-nodes",
  "-subj",
  "/CN=localhost",
  "-keyout",
  join(out, "feed.key"),
  "-out",
  join(out, "feed.csr")
]);
writeFileSync(
  join(out, "feed.ext"),
  "basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\nsubjectAltName=IP:127.0.0.1\n"
);
openssl([
  "x509",
  "-req",
  "-in",
  join(out, "feed.csr"),
  "-CA",
  join(out, "feed-ca.crt"),
  "-CAkey",
  join(out, "feed-ca.key"),
  "-CAcreateserial",
  "-days",
  "1",
  "-extfile",
  join(out, "feed.ext"),
  "-out",
  join(out, "feed.crt")
]);
const candidate = join(out, "candidate");
mkdirSync(candidate);
writeFileSync(
  join(candidate, "build.json"),
  JSON.stringify({
    version: "7.1.0",
    os: "linux",
    arch: process.arch === "arm64" ? "aarch64" : "x86_64"
  })
);
execFileSync("tar", ["-cf", join(feedDir, "7.1.0.tar"), "-C", candidate, "build.json"]);
writeFileSync(
  join(out, "release.json"),
  JSON.stringify([
    {
      os: "linux",
      arch: process.arch === "arm64" ? "aarch64" : "x86_64",
      version: "7.1.0",
      url: `${feedUrl}/7.1.0.tar`,
      file: join(feedDir, "7.1.0.tar"),
      schemaMin: 0,
      schemaMax: 9998
    }
  ])
);
execFileSync(
  join(tools, "moss-app-update"),
  ["release", join(out, "release.json"), join(out, "signed"), "1"],
  {
    stdio: "ignore"
  }
);
for (const name of ["index.json", "index.json.sig"])
  copyFileSync(join(out, "signed", name), join(feedDir, name));
copyFileSync(join(out, "signed", "public-key.txt"), join(programs, "trust.txt"));
copyFileSync(join(out, "feed-ca.crt"), join(programs, "feed-ca.crt"));
writeFileSync(
  join(programs, "update.json"),
  JSON.stringify({
    feed: feedUrl,
    keyId: "generated-ci",
    publicKey: "trust.txt",
    feedCa: "feed-ca.crt"
  })
);
// While set, the feed holds every answer, so a check stays running on demand.
let hold: Promise<void> | null = null;
let feedHit: () => void = () => {};
const feed = createServer(
  { key: readFileSync(join(out, "feed.key")), cert: readFileSync(join(out, "feed.crt")) },
  (req, res) => {
    const name = normalize(new URL(req.url ?? "/", feedUrl).pathname).replace(/^\/+/, "");
    const file = join(feedDir, name);
    if (!name || name.includes("..") || !existsSync(file)) {
      res.writeHead(404).end();
      return;
    }
    if (hold) feedHit();
    void (hold ?? Promise.resolve()).then(() => {
      if (!res.destroyed) res.writeHead(200).end(readFileSync(file));
    });
  }
);
feed.listen(Number(feedPort), "127.0.0.1");
await once(feed, "listening");

const urls = getMossDatabaseUrls();
const password = "temporary-updates-pane-fixture-700-password";
const root = new pg.Client({ connectionString: urls.bootstrap });
const admin = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
const member = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
const anonymous = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
openssl([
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
  join(instance, "key.pem"),
  "-out",
  join(instance, "certificate.pem")
]);
writeFileSync(
  join(instance, "credentials.json"),
  JSON.stringify({
    app_url: urls.app,
    auth_url: urls.auth,
    auth_secret: "disposable-updates-pane-signing-fixture-700",
    connector_key: "cd".repeat(32)
  }),
  { mode: 0o600 }
);
writeFileSync(
  join(instance, "network.json"),
  JSON.stringify({
    listen: `127.0.0.1:${port}`,
    origins: [origin],
    sharing: false,
    certificate: join(instance, "certificate.pem"),
    private_key: join(instance, "key.pem"),
    credentials: join(instance, "credentials.json")
  }),
  { mode: 0o600 }
);
// Module settings start the background jobs that health reports on.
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
// First-start module setup asks the database program for an installer login. This stand-in
// hands back the throwaway database's bootstrap login, so the job queue tables get created.
const dbProgram = join(out, "moss-db-stand-in.sh");
writeFileSync(dbProgram, `#!/bin/sh\necho '${JSON.stringify({ install_url: urls.bootstrap })}'\n`, {
  mode: 0o700
});
const log = openSync(join(out, "server.log"), "a", 0o600);
const server = spawn(
  join(installed, "moss-server"),
  ["serve", "--instance", instance, "--web", web, "--modules", modules],
  { stdio: ["ignore", log, log], env: { PATH: process.env.PATH, MOSS_DB_PROGRAM: dbProgram } }
);
closeSync(log);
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
  for (let attempt = 0; ; attempt++) {
    assert(attempt < 240 && server.exitCode === null, "Rust server startup");
    try {
      if ((await anonymous.get("/api/hello")).status() === 200) break;
    } catch (error) {
      if (attempt === 239) throw error;
    }
    await delay(250);
  }

  // The first account is the owner and administrator. The member is added inside
  // PostgreSQL with a copy of the disposable hash, so no credential leaves the database.
  const signup = await admin.post("/api/auth/sign-up/email", {
    headers,
    data: { email: "updates-admin@example.test", name: "Updates Admin", password }
  });
  assert.equal(signup.status(), 200, "owner sign-up");
  // Module setup creates the job queue once the owner exists. Wait so health reads settled.
  for (let i = 0; ; i++) {
    if (readFileSync(join(out, "server.log"), "utf8").includes("module host is running")) break;
    assert(i < 150 && server.exitCode === null, "module host never came up");
    await delay(1000);
  }
  const adminId = (await signup.json()).user.id as string;
  check(
    (await root.query("SELECT to_regclass('moss_queue.jobs') AS jobs")).rows[0].jobs !== null,
    "the installed-copy database has the job queue tables"
  );
  const memberId = randomUUID();
  await root.query(
    "INSERT INTO app.users(id,name,email,email_verified,created_at,updated_at,is_instance_admin,status) VALUES($1,'Updates Member','updates-member@example.test',false,now(),now(),false,'active')",
    [memberId]
  );
  await root.query(
    "INSERT INTO app.auth_accounts(id,account_id,provider_id,user_id,password,created_at,updated_at) SELECT $1::uuid,$2::uuid::text,'credential',$2::uuid,password,now(),now() FROM app.auth_accounts WHERE user_id=$3 AND provider_id='credential'",
    [randomUUID(), memberId, adminId]
  );
  const signin = await member.post("/api/auth/sign-in/email", {
    headers,
    data: { email: "updates-member@example.test", password }
  });
  assert.equal(signin.status(), 200, "member sign-in");

  // 1. A member is refused every update route, reads and actions alike.
  for (const [method, path] of [
    ["GET", "/api/updates"],
    ["GET", "/api/server/health"],
    ["POST", "/api/updates/check"],
    ["POST", "/api/updates/install"]
  ] as const) {
    const reply = await member.fetch(path, { method, headers, maxRedirects: 0 });
    check(reply.status() === 403, `member refused ${method} ${path} (${reply.status()})`);
    const said = String((await reply.json()).error ?? "");
    check(
      /admin/i.test(said) && !/manage modules/i.test(said),
      `member refusal says it needs an admin (${said})`
    );
  }
  check(!existsSync(join(programs, "update-check.json")), "member check wrote nothing");
  check(!existsSync(join(programs, "update-install.json")), "member install wrote nothing");

  // 2. Health carries only sizes and states.
  const health = await (await admin.get("/api/server/health", { headers })).json();
  mkdirSync(shots, { recursive: true });
  writeFileSync(join(shots, "admin-health.json"), JSON.stringify(health, null, 2));
  check(
    JSON.stringify(Object.keys(health).sort()) ===
      JSON.stringify(["database", "disks", "helpers", "now", "startedAt", "version"]),
    "health has only its fixed fields"
  );
  check(health.version === "7.0.0", `health names the installed version (${health.version})`);
  check(Number(health.database?.bytes) > 0, "health reads the database size");
  check(
    health.disks.length === 2 && health.disks.every((d: { total?: number }) => Number(d.total) > 0),
    "health reads both drives"
  );

  // 3. The real screen as the administrator.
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
  const shot = async (page: Page, name: string, selector = ".settings-frame") => {
    if (process.env.UPDATES_SHOTS !== "1") return;
    await page.locator(selector).screenshot({ path: join(shots, `${name}.png`) });
  };
  const pane = (page: Page) => page.locator(".settings-pane");
  const watch = (page: Page, who: string) =>
    page.on("pageerror", (e) =>
      check(false, `${who} page has no script error (${e.message.slice(0, 200)})`)
    );

  const adminPage = await (
    await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 } })
  ).newPage();
  watch(adminPage, "administrator");
  await signIn(adminPage, "updates-admin@example.test");
  await adminPage.goto(origin + "/settings/updates");
  await pane(adminPage).getByRole("button", { name: "Check now", exact: true }).waitFor({
    timeout: 30_000
  });
  await pane(adminPage).getByText("Running for").waitFor();
  const before = await pane(adminPage).innerText();
  check(before.includes("7.0.0"), "pane shows the installed version");
  for (const label of ["Database", "Data folder", "Backup folder", "Running for"])
    check(before.includes(label), `pane shows ${label}`);
  check(!before.includes("Couldn't read"), "every health line read");
  await shot(adminPage, "admin-updates-start");

  await pane(adminPage).getByRole("button", { name: "Check now", exact: true }).click();
  await pane(adminPage).getByText("Found 7.1.0").waitFor({ timeout: 100_000 });
  check(true, "Check now finds the signed 7.1.0 release");
  check(
    (await pane(adminPage).getByText("7.1.0 is ready").count()) > 0,
    "the version row says 7.1.0 is ready"
  );
  await shot(adminPage, "admin-updates-found");

  // A second check during a running check is told so, and the first still finishes normally.
  let release!: () => void;
  hold = new Promise<void>((done) => (release = done));
  const held = new Promise<void>((done) => (feedHit = done));
  const firstCheck = admin.post("/api/updates/check", { headers });
  try {
    await held;
    const secondCheck = await admin.post("/api/updates/check", { headers });
    const secondRow = await secondCheck.json();
    check(
      secondCheck.status() === 200 && /already checking/i.test(String(secondRow.busy ?? "")),
      `a second check during a running check is told it is already running (${secondCheck.status()}, ${secondRow.busy})`
    );
  } finally {
    release();
    hold = null;
  }
  const firstReply = await firstCheck;
  const firstRow = await firstReply.json();
  check(
    firstReply.status() === 200 &&
      firstRow.failed !== true &&
      !firstRow.busy &&
      firstRow.latest === "7.1.0",
    "the first check still finishes with the release"
  );

  // A later check that fails keeps the release it already found, with a plain cause.
  feed.closeAllConnections();
  await new Promise((done) => feed.close(done));
  const failedCheck = await admin.post("/api/updates/check", { headers });
  const failedRow = await failedCheck.json();
  check(
    failedCheck.status() === 200 && failedRow.failed === true,
    "a failed check answers with its row"
  );
  check(
    failedRow.latest === "7.1.0",
    `the failed check keeps the found release (${failedRow.latest})`
  );
  const cause = String(failedRow.checkError ?? "");
  check(
    /update server/i.test(cause) && !/https?:|127\.0\.0\.1|\//.test(cause),
    `the failed check names a plain cause (${cause})`
  );
  await adminPage.reload();
  await pane(adminPage).getByText("7.1.0 is ready").waitFor({ timeout: 30_000 });
  await pane(adminPage).getByRole("button", { name: "Install and restart", exact: true }).waitFor();
  await pane(adminPage).locator(".jds-action-status--failed").first().waitFor({ timeout: 30_000 });
  check(true, "after the failed check the pane still offers Install and shows the cause");
  await shot(adminPage, "admin-updates-failed-check-keeps-release");
  feed.listen(Number(feedPort), "127.0.0.1");

  const installButton = pane(adminPage).getByRole("button", {
    name: "Install and restart",
    exact: true
  });
  await installButton.click();
  const dialog = adminPage.getByRole("dialog");
  await dialog.getByText("Install Moss 7.1.0?").first().waitFor();
  await shot(adminPage, "admin-install-confirm", "dialog[open]");
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
  await dialog.waitFor({ state: "detached" });
  await delay(1_000);
  check(!existsSync(join(programs, "update-install.json")), "cancel starts nothing");

  await installButton.click();
  await dialog.getByRole("button", { name: "Install and restart", exact: true }).click();
  await dialog.waitFor({ state: "detached" });
  // The real updater refuses this database before it stops anything; the reason lands by the button.
  await pane(adminPage).locator(".jds-action-status--failed").first().waitFor({ timeout: 120_000 });
  const refused = (
    await pane(adminPage).locator(".jds-action-status--failed").first().innerText()
  ).trim();
  console.log(`refusal shown: ${refused}`);
  check(refused.length > 0, "the refusal shows next to the button");
  await shot(adminPage, "admin-install-refused");
  const record = JSON.parse(readFileSync(join(programs, "update-install.json"), "utf8"));
  check(record.state === "failed", `install record ends failed (${record.state})`);
  check(readFileSync(join(programs, "current"), "utf8").trim() === "7.0.0", "current is unchanged");
  check(!existsSync(join(instance, "update-fenced")), "the server was never fenced");
  check(server.exitCode === null, "the server process is still running");
  check((await anonymous.get("/api/hello")).status() === 200, "the server still answers");

  // Reload: the refusal stays on the row until the next action.
  await adminPage.reload();
  await pane(adminPage).locator(".jds-action-status--failed").first().waitFor({ timeout: 30_000 });
  check(true, "the refusal survives a reload");

  // A second Install while one runs is answered, not refused.
  await delay(500);
  const first = await admin.post("/api/updates/install", { headers });
  const second = await admin.post("/api/updates/install", { headers });
  const secondBody = await second.json();
  check(first.status() === 202, `the first install starts (${first.status()})`);
  check(
    second.status() === 202 && secondBody.alreadyRunning === true,
    `a second install is told it is already running (${second.status()})`
  );
  for (let i = 0; i < 120; i++) {
    const record = JSON.parse(readFileSync(join(programs, "update-install.json"), "utf8"));
    if (record.state !== "running") break;
    await delay(1000);
  }

  // 4. The member: no Updates in the list, and the address leads back to Settings.
  const memberPage = await (
    await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 } })
  ).newPage();
  watch(memberPage, "member");
  await signIn(memberPage, "updates-member@example.test");
  await memberPage.goto(origin + "/settings/updates");
  await memberPage.waitForURL((url) => url.pathname === "/settings");
  await pane(memberPage).getByRole("heading", { name: "Profile", exact: true }).waitFor();
  const memberNav = (await memberPage.locator(".settings-nav .lbl").allInnerTexts()).map((t) =>
    t.trim()
  );
  check(!memberNav.includes("Updates"), "member list hides Updates");
  check(
    (await memberPage.getByRole("button", { name: "Check now" }).count()) === 0,
    "member never sees Check now"
  );
  await shot(memberPage, "member-updates-address");

  // 5. Health after a minute idle: background jobs still read as running.
  await delay(65_000);
  const later = await (await admin.get("/api/server/health", { headers })).json();
  const jobs = later.helpers.find((h: { name: string }) => h.name === "Background jobs");
  check(jobs?.state === "running", `idle background jobs read running (${jobs?.state})`);
} finally {
  await browser?.close();
  if (server.exitCode === null) {
    const ended = once(server, "exit");
    server.kill("SIGTERM");
    await ended;
  }
  feed.close();
  if (connected) await root.end();
  await Promise.all([admin.dispose(), member.dispose(), anonymous.dispose()]);
  for (const claimed of [port, feedPort])
    execFileSync("devports", ["release", claimed], { stdio: "ignore" });
}
if (failures.length) {
  console.log(`FAILED ${failures.length}: ${failures.join("; ")}`);
  process.exit(1);
}
console.log("updates-pane-live PASS");
