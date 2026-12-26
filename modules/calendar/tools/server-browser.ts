/**
 * Real-browser check of the Calendar screens on the real Rust server over HTTPS.
 * Started by the server gate with ORIGIN, EMAIL, PASSWORD, EVENT_TITLE and OUT set.
 * Nothing is intercepted or rewritten; every request reaches the server.
 */
import { checkToday } from "./today-browser.js";
import assert from "node:assert/strict";
import { join } from "node:path";
import { chromium, expect, type Locator } from "@playwright/test";

const { ORIGIN, EMAIL, PASSWORD, EVENT_TITLE, OUT } = process.env;
for (const [name, value] of Object.entries({ ORIGIN, EMAIL, PASSWORD, EVENT_TITLE, OUT })) {
  if (!value) throw new Error(`Set ${name}`);
}
const origin = ORIGIN!;
const browser = await chromium.launch({ channel: process.env.PW_CHANNEL || undefined });
const context = await browser.newContext({
  ignoreHTTPSErrors: true,
  viewport: { width: 1280, height: 860 }
});
const page = await context.newPage();
const failed: string[] = [];
page.on("response", (response) => {
  if (response.url().startsWith(origin) && response.status() >= 500) {
    failed.push(`${response.status()} ${response.url()}`);
  }
});

// Sign in through the real route; the cookie lands in the browser context.
const signIn = await context.request.post(`${origin}/api/auth/sign-in/email`, {
  headers: { origin },
  data: { email: EMAIL, password: PASSWORD }
});
assert.equal(signIn.status(), 200, "sign-in");

// The server loads modules in the background; wait until the first Calendar route answers.
for (let i = 0; i < 120; i++) {
  const ready = await context.request.get(`${origin}/api/m/calendar/events`, {
    headers: { origin }
  });
  if (ready.status() !== 503) break;
  await new Promise((done) => setTimeout(done, 500));
}

const screen = (path: string) =>
  `${origin}/module-frame?module=calendar&path=${encodeURIComponent(path)}`;

await page.goto(screen("/calendar"));
const frame = page.frameLocator("#frame");
await frame.getByRole("button", { name: "Month", exact: true }).waitFor({ timeout: 60_000 });
await frame.getByRole("button", { name: "Month", exact: true }).click();
const chip = frame.getByRole("button", { name: new RegExp(EVENT_TITLE!) }).first();
await chip.waitFor({ timeout: 30_000 });
await expect(chip).toBeInViewport();
await page.screenshot({ path: join(OUT!, "calendar-month.png") });
console.log("PASS Month screen on the real server shows the signed-in owner's cached event");

await chip.click();
const dialog = frame.getByRole("dialog");
await dialog.waitFor();
await dialog.getByText(EVENT_TITLE!, { exact: false }).first().waitFor();
await page.screenshot({ path: join(OUT!, "calendar-details.png") });
await page.keyboard.press("Escape");
await dialog.waitFor({ state: "detached" });
console.log("PASS event details open from the Month screen and close with Escape");

await frame.getByRole("button", { name: "Week", exact: true }).click();
await frame
  .getByRole("button", { name: new RegExp(EVENT_TITLE!) })
  .first()
  .waitFor();
await frame.getByRole("button", { name: "Day", exact: true }).click();
await page.waitForTimeout(500);
await page.screenshot({ path: join(OUT!, "calendar-day.png") });
console.log("PASS Week and Day views switch on the real server");

// The chosen view is saved by the server and returns after a reload.
await frame.getByRole("button", { name: "Week", exact: true }).click();
await page.waitForTimeout(500);
await page.reload();
await frame.getByRole("button", { name: "Week", exact: true }).waitFor();
const display = await context.request.get(`${origin}/api/m/calendar/display-settings`, {
  headers: { origin }
});
assert.equal(display.status(), 200);

// Settings screen: change the controls and confirm the server kept the values.
await page.goto(screen("/settings/calendar"));
const lookAhead = frame.getByLabel("Look ahead for meetings to prepare", { exact: true });
await lookAhead.waitFor({ timeout: 60_000 });
const saved = frame.getByRole("status").filter({ hasText: "Settings saved." });
const prepTasks = frame.getByRole("combobox", { name: /^Prep tasks/ });
const planning = frame.getByLabel("Add meetings to the day plan", { exact: true });
const briefings = frame.getByLabel("Show events in briefings", { exact: true });
// A switch hides its checkbox, so a press lands on the row around it.
const switchRow = (name: string) =>
  frame.locator("label.jds-setting", { has: frame.getByText(name, { exact: true }) });
const saveSetting = async (label: string, control: Locator, value: string) => {
  const response = page.waitForResponse(
    (r) => r.url().endsWith("/api/m/calendar/briefing-settings") && r.request().method() === "PATCH"
  );
  await control.selectOption(value);
  assert.equal((await response).status(), 200, `${label} save`);
  await saved.waitFor();
};
await saveSetting("Look ahead", lookAhead, "0");
await saveSetting("Prep tasks", prepTasks, "off");
const confirmed = await context.request.get(`${origin}/api/m/calendar/briefing-settings`, {
  headers: { origin }
});
const settings = (await confirmed.json()).settings;
assert.equal(settings.lookaheadDays, 0);
assert.equal(settings.prepTaskMode, "off");
// Source switch: "Add meetings to the day plan" goes off through the real control; briefings stays on.
const switchSaved = page.waitForResponse(
  (r) => r.url().endsWith("/api/m/calendar/source-behaviors") && r.request().method() === "PATCH"
);
await switchRow("Add meetings to the day plan").click();
assert.equal((await switchSaved).status(), 200, "planning switch save");
await saved.waitFor();
const sources = await context.request.get(`${origin}/api/m/calendar/source-behaviors`, {
  headers: { origin }
});
assert.deepEqual(await sources.json(), { briefings: true, planning: false });
// Saving another setting must not reset the switch shown on screen.
await saveSetting("Look ahead", lookAhead, "1");
assert.equal(await planning.isChecked(), false);
await saveSetting("Look ahead", lookAhead, "0");
// Ask me first switches: all three start on, toggling one off saves and survives reload.
assert.equal(await frame.getByLabel("Add an event", { exact: true }).isChecked(), true);
assert.equal(await frame.getByLabel("Change an event", { exact: true }).isChecked(), true);
assert.equal(await frame.getByLabel("Cancel an event", { exact: true }).isChecked(), true);
const askSaved = page.waitForResponse(
  (r) =>
    r.url().endsWith("/api/m/calendar/ask-first/change_event") && r.request().method() === "PUT"
);
await switchRow("Change an event").click();
assert.equal((await askSaved).status(), 200, "ask-first save");
await page.screenshot({ path: join(OUT!, "calendar-settings.png") });
await page.reload();
await lookAhead.waitFor({ timeout: 60_000 });
assert.equal(await lookAhead.inputValue(), "0");
assert.equal(await planning.isChecked(), false);
assert.equal(await briefings.isChecked(), true);
assert.equal(await frame.getByLabel("Add an event", { exact: true }).isChecked(), true);
assert.equal(await frame.getByLabel("Change an event", { exact: true }).isChecked(), false);
assert.equal(await frame.getByLabel("Cancel an event", { exact: true }).isChecked(), true);
console.log(
  "PASS settings changed in the real control are saved by the server and survive a reload"
);

await checkToday(page, context, origin, OUT!);
assert.deepEqual(failed, [], "server errors during the run");
await browser.close();
