// Real Docker import UI against the shared desktop Flow. No route interception or fake replies.
import { chromium } from "@playwright/test";
import { readFile, readdir, mkdir } from "node:fs/promises";
import assert from "node:assert/strict";
import path from "node:path";

let input = "";
for await (const chunk of process.stdin) input += chunk;
const config = JSON.parse(input);
const browser = await chromium.launch({ args: ["--no-sandbox", "--force-prefers-reduced-motion"] });
try {
  const context = await browser.newContext({
    ignoreHTTPSErrors: true,
    viewport: { width: 1280, height: 900 }
  });
  const page = await context.newPage();
  page.setDefaultTimeout(120_000);
  await mkdir(config.proof, { recursive: true });
  const shot = (name) =>
    page.screenshot({
      path: path.join(config.proof, `${name}.png`),
      mask: [page.getByRole("textbox", { name: "Export key words" })]
    });
  const trace = async () => readFile(config.trace, "utf8").catch(() => "");
  const listing = async () =>
    (await readdir(path.join(config.data, "servers")).catch(() => [])).sort();

  await page.goto(config.origin);
  // The dev instance opens on the import screen, like the restore proof opens on Restore.
  await page.getByRole("heading", { name: "Move from Docker", exact: true }).waitFor();
  await shot("pick-file");
  async function choose(file) {
    const choice = page.waitForEvent("filechooser");
    await page.getByRole("button", { name: "Choose file", exact: true }).click();
    await (await choice).setFiles(file);
    await page.getByText(path.basename(file), { exact: true }).waitFor();
  }
  async function check(file, words) {
    await choose(file);
    try {
      await page.getByRole("textbox", { name: "Export key words" }).fill(words.join(" "));
    } catch {
      throw new Error("Export words entry failed; input omitted");
    }
    await page.getByRole("button", { name: "Check export", exact: true }).click();
  }
  await check(config.archive, [...config.words].reverse());
  await page.locator('[role="alert"][data-code="app_import_wrong_key"]').waitFor();
  assert.deepEqual(await listing(), [], "wrong words write no destination or staging folder");
  await shot("wrong-words");
  await check(config.damaged, config.words);
  await page.locator('[role="alert"][data-code="app_import_damaged"]').waitFor();
  assert.deepEqual(await listing(), [], "damaged export writes no destination");
  await shot("damaged");
  await check(config.newer, config.words);
  await page.locator('[role="alert"][data-code="app_import_too_new"]').waitFor();
  assert.deepEqual(await listing(), [], "too-new export writes no destination");
  await shot("too-new");

  await check(config.archive, config.words);
  await page.getByText("Accounts", { exact: true }).waitFor();
  await shot("preflight");
  await page.getByRole("button", { name: "Move", exact: true }).click();
  await Promise.race([
    page.getByRole("heading", { name: "Moving your Moss", exact: true }).waitFor(),
    page.getByRole("heading", { name: "Move checked", exact: true }).waitFor()
  ]);
  await page.getByRole("heading", { name: "Move checked", exact: true }).waitFor();
  assert.equal((await trace()).includes("import-started"), false, "nothing starts before approval");
  await page.getByText(/2 accounts, \d+ tables checked/).waitFor();
  await page.getByText(/files match/).waitFor();
  await page.getByText(/keys open/).waitFor();
  await page.getByText("fixture-unavailable", { exact: true }).waitFor();
  await shot("result");
  await page.getByRole("button", { name: "Show report", exact: true }).click();
  await page.getByText(/Workers started: no/).waitFor();
  await shot("report");
  await page.getByRole("button", { name: "Activate this Moss", exact: true }).click();
  await page.getByRole("heading", { name: "This Moss is active", exact: true }).waitFor();
  await shot("done");
  const starts = (await trace()).split("\n").filter((line) => line === "import-started");
  assert.equal(starts.length, 1, "approval starts exactly one Moss");
  const roots = (await listing()).filter((name) => name.startsWith("imported-"));
  assert.equal(roots.length, 1, "exactly one imported Moss was published");
  const stored = JSON.parse(
    await readFile(
      path.join(config.data, "servers", roots[0], "import-reconciliation.json"),
      "utf8"
    )
  );
  assert.equal(
    stored.workersStarted,
    false,
    "the stored report says no workers started before approval"
  );
  assert.equal(stored.preflight.accounts, 2, "the stored report carries the two moved accounts");
  console.log(
    "ok: file and words, preflight, progress, result and error states through the real app"
  );
} finally {
  await browser.close();
}
