// Drives the real module install screen on a guest, signed in as the owner.
//
//   node install-bundled-browser.mjs ORIGIN ACCOUNT.json OUT.json MODE MODULE...
//
// MODE install  each module is found in the catalog, reviewed and installed through the screen.
// MODE refuse   each module must not install; the screen row and the review route are recorded.
// No responses are intercepted or rewritten.
import { chromium } from "playwright";
import { readFileSync, writeFileSync } from "node:fs";

const [origin, accountFile, outFile, mode, ...modules] = process.argv.slice(2);
const account = JSON.parse(readFileSync(accountFile, "utf8"));
const browser = await chromium.launch({ headless: true, args: ["--no-sandbox"] });
const context = await browser.newContext({
  ignoreHTTPSErrors: true,
  viewport: { width: 1440, height: 1000 }
});
const login = await context.request.post(`${origin}/api/auth/sign-in/email`, {
  headers: { origin },
  data: { email: account.email, password: account.password }
});
if (login.status() !== 200) throw new Error(`sign-in returned ${login.status()}`);

const results = [];
for (const id of modules) {
  const r = { id, mode, ok: false, reason: "" };
  try {
    const cat = await (await context.request.get(`${origin}/api/modules/catalog-view`)).json();
    const offer = cat.modules.find((m) => m.id === id);
    r.sources = cat.sources.map((s) => s.name);
    r.offered = Boolean(offer);
    if (mode === "refuse") {
      const page = await context.newPage();
      await page.goto(`${origin}/settings/modules?view=browse`);
      await page.waitForTimeout(1500);
      r.rowsOnScreen = await page.locator("article.catalog-row", { hasText: id }).count();
      await page.close();
      const review = await context.request.post(`${origin}/api/modules/review`, {
        headers: { origin },
        data: { source: process.env.BUNDLE_SOURCE ?? "moss", module: id }
      });
      r.reviewStatus = review.status();
      r.reviewBody = (await review.text()).slice(0, 300);
      r.ok = !offer && r.rowsOnScreen === 0 && r.reviewStatus >= 400;
      r.reason = r.ok
        ? ""
        : `offered=${Boolean(offer)} rows=${r.rowsOnScreen} review=${r.reviewStatus}`;
    } else {
      if (!offer) throw new Error("the catalog does not offer it");
      r.sourceName = offer.sourceName;
      const page = await context.newPage();
      await page.goto(`${origin}/settings/modules?view=browse`);
      await page.getByLabel("Search", { exact: true }).fill(offer.name);
      const row = page.locator("article.catalog-row", { hasText: offer.name }).first();
      await row.waitFor({ timeout: 60000 });
      await row.getByRole("link", { name: "View", exact: true }).click();
      await page.getByRole("link", { name: `Install ${offer.name}`, exact: true }).click();
      const dialog = page.getByRole("dialog", { name: `Install ${offer.name}`, exact: true });
      await dialog.waitFor({ timeout: 60000 });
      r.dialogText = (await dialog.innerText()).slice(0, 400);
      await dialog.getByRole("button", { name: `Install ${offer.name}`, exact: true }).click();
      const ready = page.getByRole("heading", { name: `${offer.name} is ready`, exact: true });
      const failed = page.locator("[role=alert], .jds-alert, .catalog-error").first();
      await Promise.race([ready.waitFor({ timeout: 600000 }), failed.waitFor({ timeout: 600000 })]);
      r.ok = await ready.isVisible();
      if (!r.ok) r.reason = (await page.locator("main").innerText()).slice(0, 300);
      await page.close();
    }
  } catch (e) {
    r.ok = false;
    r.reason = String(e.message ?? e)
      .split("\n")[0]
      .slice(0, 300);
  }
  results.push(r);
}
await browser.close();
writeFileSync(outFile, JSON.stringify(results, null, 1));
console.log(JSON.stringify(results.map((r) => ({ id: r.id, ok: r.ok, reason: r.reason }))));
process.exit(results.every((r) => r.ok) ? 0 : 1);
