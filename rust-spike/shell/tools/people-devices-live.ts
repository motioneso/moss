/**
 * Settings / This server, People and Devices, on a real Rust server and a disposable database.
 * Use verify-gate.
 *
 * Proves that the front door refuses sign-ups once an owner exists while New sign-ups is off,
 * that with it on a second device signs up over the network address and waits, that an
 * administrator approves, rejects, promotes, demotes, deactivates and reactivates accounts
 * through the screen,
 * that removing a device signs its credential out, and that a member sees and removes only their
 * own devices.
 * No request interception or rewriting.
 *
 * Devices link through the real pairing routes, so the server installs its bundled Meetings
 * package on first start.
 *
 * The owner turns Sharing on through the product's own switch. The operating system firewall
 * prompt is scripted to approve, and the server runs with an empty PATH, so the box firewall is
 * never probed or changed. A release build ignores the scripted prompt, so the server is a debug
 * build that carries the module bundle:
 *
 *   python3 rust-spike/shell/tools/build-native-bundle.py <bundle>
 *   MOSS_COMPILED_BUNDLE=<bundle>/release/compiled_bundle.rs cargo build -p moss-server
 *
 * and is copied into a folder holding build.sh's other output.
 *
 * PEOPLE_SERVER  that debug moss-server
 * PEOPLE_WEB     web bundle (wasm, CSS, index.html)
 * PEOPLE_OUT     scratch folder; screenshots land in PEOPLE_OUT/shots when PEOPLE_SHOTS=1
 * PEOPLE_LAN     this computer's network address (default: the default route's source); the
 *                server shares on it, and the second device reaches Moss there
 */
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { closeSync, existsSync, mkdirSync, mkdtempSync, openSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { once } from "node:events";
import { setTimeout as delay } from "node:timers/promises";
import {
  chromium,
  request,
  type APIRequestContext,
  type Locator,
  type Page
} from "@playwright/test";
import pg from "pg";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use scripts/run-gate.sh");
const serverBinary = process.env.PEOPLE_SERVER!;
const web = process.env.PEOPLE_WEB!;
assert(serverBinary && existsSync(serverBinary), "PEOPLE_SERVER names a built moss-server");
assert(web && existsSync(join(web, "index.html")), "PEOPLE_WEB names a built web bundle");
const base = process.env.PEOPLE_OUT!;
assert(base, "PEOPLE_OUT names a scratch folder");
mkdirSync(base, { recursive: true });
const out = mkdtempSync(join(base, "run-"));
const shots = join(base, "shots");

const urls = getMossDatabaseUrls();
const port = execFileSync("devports", ["claim", `js699-people-${process.pid}`], {
  encoding: "utf8"
}).trim();
const origin = `https://localhost:${port}`;

// The source address of the default route, so link-local and bridge addresses are skipped.

const lan =
  process.env.PEOPLE_LAN ??
  /\bsrc (\S+)/.exec(
    execFileSync("ip", ["-4", "route", "get", "1.1.1.1"], { encoding: "utf8" })
  )?.[1];
assert(
  lan && !lan.startsWith("127.") && !lan.startsWith("169.254."),
  "PEOPLE_LAN names a network address"
);
const lanOrigin = `https://${lan}:${port}`;
const password = "temporary-people-fixture-699-password";
const root = new pg.Client({ connectionString: urls.bootstrap });
const owner = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
const jamie = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
const anonymous = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
const remote = await request.newContext({ baseURL: lanOrigin, ignoreHTTPSErrors: true });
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
    `subjectAltName=DNS:localhost,IP:${lan}`,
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
    auth_secret: "disposable-people-signing-fixture-699",
    connector_key: "cd".repeat(32)
  }),
  { mode: 0o600 }
);
writeFileSync(
  join(out, "network.json"),
  JSON.stringify({
    listen: `${lan}:${port}`,
    origins: [origin, lanOrigin],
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
// Meetings owns device linking; this stand-in hands the first-start install its database address.
const dbProgram = join(out, "moss-db-stand-in.sh");
writeFileSync(dbProgram, `#!/bin/sh\necho '${JSON.stringify({ install_url: urls.bootstrap })}'\n`, {
  mode: 0o700
});

// Stands in for the operating system firewall prompt and approves the rule Moss asks for.

const firewallPrompt = join(out, "firewall-prompt");
writeFileSync(
  firewallPrompt,
  `#!/bin/sh
set -eu
[ "$2" = firewall-rule ] || exit 1
action=$3
shift 3
[ "$action" = remove ] && exit 0
name=
port=
while [ "$#" -gt 1 ]; do
  case "$1" in
    --name) name=$2 ;;
    --port) port=$2 ;;
  esac
  shift 2
done
[ -n "$name" ] && [ -n "$port" ] || exit 1
printf 'moss-firewall-confirmed:%s:%s\\n' "$name" "$port"
`,
  { mode: 0o700 }
);
const emptyPath = join(out, "no-programs");
mkdirSync(emptyPath, { mode: 0o700 });
const log = openSync(join(out, "server.log"), "a", 0o600);
const server = spawn(
  serverBinary,
  ["serve", "--instance", out, "--web", web, "--modules", modules],
  {
    stdio: ["ignore", log, log],
    env: {
      PATH: emptyPath,
      MOSS_DB_PROGRAM: dbProgram,
      MOSS_FIREWALL_STAND_IN: firewallPrompt,
      MOSS_TEST_REFRESH_DIAGNOSTICS: "1"
    }
  }
);
closeSync(log);
const headers = { origin };
const lanHeaders = { origin: lanOrigin };
const failures: string[] = [];
function check(ok: boolean, label: string) {
  console.log(`${ok ? "PASS" : "FAIL"}: ${label}`);
  if (!ok) failures.push(label);
}
// The server takes five sign-in or sign-up tries a minute from one address, so the script keeps
// any 61 seconds to five tries.
const tries: number[] = [];
async function pace() {
  if (tries.length >= 5) await delay(Math.max(0, tries[tries.length - 5] + 61_000 - Date.now()));
  tries.push(Date.now());
}
// A sign-up from another device, through the network address.
async function signUp(name: string, email: string) {
  await pace();
  return remote.post("/api/auth/sign-up/email", {
    headers: lanHeaders,
    data: { name, email, password }
  });
}
async function signInApi(person: APIRequestContext, email: string) {
  await pace();
  return person.post("/api/auth/sign-in/email", { headers, data: { email, password } });
}
const userId = async (email: string) =>
  (await root.query("SELECT id FROM app.users WHERE email = $1", [email])).rows[0]?.id as
    | string
    | undefined;
const sha = (text: string) => createHash("sha256").update(text).digest("base64url");
// Installs Meetings as an admin does on the Modules screen: review, then install. Meetings owns
// device linking and is not one of the modules a new server installs by itself.
async function installMeetings(person: APIRequestContext) {
  const step = async (path: string, data?: object) => {
    const reply = data ? await person.post(path, { headers, data }) : await person.get(path);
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
  // The list answers 503 until the first-start install, which retries after 30 s, has finished.
  let catalog = await person.get("/api/modules/catalog-view");
  for (let attempt = 0; catalog.status() === 503 && attempt < 90; attempt++) {
    await delay(2_000);
    catalog = await person.get("/api/modules/catalog-view");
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
// Links a device the way the apps do: ask, approve as its owner, then redeem the credential.
async function link(person: APIRequestContext, name: string, platform: "macos" | "android") {
  const verifier = randomBytes(32).toString("base64url");
  const ask = () =>
    anonymous.post("/api/companion/pair", {
      headers,
      data: {
        deviceName: name,
        platform,
        appVersion: "1.0",
        osVersion: "15",
        verifierHash: sha(verifier)
      }
    });
  // Linking answers 503 until the first-start install has Meetings running. The pace stays
  // inside the 20 link requests a minute one address may make.
  let asked = await ask();
  for (let attempt = 0; asked.status() === 503 && attempt < 36; attempt++) {
    await delay(5_000);
    asked = await ask();
  }
  assert.equal(asked.status(), 200, `link request for ${name}`);
  const { attemptId, approvalPath } = await asked.json();
  const code = String(approvalPath).split("#code=")[1];
  const decided = await person.post("/api/companion/pair/decide", {
    headers,
    data: { code, decision: "approve" }
  });
  assert.equal(decided.status(), 200, `approve ${name}: ${await decided.text()}`);
  const redeemed = await anonymous.post("/api/companion/pair/redeem", {
    headers,
    data: { attemptId, verifier }
  });
  assert.equal(redeemed.status(), 200, `redeem ${name}`);
  const body = await redeemed.json();
  return { id: body.device.id as string, token: body.credential as string };
}
const heartbeat = (token: string) =>
  anonymous.post("/api/companion/heartbeat", {
    headers: { ...headers, authorization: `Bearer ${token}` },
    data: { appVersion: "1.0", osVersion: "15" }
  });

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

  // The first account is the owner, made on this computer.
  await pace();
  const first = await owner.post("/api/auth/sign-up/email", {
    headers,
    data: { email: "alex@example.test", name: "Alex Morgan", password }
  });
  assert.equal(first.status(), 200, "owner sign-up");

  // The owner shares Moss on the network address, as the Sharing screen does.

  await assert.rejects(anonymous.get(`${lanOrigin}/api/hello`), /ECONNREFUSED/);
  const shared = await owner.put("/api/network", { headers, data: { sharing: true } });
  assert.equal(shared.status(), 200, `sharing on: ${await shared.text()}`);
  assert.equal((await remote.get("/api/hello")).status(), 200, "the network address answers");

  // New sign-ups starts off: the network address is refused, and so is this computer.
  const closed = await anonymous.get("/api/sign-up/status");
  check((await closed.json()).open === false, "new sign-ups start off");
  const late = await signUp("Late Comer", "late@example.test");
  check(
    late.status() === 403 && (await late.json()).code === "setup_is_local_only",
    `a sign-up from another device is refused while off (${late.status()})`
  );
  await pace();
  const local = await anonymous.post("/api/auth/sign-up/email", {
    headers,
    data: { name: "Late Comer", email: "late@example.test", password }
  });
  check(
    local.status() === 403 && (await local.json()).code === "setup_is_complete",
    `a sign-up on this computer is refused while off (${local.status()})`
  );
  check((await userId("late@example.test")) === undefined, "no account made while off");

  browser = await chromium.launch({ args: ["--no-sandbox", "--force-prefers-reduced-motion"] });
  const signIn = async (page: Page, email: string) => {
    await pace();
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
  const shot = async (target: Locator, name: string) => {
    if (process.env.PEOPLE_SHOTS !== "1") return;
    mkdirSync(shots, { recursive: true });
    await target.screenshot({ path: join(shots, `${name}.png`) });
  };
  const section = (page: Page, title: string) =>
    page.locator(".jds-setting-section").filter({
      has: page.getByRole("heading", { name: title, exact: true })
    });
  const item = (page: Page, name: string) =>
    page.locator(".jds-rows > li").filter({
      has: page.locator(".jds-rows__title", { hasText: new RegExp(`^${name}`) })
    });
  const says = async (scope: Locator, text: string, label: string) => {
    try {
      await scope
        .locator(".jds-action-status", { hasText: text })
        .first()
        .waitFor({ timeout: 15_000 });
      check(true, label);
    } catch {
      check(
        false,
        `${label} (${(await scope.locator(".jds-action-status").allInnerTexts()).join(" | ")})`
      );
    }
  };
  const fits = (page: Page) =>
    page.evaluate(() => document.documentElement.scrollWidth <= innerWidth);
  // Opens the confirm dialog and, when a name is asked for, proves the button waits for it.
  const confirm = async (page: Page, button: string, typed: string | null, shotName?: string) => {
    const dialog = page.getByRole("dialog");
    await dialog.waitFor();
    const yes = dialog.getByRole("button", { name: button, exact: true });
    if (typed) {
      check(await yes.isDisabled(), `${button} waits for the typed name`);
      await dialog.getByLabel(`Type ${typed} to confirm`).fill(typed.slice(0, -1));
      check(await yes.isDisabled(), `${button} stays off for a partial name`);
      await dialog.getByLabel(`Type ${typed} to confirm`).fill(typed);
    }
    if (shotName) await shot(dialog, shotName);
    await yes.click();
    await dialog.waitFor({ state: "detached" });
  };

  const desk = await browser.newContext({
    ignoreHTTPSErrors: true,
    viewport: { width: 1440, height: 900 },
    colorScheme: "light"
  });
  const admin = await desk.newPage();
  watch(admin, "administrator");
  await signIn(admin, "alex@example.test");
  await open(admin, "/settings/people", "People");
  const pane = admin.locator(".you-pane");
  const signups = section(admin, "Sign-ups");
  const toggle = signups.getByLabel("Allow new sign-ups");
  // The switch is disabled until the saved value has loaded.
  await admin.waitForFunction(() => {
    const input = document.querySelector<HTMLInputElement>(
      "input[aria-label='Allow new sign-ups']"
    );
    return input !== null && !input.disabled;
  });
  check(!(await toggle.isChecked()), "People shows New sign-ups off");

  // A second device on the network sees sign-ups closed.
  const handset = await browser.newContext({
    ignoreHTTPSErrors: true,
    viewport: { width: 390, height: 844 },
    colorScheme: "light"
  });
  const phone = await handset.newPage();
  watch(phone, "second device");
  const panel = phone.locator(".auth-panel");
  await phone.goto(lanOrigin + "/sign-up");
  await panel.getByText("Moss is not taking new accounts.").waitFor();
  check((await phone.locator("form#sign-up").count()) === 0, "the closed page offers no form");
  check(await fits(phone), "the closed sign-up page fits a phone");
  await shot(panel, "sign-up-closed");

  // The administrator turns New sign-ups on.
  await signups.locator(".jds-switch").click();
  await says(signups, "Sign-ups allowed", "turning sign-ups on reports on the section");
  check(await toggle.isChecked(), "New sign-ups is on");
  await shot(signups, "people-sign-ups-on");
  const audit0 = await root.query(
    "SELECT count(*)::int AS n FROM app.admin_audit_events WHERE action = 'registration.update'"
  );
  check(audit0.rows[0].n === 1, "turning sign-ups on is in the audit log");

  // Jamie signs up on the second device and waits.
  await phone.goto(lanOrigin + "/sign-in");
  await phone.getByRole("link", { name: "Create an account" }).click();
  await phone.getByLabel("Name", { exact: true }).fill("Jamie Cole");
  await phone.getByLabel("Email", { exact: true }).fill("jamie@example.test");
  await phone.getByLabel("Password", { exact: true }).fill(password);
  await pace();
  await phone.getByRole("button", { name: "Create account", exact: true }).click();
  await panel
    .getByText("Account created. Your account is waiting for an admin to approve it.")
    .waitFor();
  check(await fits(phone), "the sign-up page fits a phone");
  await shot(panel, "sign-up-waiting");
  await phone.goto(lanOrigin + "/today");
  check(new URL(phone.url()).pathname === "/sign-in", "a waiting account is sent to sign in");
  await panel.getByText("Your account is waiting for an admin to approve it.").waitFor();
  await shot(panel, "sign-in-waiting");

  // Two more sign-ups from the network address.
  for (const [name, email] of [
    ["Sam Lee", "sam@example.test"],
    ["Rita Reed", "rita@example.test"]
  ]) {
    const made = await signUp(name, email);
    check(made.status() === 200, `${name} signs up from another device (${made.status()})`);
  }
  const pending = await root.query(
    "SELECT count(*)::int AS n FROM app.users WHERE status = 'pending' AND NOT is_instance_admin"
  );
  check(pending.rows[0].n === 3, "three accounts wait for approval");
  // Sign-in hands out a session, but every request on it is refused until approval.
  await signInApi(jamie, "jamie@example.test");
  for (const path of ["/api/me", "/api/admin/users", "/api/admin/devices"]) {
    const held = await jamie.get(path, { headers });
    check(
      held.status() === 403 && (await held.json()).code === "account_pending_approval",
      `a waiting account is refused at ${path} (${held.status()})`
    );
  }

  await open(admin, "/settings/people", "People");
  const waiting = section(admin, "Waiting for approval");
  await item(admin, "Rita Reed").waitFor();
  check(
    (await item(admin, "Alex Morgan").getByRole("button").count()) === 0,
    "your own row offers no actions"
  );
  check(
    (await item(admin, "Alex Morgan").innerText()).includes("(you)"),
    "your own row is marked (you)"
  );
  const paneText = await pane.innerText();
  check(!paneText.includes("@example.test"), "People shows no email addresses");
  await shot(pane, "people-admin-waiting");

  // Approve Jamie and Sam; reject Rita.
  await item(admin, "Jamie Cole").getByRole("button", { name: "Approve" }).click();
  await says(
    waiting,
    "Jamie Cole approved. They can sign in now.",
    "approve reports on the section"
  );
  await item(admin, "Jamie Cole").getByRole("button", { name: "Make admin" }).waitFor();
  await shot(pane, "people-admin-approved");
  await item(admin, "Sam Lee").getByRole("button", { name: "Approve" }).click();
  await says(waiting, "Sam Lee approved.", "second approval reports");
  await item(admin, "Rita Reed").getByRole("button", { name: "Reject" }).click();
  await confirm(admin, "Reject", "Rita Reed", "people-reject-dialog");
  await says(waiting, "Rita Reed was rejected", "reject reports on the section");
  check((await userId("rita@example.test")) === undefined, "the rejected sign-up is deleted");
  await waiting.locator(".jds-caption", { hasText: "No one is waiting." }).waitFor();
  await shot(pane, "people-admin-rejected");
  check((await signInApi(jamie, "jamie@example.test")).status() === 200, "approved Jamie signs in");
  check((await jamie.get("/api/me", { headers })).status() === 200, "approved Jamie reaches Moss");
  await pace();
  const rita = await remote.post("/api/auth/sign-in/email", {
    headers: lanHeaders,
    data: { email: "rita@example.test", password }
  });
  check(rita.status() === 401, `the rejected account cannot sign in (${rita.status()})`);

  // Jamie signs in afresh on the second device and gets in. Today's sections come from modules,
  // so the shot waits for the first-start module install to finish.

  let modulesUp = false;
  for (let attempt = 0; attempt < 90 && !modulesUp; attempt++) {
    modulesUp = (await owner.get("/api/modules/catalog-view")).status() === 200;
    if (!modulesUp) await delay(2_000);
  }
  assert(modulesUp, "the first-start module install finished within 3 minutes");
  await handset.clearCookies();
  await phone.goto(lanOrigin + "/sign-in");
  await phone.getByLabel("Email", { exact: true }).fill("jamie@example.test");
  await phone.getByLabel("Password", { exact: true }).fill(password);
  await pace();
  await phone.getByRole("button", { name: "Sign in", exact: true }).click();
  await phone.waitForURL((url) => url.pathname === "/today", { timeout: 60_000 });
  await phone
    .locator("button[aria-haspopup=menu]")
    .first()
    .waitFor({ state: "attached", timeout: 60_000 });
  const settled = await phone
    .getByText("Loading Today")
    .waitFor({ state: "detached", timeout: 60_000 })
    .then(
      () => true,
      () => false
    );
  const greeted = await phone
    .getByText(/,\s*Jamie/i)
    .first()
    .waitFor({ state: "visible", timeout: 30_000 })
    .then(
      () => true,
      () => false
    );
  // Module sections render inside their own sandboxed frames.
  const planned = await phone
    .frameLocator("[data-module-section=calendar] iframe")
    .getByRole("heading", { name: "Your day, laid out" })
    .first()
    .waitFor({ state: "visible", timeout: 30_000 })
    .then(
      () => true,
      () => false
    );
  const loadErrors: string[] = [];
  for (const frame of phone.frames()) {
    loadErrors.push(
      ...(await frame
        .getByText(/couldn.t load|could not be loaded|failed to load/i)
        .allTextContents())
    );
  }
  check(settled, "approved Jamie's Today finishes loading on the second device");
  check(greeted, "approved Jamie's Today greets Jamie");
  check(planned, "approved Jamie's Today shows the day plan");
  check(
    loadErrors.length === 0,
    `approved Jamie's Today shows no load errors${loadErrors.length ? `: ${loadErrors.join(" | ")}` : ""}`
  );
  await shot(phone.locator("body"), "second-device-approved");

  // Turning New sign-ups off closes the door again.
  await signups.locator(".jds-switch").click();
  await says(signups, "Sign-ups stopped", "turning sign-ups off reports on the section");
  const again = await signUp("Late Comer", "late@example.test");
  check(
    again.status() === 403 && (await again.json()).code === "setup_is_local_only",
    `a sign-up from another device is refused once off again (${again.status()})`
  );
  check((await userId("late@example.test")) === undefined, "no account made once off again");

  // Promote, then demote with a confirm.
  const jamieRow = item(admin, "Jamie Cole");
  await jamieRow.getByRole("button", { name: "Make admin" }).click();
  await says(jamieRow, "Jamie Cole is an admin", "make admin reports on the row");
  check(
    await jamieRow
      .locator(".jds-rows__detail", { hasText: /^Admin/ })
      .waitFor({ timeout: 15_000 })
      .then(
        () => true,
        () => false
      ),
    "Jamie shows as Admin"
  );
  await jamieRow.getByRole("button", { name: "Remove admin" }).click();
  await confirm(admin, "Remove admin", null);
  await says(jamieRow, "Jamie Cole is a member", "remove admin reports on the row");

  // Deactivate Sam with the typed name; Sam is signed out and cannot sign in; then reactivate.
  const sam = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
  check((await signInApi(sam, "sam@example.test")).status() === 200, "Sam signs in");
  const samRow = item(admin, "Sam Lee");
  await samRow.getByRole("button", { name: "Deactivate" }).click();
  await confirm(admin, "Deactivate", "Sam Lee", "people-deactivate-dialog");
  await says(samRow, "Sam Lee is deactivated", "deactivate reports on the row");
  check((await sam.get("/api/me", { headers })).status() === 401, "Sam's session ended");
  // Sign-in hands out a session, but every request on it is refused while deactivated.
  await signInApi(sam, "sam@example.test");
  const barred = await sam.get("/api/me", { headers });
  check(
    barred.status() === 403 && (await barred.json()).code === "account_deactivated",
    `a deactivated account is refused (${barred.status()})`
  );
  await shot(pane, "people-admin-deactivated");
  await samRow.getByRole("button", { name: "Reactivate" }).click();
  await says(samRow, "Sam Lee is active", "reactivate reports on the row");
  check((await signInApi(sam, "sam@example.test")).status() === 200, "Sam signs in again");
  await samRow.getByRole("button", { name: "Sign out" }).click();
  await confirm(admin, "Sign out", null);
  await says(samRow, "Sam Lee is signed out", "sign out reports on the row");
  check((await sam.get("/api/me", { headers })).status() === 401, "Sam is signed out");
  await sam.dispose();

  // Devices. Alex has a Mac; Jamie has a Mac and a phone.
  await installMeetings(owner);
  const studio = await link(owner, "Studio Mac", "macos");
  const kitchen = await link(jamie, "Kitchen Mac", "macos");
  await link(jamie, "Jamie's phone", "android");
  check((await heartbeat(kitchen.token)).status() === 200, "Kitchen Mac's credential works");

  // A member reaches neither the admin list nor anyone else's device.
  check(
    (await jamie.get("/api/admin/users", { headers })).status() === 403,
    "member cannot list people"
  );
  check(
    (await jamie.get("/api/admin/devices", { headers })).status() === 403,
    "member cannot list every device"
  );
  check(
    (await jamie.delete(`/api/admin/devices/${studio.id}`, { headers })).status() === 403,
    "member cannot remove through the admin route"
  );
  check(
    (await jamie.delete(`/api/m/meetings/devices/${studio.id}`, { headers })).status() === 404,
    "member cannot remove another person's device through their own route"
  );
  check((await heartbeat(studio.token)).status() === 200, "Alex's Mac still works");
  const own = (await (await jamie.get("/api/m/meetings/devices", { headers })).json()).devices as {
    id: string;
  }[];
  check(
    own.length === 2 && !own.some((d) => d.id === studio.id),
    "member's list holds only their own two devices"
  );

  // Jamie removes their phone on a phone-sized screen.
  const mobile = await handset.newPage();
  await mobile.context().clearCookies();
  watch(mobile, "member phone");
  await signIn(mobile, "jamie@example.test");
  await open(mobile, "/settings/devices", "Devices");
  await item(mobile, "Kitchen Mac").waitFor();
  check((await item(mobile, "Studio Mac").count()) === 0, "member does not see Alex's Mac");
  check(
    (await mobile.locator(".settings-nav").innerText()).includes("People") === false,
    "member has no People link"
  );
  check(await fits(mobile), "member Devices fits a phone");
  await shot(mobile.locator(".you-pane"), "devices-member-phone");
  await item(mobile, "Jamie's phone").getByRole("button", { name: "Remove" }).click();
  await confirm(mobile, "Remove", null, "devices-remove-dialog");
  const linkedMobile = section(mobile, "Linked");
  await says(
    linkedMobile,
    "Jamie's phone removed. It is signed out.",
    "member remove reports on the section"
  );
  await item(mobile, "Jamie's phone").waitFor({ state: "detached" });
  await shot(mobile.locator(".you-pane"), "devices-member-removed");

  // Alex sees every device with its owner, and removing one ends its credential.
  await open(admin, "/settings/devices", "Devices");
  await item(admin, "Studio Mac").waitFor();
  const kitchenRow = item(admin, "Kitchen Mac");
  check(
    (await kitchenRow.locator(".jds-rows__detail").innerText()).includes("Jamie Cole"),
    "admin sees each device's owner"
  );
  check(
    (await item(admin, "Jamie's phone").count()) === 0,
    "the removed phone is gone for the admin too"
  );
  await shot(admin.locator(".you-pane"), "devices-admin");
  await kitchenRow.getByRole("button", { name: "Remove" }).click();
  await confirm(admin, "Remove", null);
  await says(
    section(admin, "Linked"),
    "Kitchen Mac removed. It is signed out.",
    "admin remove reports on the section"
  );
  await shot(admin.locator(".you-pane"), "devices-admin-removed");
  check(
    (await heartbeat(kitchen.token)).status() === 401,
    "the removed Mac's credential is refused"
  );
  check((await heartbeat(studio.token)).status() === 200, "the other Mac keeps working");
  const audit = await root.query(
    "SELECT count(*)::int AS n FROM app.admin_audit_events WHERE action = 'device.remove' AND target_id = $1",
    [kitchen.id]
  );
  check(audit.rows[0].n === 1, "the admin removal is in the audit log");

  // People on a phone, for crowding.
  const adminPhone = await handset.newPage();
  await adminPhone.context().clearCookies();
  watch(adminPhone, "administrator phone");
  await signIn(adminPhone, "alex@example.test");
  await open(adminPhone, "/settings/people", "People");
  await item(adminPhone, "Jamie Cole").waitFor();
  check(await fits(adminPhone), "People fits a phone");
  await shot(adminPhone.locator(".you-pane"), "people-admin-phone");
} catch (error) {
  // Keeps what each open page showed, for diagnosis.
  mkdirSync(shots, { recursive: true });
  for (const [i, page] of (browser?.contexts().flatMap((c) => c.pages()) ?? []).entries()) {
    await page.screenshot({ path: join(shots, `failure-${i}.png`) }).catch(() => {});
  }
  throw error;
} finally {
  await browser?.close();
  if (server.exitCode === null) {
    const ended = once(server, "exit");
    server.kill("SIGTERM");
    await ended;
  }
  if (connected) await root.end();
  await Promise.all([owner.dispose(), jamie.dispose(), anonymous.dispose(), remote.dispose()]);
  execFileSync("devports", ["release", port], { stdio: "ignore" });
}
if (failures.length) {
  console.log(`FAILED ${failures.length}: ${failures.join("; ")}`);
  process.exit(1);
}
console.log("people-devices-live PASS");
