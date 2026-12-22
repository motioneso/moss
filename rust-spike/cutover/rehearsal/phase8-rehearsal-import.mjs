// Part 8 rehearsal: the real Docker import screen on the real-data copy, through import-dev in the VM.
// No route interception, no screenshots, no traces. Output is screen names, alert codes and seconds,
// because the screens show counts from real data. Input on stdin: {origin, words}.
import { createHash } from "node:crypto";
import { chromium } from "@playwright/test";

let input = "";
for await (const chunk of process.stdin) input += chunk;
const config = JSON.parse(input);
const result = { steps: {}, ok: false };
let stage = "open";
const browser = await chromium.launch({ args: ["--no-sandbox", "--force-prefers-reduced-motion"] });
let page;
try {
  const context = await browser.newContext({
    ignoreHTTPSErrors: true,
    viewport: { width: 1280, height: 900 }
  });
  page = await context.newPage();
  page.setDefaultTimeout(120_000);
  const alertCode = () =>
    page
      .locator('[role="alert"][data-code]')
      .first()
      .getAttribute("data-code", { timeout: 1000 })
      .catch(() => null);
  // Wait for a screen or an error alert, whichever comes first.
  async function reach(locator, timeout) {
    const alert = page.locator('[role="alert"][data-code]').first();
    await Promise.race([locator.waitFor({ timeout }), alert.waitFor({ timeout })]);
    const code = await alertCode();
    if (code) throw new Error(`alert ${code}`);
  }
  async function timed(name, fn) {
    stage = name;
    const t0 = Date.now();
    await fn();
    result.steps[name] = Math.round((Date.now() - t0) / 100) / 10;
  }

  await timed("open screen", async () => {
    await page.goto(config.origin);
    await page.getByRole("heading", { name: "Move from Docker", exact: true }).waitFor();
  });
  await timed("choose export", async () => {
    await page.getByRole("button", { name: "Choose file", exact: true }).click();
    await page.getByText("move.mossbak", { exact: true }).waitFor();
  });
  await timed("check export", async () => {
    await page.getByRole("textbox", { name: "Export key words" }).fill(config.words);
    await page.getByRole("button", { name: "Check export", exact: true }).click();
    // Move is on screen but off before the check; the check's facts end with this line.
    await reach(page.getByText("Every account moves together.", { exact: true }), 3_600_000);
    const move = page.getByRole("button", { name: "Move", exact: true });
    if (await move.isDisabled()) throw new Error("alert move-off-after-check");
  });
  await timed("move", async () => {
    await page.getByRole("button", { name: "Move", exact: true }).click();
    await reach(page.getByRole("heading", { name: "Move checked", exact: true }), 7_200_000);
  });
  await timed("reconciliation report", async () => {
    await page.getByRole("button", { name: "Show report", exact: true }).click();
    await reach(page.getByText(/Workers started: no/), 120_000);
  });
  await timed("activate", async () => {
    await page.getByRole("button", { name: "Activate this Moss", exact: true }).click();
    await reach(page.getByRole("heading", { name: "This Moss is active", exact: true }), 600_000);
  });
  result.ok = true;
} catch (error) {
  // Locator errors can quote page text, so only the stage and an alert code leave this process.
  const code = /^alert (\S+)$/.exec(String(error?.message ?? ""))?.[1] ?? null;
  result.failedAt = stage;
  result.code = code;
  // Product error sentences are fixed; a digest lets the host name the sentence without printing text.
  const text = await page
    ?.locator('[role="alert"]')
    .first()
    .textContent({ timeout: 1000 })
    .catch(() => null);
  result.alertDigest = text
    ? createHash("sha256").update(text.trim()).digest("hex").slice(0, 16)
    : null;
} finally {
  await browser.close();
}
console.log(JSON.stringify(result));
process.exit(result.ok ? 0 : 1);
