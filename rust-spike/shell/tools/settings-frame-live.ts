/**
 * Settings page frame on a real Rust server and a disposable database. Use verify-gate.
 *
 * Proves that a member is never shown an administrator pane, that the server refuses
 * administrator panes and their APIs to a member, and that the old Settings addresses
 * still open the right pane. No request interception or response rewriting.
 *
 * SETTINGS_SERVER  built moss-server
 * SETTINGS_WEB     web bundle (wasm, CSS, index.html)
 * SETTINGS_OUT     scratch folder; screenshots land in SETTINGS_OUT/shots when SETTINGS_SHOTS=1
 */
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { closeSync, existsSync, mkdirSync, mkdtempSync, openSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { once } from "node:events";
import { setTimeout as delay } from "node:timers/promises";
import { chromium, request, type APIRequestContext, type Page } from "@playwright/test";
import pg from "pg";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use scripts/run-gate.sh");
const serverBinary = process.env.SETTINGS_SERVER!;
const web = process.env.SETTINGS_WEB!;
assert(serverBinary && existsSync(serverBinary), "SETTINGS_SERVER names a built moss-server");
assert(web && existsSync(join(web, "index.html")), "SETTINGS_WEB names a built web bundle");
const base = process.env.SETTINGS_OUT!;
assert(base, "SETTINGS_OUT names a scratch folder");
mkdirSync(base, { recursive: true });
const out = mkdtempSync(join(base, "run-"));
const shots = join(base, "shots");

const urls = getMossDatabaseUrls();
const port = execFileSync("devports", ["claim", `js691-settings-${process.pid}`], {
  encoding: "utf8"
}).trim();
const origin = `https://localhost:${port}`;
const password = "temporary-settings-frame-fixture-691-password";
const root = new pg.Client({ connectionString: urls.bootstrap });
const admin = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
const member = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
const anonymous = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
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
    auth_secret: "disposable-settings-frame-signing-fixture-691",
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
// Module settings start the background jobs that the Your data pane needs.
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
// Hands the first-start install its database address, as the supervisor does, so the bundled
// modules install and their settings pages reach the menu.
const dbProgram = join(out, "moss-db-stand-in.sh");
writeFileSync(dbProgram, `#!/bin/sh\necho '${JSON.stringify({ install_url: urls.bootstrap })}'\n`, {
  mode: 0o700
});
const log = openSync(join(out, "server.log"), "a", 0o600);
const server = spawn(
  serverBinary,
  ["serve", "--instance", out, "--web", web, "--modules", modules],
  {
    stdio: ["ignore", log, log],
    env: { PATH: process.env.PATH, MOSS_DB_PROGRAM: dbProgram }
  }
);
closeSync(log);
const headers = { origin };
const ADMIN_PANES = ["sharing", "backups", "updates"];
const failures: string[] = [];
function check(ok: boolean, label: string) {
  console.log(`${ok ? "PASS" : "FAIL"}: ${label}`);
  if (!ok) failures.push(label);
}
async function status(person: APIRequestContext, path: string) {
  return (await person.get(path, { headers, maxRedirects: 0 })).status();
}
async function paneSlugs(person: APIRequestContext) {
  const shell = await (await person.get("/api/shell", { headers })).json();
  return (shell.settings as { panes: { slug: string }[] }[]).flatMap((g) =>
    g.panes.map((p) => p.slug)
  );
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
    data: { email: "settings-admin@example.test", name: "Settings Admin", password }
  });
  assert.equal(signup.status(), 200, "owner sign-up");
  const adminId = (await signup.json()).user.id as string;
  const memberId = randomUUID();
  await root.query(
    "INSERT INTO app.users(id,name,email,email_verified,created_at,updated_at,is_instance_admin,status) VALUES($1,'Settings Member','settings-member@example.test',false,now(),now(),false,'active')",
    [memberId]
  );
  await root.query(
    "INSERT INTO app.auth_accounts(id,account_id,provider_id,user_id,password,created_at,updated_at) SELECT $1::uuid,$2::uuid::text,'credential',$2::uuid,password,now(),now() FROM app.auth_accounts WHERE user_id=$3 AND provider_id='credential'",
    [randomUUID(), memberId, adminId]
  );
  const signin = await member.post("/api/auth/sign-in/email", {
    headers,
    data: { email: "settings-member@example.test", password }
  });
  assert.equal(signin.status(), 200, "member sign-in");
  const meAdmin = (await (await admin.get("/api/me", { headers })).json()).user;
  const meMember = (await (await member.get("/api/me", { headers })).json()).user;
  assert.equal(meAdmin.isInstanceAdmin, true, "owner is an administrator");
  assert.equal(meMember.isInstanceAdmin, false, "member is not an administrator");

  // 1. The pane list the server sends.
  const adminSlugs = await paneSlugs(admin);
  const memberSlugs = await paneSlugs(member);
  console.log(`admin panes: ${adminSlugs.join(",")}`);
  console.log(`member panes: ${memberSlugs.join(",")}`);
  for (const slug of ADMIN_PANES) {
    check(adminSlugs.includes(slug), `administrator is shown ${slug}`);
    check(!memberSlugs.includes(slug), `member is not shown ${slug}`);
  }
  check(memberSlugs.includes("data"), "member is shown Your data");

  // 2. The server refuses administrator panes and their APIs to a member.
  // Updates is a native pane, so it has no server-rendered fragment.
  for (const slug of ADMIN_PANES.filter((s) => s !== "updates")) {
    const path = `/settings-pane/${slug}`;
    check((await status(member, path)) === 403, `member refused ${path}`);
    check((await status(admin, path)) === 200, `administrator opens ${path}`);
    const signedOut = await anonymous.get(path, { headers, maxRedirects: 0 });
    const toSignIn = signedOut.status() === 303 && signedOut.headers()["location"] === "/sign-in";
    check(
      signedOut.status() === 401 || toSignIn,
      `signed-out refused ${path} (${signedOut.status()} ${signedOut.headers()["location"] ?? ""})`
    );
  }
  for (const path of ["/api/backups", "/api/updates", "/api/server/health", "/api/network"]) {
    const m = await status(member, path);
    const a = await status(admin, path);
    check(m === 403, `member refused ${path} (${m})`);
    check(a !== 403 && a !== 401, `administrator not refused ${path} (${a})`);
  }
  check((await status(member, "/settings-pane/data")) === 200, "member opens Your data pane");

  // 3. Old and new addresses serve the app page.
  for (const path of [
    "/settings",
    "/settings/data",
    "/settings/export",
    "/settings/ai",
    "/settings/sharing",
    "/settings/backups",
    "/settings/updates"
  ]) {
    const r = await admin.get(path, { headers });
    check(
      r.status() === 200 && (r.headers()["content-type"] ?? "").includes("text/html"),
      `${path} serves the app page`
    );
  }

  // 4. The real screen, as each person, with the old links.
  browser = await chromium.launch({ args: ["--no-sandbox", "--force-prefers-reduced-motion"] });
  const signIn = async (page: Page, email: string) => {
    await page.goto(origin + "/sign-in");
    await page.getByLabel("Email", { exact: true }).fill(email);
    await page.getByLabel("Password", { exact: true }).fill(password);
    await page.getByRole("button", { name: "Sign in", exact: true }).click();
    try {
      await page.waitForURL((url) => !url.pathname.startsWith("/sign-in"), {
        waitUntil: "commit",
        timeout: 60_000
      });
    } catch (error) {
      console.log(
        `sign-in stuck for ${email}: ${(await page.locator("body").innerText()).slice(0, 300)}`
      );
      throw error;
    }
    // Let the app finish loading before the next navigation, or the browser aborts it mid-download.
    await page
      .locator("button[aria-haspopup=menu]")
      .first()
      .waitFor({ state: "attached", timeout: 60_000 });
  };
  const open = async (page: Page, path: string, heading: string) => {
    await page.goto(origin + path);
    await page.locator(".settings-frame").waitFor();
    try {
      await page
        .locator(".settings-pane")
        .getByRole("heading", { name: heading, exact: true })
        .first()
        .waitFor({ timeout: 30_000 });
    } catch (error) {
      await page.screenshot({ path: join(out, "failed-open.png") });
      console.log(`pane text: ${(await page.locator(".settings-pane").innerText()).slice(0, 400)}`);
      throw error;
    }
  };
  const navLabels = async (page: Page) =>
    (await page.locator(".settings-nav .lbl").allInnerTexts()).map((t) => t.trim());
  const watch = (page: Page, who: string) =>
    page.on("pageerror", (e) =>
      check(false, `${who} page has no script error (${e.message.slice(0, 200)})`)
    );
  const navItem = (page: Page, label: string) =>
    page
      .locator(".settings-nav a")
      .filter({ has: page.locator(".lbl", { hasText: new RegExp(`^${label}$`) }) });
  const activeLabel = async (page: Page) =>
    (await page.locator(".settings-nav .is-active .lbl").innerText()).trim();
  const shot = async (page: Page, name: string, selector = ".settings-frame") => {
    if (process.env.SETTINGS_SHOTS !== "1") return;
    mkdirSync(shots, { recursive: true });
    await page.locator(selector).screenshot({ path: join(shots, `${name}.png`) });
  };

  const adminPage = await (
    await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 } })
  ).newPage();
  adminPage.on("console", (m) => console.log(`console ${m.type()}: ${m.text().slice(0, 300)}`));
  watch(adminPage, "administrator");
  adminPage.on("response", (r) => {
    if (r.url().includes("/settings-pane/") || r.status() >= 400)
      console.log(`response ${r.status()} ${new URL(r.url()).pathname}`);
  });
  await signIn(adminPage, "settings-admin@example.test");
  await open(adminPage, "/settings", "Profile");
  const adminNav = await navLabels(adminPage);
  console.log(`admin nav: ${adminNav.join(",")}`);
  for (const label of ["Sharing", "Backups", "Updates"])
    check(adminNav.includes(label), `administrator nav lists ${label}`);
  check(!adminNav.includes("Desktop"), "browser hides This computer");
  await shot(adminPage, "admin-settings-index");
  for (const [path, heading, active] of [
    ["/settings/sharing", "Sharing", "Sharing"],
    ["/settings/backups", "Backups", "Backups"],
    ["/settings/updates", "Updates", "Updates"]
  ] as const) {
    await open(adminPage, path, heading);
    check((await activeLabel(adminPage)) === active, `old link ${path} opens ${heading}`);
    if (path === "/settings/backups") await shot(adminPage, "admin-settings-backups");
  }
  await open(adminPage, "/settings/export", "Your data");
  check(
    new URL(adminPage.url()).pathname === "/settings/data",
    "/settings/export becomes /settings/data"
  );

  // Moving between panes by clicking, then with the browser's Back button.
  await navItem(adminPage, "Sharing").click();
  await adminPage
    .locator(".settings-pane")
    .getByRole("heading", { name: "Sharing", exact: true })
    .first()
    .waitFor({ timeout: 30_000 });
  check(
    new URL(adminPage.url()).pathname === "/settings/sharing",
    "clicking Sharing opens Sharing"
  );
  await navItem(adminPage, "AI").click();
  await adminPage.waitForURL((url) => url.pathname === "/settings/ai");
  await adminPage
    .locator(".settings-pane .jds-setting-section")
    .first()
    .waitFor({ timeout: 30_000 });
  check((await activeLabel(adminPage)) === "AI", "clicking AI opens AI");
  await adminPage.goBack();
  await adminPage
    .locator(".settings-pane")
    .getByRole("heading", { name: "Sharing", exact: true })
    .first()
    .waitFor({ timeout: 30_000 });
  check(
    new URL(adminPage.url()).pathname === "/settings/sharing" &&
      (await activeLabel(adminPage)) === "Sharing",
    "Back returns to Sharing"
  );

  const wide = await (
    await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1920, height: 1080 } })
  ).newPage();
  watch(wide, "wide administrator");
  await signIn(wide, "settings-admin@example.test");
  await open(wide, "/settings/updates", "Updates");
  await shot(wide, "admin-settings-wide", "body");

  const memberContext = await browser.newContext({
    ignoreHTTPSErrors: true,
    viewport: { width: 1440, height: 900 }
  });
  const memberPage = await memberContext.newPage();
  watch(memberPage, "member");
  await signIn(memberPage, "settings-member@example.test");
  await open(memberPage, "/settings", "Profile");
  const memberNav = await navLabels(memberPage);
  console.log(`member nav: ${memberNav.join(",")}`);
  for (const label of ["Sharing", "Backups", "Updates"])
    check(!memberNav.includes(label), `member nav hides ${label}`);
  // Installed modules' settings pages (Connections from the connectors module) are in the menu.
  // First-start installs can finish after the first load, so reload until the module shows.
  for (
    let attempt = 0;
    attempt < 60 && !(await navLabels(memberPage)).includes("Connections");
    attempt++
  ) {
    await delay(1000);
    await open(memberPage, "/settings", "Profile");
  }
  const withModules = await navLabels(memberPage);
  console.log(`member nav with modules: ${withModules.join(",")}`);
  check(withModules.includes("Connections"), "member nav lists Connections");
  await shot(memberPage, "member-settings-menu", ".settings-nav");
  await navItem(memberPage, "Connections").click();
  await memberPage.waitForURL((url) => url.pathname === "/settings/connections");
  await memberPage.locator("iframe.module-screen").waitFor({ timeout: 30_000 });
  check(
    (await memberPage.locator("iframe.module-screen").getAttribute("title")) ===
      "Connectors settings",
    "clicking Connections opens the connectors settings screen"
  );
  await open(memberPage, "/settings", "Profile");
  await shot(memberPage, "member-settings-index");
  await memberPage.goto(origin + "/settings/sharing");
  await memberPage.waitForURL((url) => url.pathname === "/settings");
  await memberPage
    .locator(".settings-pane")
    .getByRole("heading", { name: "Profile", exact: true })
    .waitFor();
  check(
    (await memberPage.getByRole("heading", { name: "Sharing", exact: true }).count()) === 0,
    "member typing the Sharing address lands on Settings"
  );
  await memberPage.locator("button[aria-haspopup=menu]").first().click();
  const menu = (await memberPage.getByRole("menuitem").allInnerTexts()).map((t) => t.trim());
  console.log(`member account menu: ${menu.join(",")}`);
  check(menu.includes("Sign out"), "member account menu offers Sign out");
  check(!menu.includes("Backups"), "member account menu hides Backups");
  check(!menu.includes("Your data"), "member account menu keeps Your data inside Settings");
  check(menu.includes("Settings"), "member account menu offers Settings");
  check(
    !menu.includes("Sharing") && !menu.includes("Updates"),
    "member account menu has no Sharing or Updates"
  );
  check(
    (await memberPage.locator("nav[aria-label=Main] a", { hasText: /^Settings$/ }).count()) === 0,
    "sidebar has no Settings link"
  );
  await shot(memberPage, "member-account-menu", "[role=menu]");
  await memberPage.keyboard.press("Escape");

  // The sign-in limiter refuses a fourth sign-in for one person, so the phone reuses the
  // member's browser session instead of signing in again.
  const phone = await (
    await browser.newContext({
      ignoreHTTPSErrors: true,
      viewport: { width: 390, height: 844 },
      storageState: await memberContext.storageState()
    })
  ).newPage();
  watch(phone, "phone");
  await phone.goto(origin + "/settings");
  await phone.locator(".settings-nav .lbl").first().waitFor();
  check(
    await phone.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
    "phone Settings fits the screen"
  );
  await shot(phone, "member-settings-phone", "body");
  const view = () => phone.locator(".settings-frame").getAttribute("data-view");
  check(await phone.locator(".settings-nav").isVisible(), "phone shows the list first");
  await navItem(phone, "AI").click();
  await phone.waitForURL((url) => url.pathname === "/settings/ai");
  await phone.locator(".settings-pane .jds-setting-section").first().waitFor({ timeout: 30_000 });
  check(
    (await view()) === "pane" && !(await phone.locator(".settings-nav").isVisible()),
    "phone tap opens the pane on its own"
  );
  await phone.getByRole("link", { name: "All settings" }).click();
  await phone.waitForURL((url) => url.pathname === "/settings");
  check(
    (await view()) === "index" && (await phone.locator(".settings-nav").isVisible()),
    "phone back arrow returns to the list"
  );
} finally {
  await browser?.close();
  if (server.exitCode === null) {
    const ended = once(server, "exit");
    server.kill("SIGTERM");
    await ended;
  }
  if (connected) await root.end();
  await Promise.all([admin.dispose(), member.dispose(), anonymous.dispose()]);
  execFileSync("devports", ["release", port], { stdio: "ignore" });
}
if (failures.length) {
  console.log(`FAILED ${failures.length}: ${failures.join("; ")}`);
  process.exit(1);
}
console.log("settings-frame-live PASS");
