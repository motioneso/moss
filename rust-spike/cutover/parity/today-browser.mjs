// Drives the real Today screen on a guest, signed in as the owner, and writes what it saw.
//
//   node today-browser.mjs ORIGIN ACCOUNT.json OUT.json MARKER
//
// Reads the hero, adds a high-priority task due now through the tasks route, reads the hero again,
// then uses the Wellness quick actions (log a medication dose, save a mood check-in) and reads
// each saved record back through the API. No responses are intercepted or rewritten.
import { chromium } from "playwright-core";
import { readFileSync, writeFileSync } from "node:fs";

const [origin, accountFile, outFile, marker] = process.argv.slice(2);
const account = JSON.parse(readFileSync(accountFile, "utf8"));
// A guest with no downloaded browser drives its installed one (for example MOSS_BROWSER_CHANNEL=msedge).
const channel = process.env.MOSS_BROWSER_CHANNEL || undefined;
const browser = await chromium.launch({ headless: true, channel, args: ["--no-sandbox"] });
const context = await browser.newContext({
  ignoreHTTPSErrors: true,
  viewport: { width: 1440, height: 1000 }
});
const headers = { origin };
const login = await context.request.post(`${origin}/api/auth/sign-in/email`, {
  headers,
  data: { email: account.email, password: account.password }
});
if (login.status() !== 200) throw new Error(`sign-in returned ${login.status()}`);

const obs = { marker, errors: [] };

async function shoot(page, tag) {
  const dir = process.env.SHOTS_DIR;
  if (!dir) return;
  await page.waitForTimeout(3000);
  for (const [name, w, h] of [
    ["desktop", 1440, 900],
    ["phone", 390, 844]
  ]) {
    await page.setViewportSize({ width: w, height: h });
    await page.waitForTimeout(800);
    await page.screenshot({ path: `${dir}/today-${tag}-${name}.png`, fullPage: true });
  }
  await page.setViewportSize({ width: 1280, height: 800 });
}

async function snapshot(page, tag) {
  await page.goto(`${origin}/today`);
  const hero = page.locator("section.today-hero");
  await hero.locator("h1").waitFor({ timeout: 60000 });
  await shoot(page, tag);
  return {
    eyebrow: (await hero.locator(".today-hero__eyebrow").innerText()).trim(),
    headline: (await hero.locator("h1").innerText()).trim(),
    lede: (await hero.locator("#assessment").innerText()).trim(),
    quietLine: (await page.locator(".today-quiet-line").count()) > 0,
    text: (await page.locator("main, body").first().innerText()).slice(0, 4000)
  };
}

let page;
try {
  page = await context.newPage();
  obs.before = await snapshot(page, "1-fresh-owner");

  const made = await context.request.post(`${origin}/api/m/tasks/tasks`, {
    headers,
    data: { title: marker, priority: 4, dueAt: new Date().toISOString() }
  });
  if (made.status() >= 300) throw new Error(`creating the task returned ${made.status()}`);
  obs.after = await snapshot(page, "2-with-task");

  // Wellness quick actions live in a module frame inside the rail.
  const slot = page.locator('[data-module-section="wellness"] iframe').first();
  obs.rail = await slot
    .waitFor({ timeout: 20000 })
    .then(() => true)
    .catch(() => false);
  if (obs.rail) {
    const med = await context.request.post(`${origin}/api/m/wellness/wellness/medications`, {
      headers,
      data: {
        name: `Parity ${marker}`,
        dosage: null,
        startDate: new Date().toLocaleDateString("en-CA"),
        frequencyType: "once_daily",
        timesPerDay: 1,
        scheduleTimes: ["08:00"],
        remindersEnabled: false
      }
    });
    if (med.status() >= 300)
      throw new Error(
        `creating the medication returned ${med.status()} ${(await med.text()).slice(0, 200)}`
      );
    await page.reload();
    const frame = page.frameLocator('[data-module-section="wellness"] iframe').first();
    await frame.getByRole("button", { name: "Log medication" }).click();
    const meds = frame.getByRole("dialog", { name: "Manage medications" });
    await meds.waitFor({ timeout: 30000 });
    await meds
      .getByRole("button", { name: new RegExp(`Parity ${marker}`) })
      .first()
      .click();
    await page.waitForTimeout(1500);
    const day = await (
      await context.request.get(`${origin}/api/m/wellness/wellness/local-day`)
    ).json();
    const sched = await (
      await context.request.get(
        `${origin}/api/m/wellness/wellness/medications/schedule?date=${day.date}`
      )
    ).json();
    obs.doseSaved = (sched.slots ?? []).some(
      (s) => s.name === `Parity ${marker}` && s.status === "taken"
    );
    await meds.getByRole("button", { name: "Close" }).click();

    const countCheckins = async () =>
      (
        (await (await context.request.get(`${origin}/api/m/wellness/wellness/checkins`)).json())
          .checkins ?? []
      ).length;
    const checkinsBefore = await countCheckins();
    await frame.getByRole("button", { name: "Check in" }).click();
    const dialog = frame.getByRole("dialog").first();
    await dialog.waitFor({ timeout: 30000 });
    await dialog.getByLabel("Search feelings").fill("peace");
    await dialog.locator("[data-act=pick-hit]").first().click();
    await dialog.locator("[data-act=checkin-save]").click();
    await page.waitForTimeout(1500);
    obs.checkinSaved = (await countCheckins()) === checkinsBefore + 1;
    await snapshot(page, "3-with-wellness");
  }
} catch (e) {
  await page?.screenshot({ path: `${outFile}.png` }).catch(() => {});
  obs.errors.push(
    String(e.stack ?? e)
      .split("\n")
      .slice(0, 4)
      .join(" | ")
      .slice(0, 500)
  );
}
await browser.close();
writeFileSync(outFile, JSON.stringify(obs, null, 1));
console.log(
  JSON.stringify({
    errors: obs.errors,
    rail: obs.rail,
    dose: obs.doseSaved,
    checkin: obs.checkinSaved
  })
);
process.exit(obs.errors.length === 0 ? 0 : 1);
