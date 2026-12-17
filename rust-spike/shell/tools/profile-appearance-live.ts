/**
 * Settings / You, Profile and Appearance, on a real Rust server and a disposable database.
 * Use verify-gate.
 *
 * Proves each save through the real screen settles into its saved line, that saves survive a
 * reload and reach a new browser, that one person's changes never reach another, and that
 * Sign out everywhere else ends the other sessions. No request interception or rewriting.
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
const port = execFileSync("devports", ["claim", `js693-profile-${process.pid}`], {
  encoding: "utf8"
}).trim();
const origin = `https://localhost:${port}`;
const password = "temporary-profile-fixture-693-password";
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
    auth_secret: "disposable-profile-signing-fixture-693",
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
// Module settings start the background jobs the server expects at start.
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
const log = openSync(join(out, "server.log"), "a", 0o600);
const server = spawn(
  serverBinary,
  ["serve", "--instance", out, "--web", web, "--modules", modules],
  {
    stdio: ["ignore", log, log],
    env: { PATH: process.env.PATH }
  }
);
closeSync(log);
const headers = { origin };
const failures: string[] = [];
function check(ok: boolean, label: string) {
  console.log(`${ok ? "PASS" : "FAIL"}: ${label}`);
  if (!ok) failures.push(label);
}
async function status(person: APIRequestContext, path: string) {
  return (await person.get(path, { headers, maxRedirects: 0 })).status();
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
    data: { email: "profile-admin@example.test", name: "Profile Admin", password }
  });
  assert.equal(signup.status(), 200, "owner sign-up");
  const adminId = (await signup.json()).user.id as string;
  const memberId = randomUUID();
  await root.query(
    "INSERT INTO app.users(id,name,email,email_verified,created_at,updated_at,is_instance_admin,status) VALUES($1,'Profile Member','profile-member@example.test',false,now(),now(),false,'active')",
    [memberId]
  );
  await root.query(
    "INSERT INTO app.auth_accounts(id,account_id,provider_id,user_id,password,created_at,updated_at) SELECT $1::uuid,$2::uuid::text,'credential',$2::uuid,password,now(),now() FROM app.auth_accounts WHERE user_id=$3 AND provider_id='credential'",
    [randomUUID(), memberId, adminId]
  );
  const signin = await member.post("/api/auth/sign-in/email", {
    headers,
    data: { email: "profile-member@example.test", password }
  });
  assert.equal(signin.status(), 200, "member sign-in");
  const meAdmin = (await (await admin.get("/api/me", { headers })).json()).user;
  const meMember = (await (await member.get("/api/me", { headers })).json()).user;
  assert.equal(meAdmin.isInstanceAdmin, true, "owner is an administrator");
  assert.equal(meMember.isInstanceAdmin, false, "member is not an administrator");

  // 1. The server keeps each person to their own profile and sessions.
  const tooLong = await member.patch("/api/me/profile", {
    headers,
    data: { name: "x".repeat(61) }
  });
  check(
    tooLong.status() === 400 &&
      (await tooLong.json()).error === "Name is too long. Use 60 characters or fewer.",
    "server refuses a 61-character name"
  );
  const foreign = await member.patch("/api/me/profile", {
    headers,
    data: { name: "Taken", id: adminId, userId: adminId }
  });
  check(foreign.status() === 400, `profile save refuses a target id (${foreign.status()})`);
  const adminSessions = (await (await admin.get("/api/me/sessions", { headers })).json())
    .sessions as { id: string }[];
  const memberSessions = (await (await member.get("/api/me/sessions", { headers })).json())
    .sessions as { id: string }[];
  check(
    !memberSessions.some((s) => adminSessions.some((a) => a.id === s.id)),
    "member's session list holds none of the administrator's"
  );
  const aimed = await member.delete(`/api/me/sessions/${adminSessions[0]!.id}`, { headers });
  check(
    aimed.status() === 404,
    `member cannot end the administrator's session (${aimed.status()})`
  );
  check((await status(admin, "/api/me")) === 200, "administrator still signed in");
  const tokenless = (await (await admin.get("/api/me/sessions", { headers })).text()).toLowerCase();
  check(!tokenless.includes("token"), "session list carries no token");

  // A legacy bearer sign-in is the request's own session too.
  const memberOwn = (memberSessions as { id: string; isCurrent: boolean }[]).find(
    (s) => s.isCurrent
  )!.id;
  const bearer = { ...headers, authorization: `Bearer ${memberOwn}` };
  const viaBearer = (await (await anonymous.get("/api/me/sessions", { headers: bearer })).json())
    .sessions as { id: string; isCurrent: boolean }[];
  check(
    viaBearer.find((s) => s.isCurrent)?.id === memberOwn,
    "a bearer sign-in sees its own session as this device"
  );
  const selfEnd = await anonymous.delete(`/api/me/sessions/${memberOwn}`, { headers: bearer });
  check(selfEnd.status() === 422, `a bearer sign-in cannot end itself (${selfEnd.status()})`);
  check((await status(member, "/api/me")) === 200, "member still signed in");

  // 2. The real screen.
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
  const shot = async (page: Page, name: string, selector: string) => {
    if (process.env.SETTINGS_SHOTS !== "1") return;
    mkdirSync(shots, { recursive: true });
    await page
      .locator(selector)
      .first()
      .screenshot({ path: join(shots, `${name}.png`) });
  };
  // A save shows what changed, then settles into "Saved" with the time.
  const settles = async (page: Page, row: Locator, done: string, label: string) => {
    const line = row.locator(".jds-action-status");
    try {
      await line.filter({ hasText: done }).first().waitFor({ timeout: 15_000 });
      await row
        .locator(".jds-action-status--settled", { hasText: /Saved/ })
        .first()
        .waitFor({ timeout: 15_000 });
      const text = (await line.first().innerText()).replace(/\s+/g, " ").trim();
      check(/^Saved \d{1,2}:\d{2}/.test(text), `${label} settles into "${text}"`);
    } catch {
      check(false, `${label} settles (${(await line.allInnerTexts()).join(" | ")})`);
      await page.screenshot({ path: join(out, `failed-${label.replace(/\W+/g, "-")}.png`) });
    }
  };
  const row = (page: Page, label: string) =>
    page.locator(".you-row").filter({ has: page.locator(".you-row__label", { hasText: label }) });
  const html = (page: Page, name: string) =>
    page.evaluate((n) => document.documentElement.getAttribute(n), name);

  const adminContext = await browser.newContext({
    ignoreHTTPSErrors: true,
    viewport: { width: 1440, height: 900 },
    colorScheme: "light"
  });
  const adminPage = await adminContext.newPage();
  watch(adminPage, "administrator");
  await signIn(adminPage, "profile-admin@example.test");
  await open(adminPage, "/settings", "Profile");
  check(new URL(adminPage.url()).pathname === "/settings", "bare Settings opens Profile");

  // Display name.
  const nameRow = row(adminPage, "Display name");
  await adminPage.locator("#you-name").fill("Ada Lovelace");
  await nameRow.getByRole("button", { name: "Save", exact: true }).click();
  await settles(adminPage, nameRow, "Name saved", "display name");
  check(
    (await adminPage.locator(".jds-usermenu__nm").innerText()).trim() === "Ada Lovelace",
    "account menu shows the new name"
  );
  await shot(adminPage, "profile-name-saved", ".you-section");
  await adminPage.locator("#you-name").fill("y".repeat(61));
  await nameRow.getByRole("button", { name: "Save", exact: true }).click();
  await nameRow
    .getByRole("alert")
    .filter({ hasText: "Name is too long. Use 60 characters or fewer." })
    .waitFor({ timeout: 15_000 });
  check(
    (await adminPage.locator("#you-name").inputValue()) === "y".repeat(61),
    "refused name stays in the field to fix"
  );
  await shot(adminPage, "profile-name-too-long", ".you-section");
  await adminPage.locator("#you-name").fill("Ada Lovelace");
  check((await nameRow.getByRole("alert").count()) === 0, "editing the name clears the refusal");

  // Time zone, clock, language and region.
  await adminPage.locator("#you-zone").selectOption("Europe/London");
  await settles(adminPage, row(adminPage, "Time zone"), "Time zone saved", "time zone");
  await row(adminPage, "Clock").getByRole("button", { name: "12 hour" }).click();
  await settles(adminPage, row(adminPage, "Clock"), "Clock saved", "clock");
  await adminPage.locator("#you-region").selectOption("en-GB");
  await settles(
    adminPage,
    row(adminPage, "Language and region"),
    "Language and region saved",
    "region"
  );
  await shot(adminPage, "profile-locale-saved", ".you-section");

  await adminPage.reload();
  await adminPage.locator("#you-zone").waitFor();
  await adminPage.waitForFunction(
    () => (document.querySelector("#you-name") as HTMLInputElement | null)?.value !== ""
  );
  check(
    (await adminPage.locator("#you-name").inputValue()) === "Ada Lovelace",
    "name survives a reload"
  );
  check(
    (await adminPage.locator("#you-zone").inputValue()) === "Europe/London",
    "time zone survives a reload"
  );
  check(
    (await adminPage.locator("#you-region").inputValue()) === "en-GB",
    "region survives a reload"
  );
  check(
    (await row(adminPage, "Clock")
      .getByRole("button", { name: "12 hour" })
      .getAttribute("aria-pressed")) === "true",
    "clock survives a reload"
  );
  const memberProfile = await (await member.get("/api/me/profile", { headers })).json();
  const memberLocale = await (await member.get("/api/me/locale", { headers })).json();
  check(memberProfile.name === "Profile Member", "member's name is untouched");
  check(memberLocale.locale.timezone !== "Europe/London", "member's time zone is untouched");

  // Appearance.
  await open(adminPage, "/settings/appearance", "Appearance");
  await adminPage.locator(".you-theme", { hasText: "Dusk" }).click();
  check((await html(adminPage, "data-theme")) === "dusk", "choosing Dusk changes the app at once");
  await settles(adminPage, adminPage.locator(".you-section").first(), "Theme saved", "theme");
  await shot(adminPage, "appearance-theme-saved", ".you-section");
  await row(adminPage, "Mode").getByRole("button", { name: "Dark" }).click();
  check(
    (await html(adminPage, "data-color-mode")) === "dark",
    "choosing Dark changes the app at once"
  );
  await settles(adminPage, row(adminPage, "Mode"), "Colour mode saved", "colour mode");
  await shot(adminPage, "appearance-mode-saved", ".you-pane");

  // A fresh browser picks up the saved look from the account, not from local storage.
  const freshContext = await browser.newContext({
    ignoreHTTPSErrors: true,
    viewport: { width: 1440, height: 900 },
    colorScheme: "light"
  });
  const fresh = await freshContext.newPage();
  watch(fresh, "second browser");
  await signIn(fresh, "profile-admin@example.test");
  await fresh
    .waitForFunction(() => document.documentElement.getAttribute("data-theme") === "dusk", null, {
      timeout: 30_000
    })
    .catch(() => undefined);
  check((await html(fresh, "data-theme")) === "dusk", "a new browser opens in Dusk");
  check((await html(fresh, "data-color-mode")) === "dark", "a new browser opens in Dark");

  // The member's look is their own.
  const memberContext = await browser.newContext({
    ignoreHTTPSErrors: true,
    viewport: { width: 390, height: 844 },
    colorScheme: "light"
  });
  const phone = await memberContext.newPage();
  watch(phone, "member phone");
  await signIn(phone, "profile-member@example.test");
  await open(phone, "/settings/appearance", "Appearance");
  check((await html(phone, "data-theme")) === "light", "member keeps their own theme");
  check(
    await phone.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
    "phone Appearance fits the screen"
  );
  await shot(phone, "appearance-phone", "body");
  await open(phone, "/settings/profile", "Profile");
  check(
    await phone.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
    "phone Profile fits the screen"
  );
  await shot(phone, "profile-phone", "body");

  // Sign out everywhere else, from the first browser.
  await open(adminPage, "/settings/profile", "Profile");
  const items = adminPage.locator(".you-item");
  await items.first().waitFor();
  const before = await items.count();
  check(before >= 3, `Where you're signed in lists every session (${before})`);
  check(
    (await adminPage.locator(".you-item__meta", { hasText: "This device" }).count()) === 1,
    "one session is marked This device"
  );
  check(
    (await items.first().locator(".you-item__meta").innerText()).includes("This device"),
    "this device is listed first"
  );
  await shot(adminPage, "profile-sessions-before", ".you-section >> nth=1");
  await adminPage.getByRole("button", { name: "Sign out everywhere else" }).click();
  const sessionSection = adminPage.locator(".you-section").nth(1);
  await sessionSection
    .locator(".jds-action-status", { hasText: "Signed out everywhere else" })
    .waitFor({ timeout: 15_000 });
  await adminPage.waitForFunction(() => document.querySelectorAll(".you-item").length === 1);
  check((await items.count()) === 1, "only this device is left");
  await shot(adminPage, "profile-sessions-signed-out", ".you-section >> nth=1");
  await sessionSection
    .locator(".jds-action-status--settled", { hasText: /Signed out/ })
    .waitFor({ timeout: 15_000 });
  check(
    /^Signed out \d{1,2}:\d{2}/.test(
      (await sessionSection.locator(".jds-action-status").first().innerText())
        .replace(/\s+/g, " ")
        .trim()
    ),
    "sign out settles into its time"
  );
  check((await status(admin, "/api/me")) === 401, "the other API session is signed out");
  const freshMe = await fresh.request.get(origin + "/api/me", { headers });
  check(freshMe.status() === 401, "the second browser is signed out");
  check((await status(member, "/api/me")) === 200, "the member stays signed in");
  check(
    (await (await adminPage.request.get(origin + "/api/me", { headers })).status()) === 200,
    "this browser stays signed in"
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
console.log("profile-appearance-live PASS");
