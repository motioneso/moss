// Real Restore UI against the shared desktop Flow. No route interception or fake replies.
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
  const shot = (name) => page.screenshot({ path: path.join(config.proof, `${name}.png`) });
  const trace = async () => readFile(config.trace, "utf8").catch(() => "");
  const listing = async () =>
    (await readdir(path.join(config.data, "servers")).catch(() => [])).sort();
  const empty = async (label) => {
    const files = await listing();
    console.log(`${label} target listing: ${JSON.stringify(files)}`);
    assert.deepEqual(
      files.filter((name) => name !== "restore.lock"),
      [],
      "failed restore removes its partial staging root"
    );
    await sourceServes("after a failed restore");
  };
  // The source app is checked only when this run can reach it (config.sourceOrigin).
  const sourceServes = async (when) => {
    if (!config.sourceOrigin) return;
    const source = await context.request.get(`${config.sourceOrigin}/sign-in`);
    assert.equal(source.status(), 200, `the original app still serves ${when}`);
  };
  await page.goto(config.origin);
  await page.getByRole("heading", { name: "Restore a backup", exact: true }).waitFor();
  await shot("pick-file");
  async function choose(file) {
    const choice = page.waitForEvent("filechooser");
    await page.getByRole("button", { name: "Choose file", exact: true }).click();
    await (await choice).setFiles(file);
    await page.getByText(path.basename(file), { exact: true }).waitFor();
  }
  async function restore(file, words) {
    await choose(file);
    try {
      await page.getByRole("textbox", { name: "Recovery key words" }).fill(words.join(" "));
    } catch {
      throw new Error("Recovery words entry failed; input omitted");
    }
    await page.getByRole("button", { name: "Restore", exact: true }).click();
  }
  await choose(config.archive);
  await page.getByText(config.sourceName ?? "Moss on Restore source", { exact: true }).waitFor();
  // Capture the words-entry state before filling: recovery phrases never enter proof images.
  await shot("words");
  await restore(config.archive, [...config.words].reverse());
  await page.locator('[role="alert"][data-code="app_backup_wrong_key"]').waitFor();
  await empty("wrong words");
  assert.equal(await trace(), "", "wrong words write no staging data");
  await shot("wrong-words");
  if (config.damaged) {
    await restore(config.damaged, config.words);
    await page.getByRole("alert").waitFor();
    assert.equal(
      (await trace()).includes("staging-created"),
      false,
      "damaged archive is checked before any staging write"
    );
    await page.locator('[role="alert"][data-code="app_backup_damaged"]').waitFor();
    await empty("damaged archive");
    await shot("damaged-archive");
  }
  if (config.partial) {
    await restore(config.partial, config.words);
    await page.locator('[role="alert"][data-code="app_restore_failed"]').waitFor();
    assert.equal(
      (await trace()).includes("data-checked"),
      true,
      "cleanup case fails after real data restoration"
    );
    await empty("failed preparation");
  }
  await restore(config.archive, config.words);
  await page.getByRole("heading", { name: "Your Moss is ready", exact: true }).waitFor();
  console.log("ok: completed Restore through the real desktop flow");
  await shot("done");
  const roots = (await listing()).filter((name) => name.startsWith("restored-"));
  assert.equal(roots.length, 1, "only one complete instance was published");
  const network = JSON.parse(
    await readFile(path.join(config.data, "servers", roots[0], "network.json"), "utf8")
  );
  assert.equal(
    network.listen.split(":")[0],
    "0.0.0.0",
    "restored network retains a shared interface for later opt-in"
  );
  const savedPort = Number(network.listen.split(":").at(-1));
  assert.ok(savedPort >= 7420 && savedPort < 7820, "Restore reserves a persistent desktop port");
  assert.equal(network.sharing, false, "restored sharing starts off");
  const opened = page.waitForResponse(
    (response) =>
      response.url() === `${config.origin}/action` &&
      response.request().method() === "POST" &&
      response.request().postDataJSON()?.do === "restore-open"
  );
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  const handoff = await opened;
  assert.equal(handoff.status(), 200, "the restored server starts for sign-in");
  await page.getByLabel("Email", { exact: true }).fill(config.email);
  console.log("ok: opened the restored server's real sign-in page");
  try {
    await page.getByLabel("Password", { exact: true }).fill(config.password);
  } catch {
    throw new Error("Password entry failed; input omitted");
  }
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await page.waitForURL((url) => !url.pathname.startsWith("/sign-in"));
  const session = await page.evaluate(async () => {
    const response = await fetch("/api/me");
    return { status: response.status, session: await response.json() };
  });
  assert.equal(session.status, 200, "restored server accepts the real sign-in");
  assert.equal(session.session.user.email, config.email, "the restored account signs in");
  console.log("ok: the restored server authenticated the original account");
  await page.getByRole("navigation", { name: "Main", exact: true }).waitFor();
  await page.locator("section.today-hero h1").waitFor();
  await page.getByText(config.name, { exact: true }).waitFor();
  await shot("signed-in");
  await sourceServes("after successful restore");
  console.log(
    "ok: selected file, source facts, wrong words, damaged archive, staging cleanup, restore and real sign-in"
  );
} finally {
  await browser.close();
}
