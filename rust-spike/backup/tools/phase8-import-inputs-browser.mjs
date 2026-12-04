// Real Docker import UI with folder choices and the shared-account notice. No route
// interception or fake replies. Reads the imported database after Activate.
import { chromium } from "@playwright/test";
import { readFile, readdir, mkdir } from "node:fs/promises";
import { execFileSync } from "node:child_process";
import assert from "node:assert/strict";
import path from "node:path";

let input = "";
for await (const chunk of process.stdin) input += chunk;
const config = JSON.parse(input);
const browser = await chromium.launch({ args: ["--no-sandbox", "--force-prefers-reduced-motion"] });
try {
  const context = await browser.newContext({
    ignoreHTTPSErrors: true,
    viewport: { width: 1280, height: 1000 }
  });
  const page = await context.newPage();
  page.setDefaultTimeout(120_000);
  await mkdir(config.proof, { recursive: true });
  const shot = (name) =>
    page.screenshot({ path: path.join(config.proof, `${name}.png`), fullPage: true });
  const trace = async () => readFile(config.trace, "utf8").catch(() => "");
  const listing = async () =>
    (await readdir(path.join(config.data, "servers")).catch(() => [])).sort();
  const words = config.words.join(" ");

  await page.goto(config.origin);
  await page.getByRole("heading", { name: "Move from Docker", exact: true }).waitFor();
  const choice = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Choose file", exact: true }).click();
  await (await choice).setFiles(config.archive);
  await page.getByText(path.basename(config.archive), { exact: true }).waitFor();
  async function check() {
    await page.getByRole("textbox", { name: "Export key words" }).fill(words);
    await page.getByRole("button", { name: "Check export", exact: true }).click();
  }
  await check();
  await page.getByText("Accounts", { exact: true }).waitFor();

  // One row per captured folder, and the shared-account notice before any approval.
  const vault = page.getByRole("textbox", { name: "Folder name for /data/vaults" });
  const extra = page.getByRole("textbox", { name: "Folder name for /data/extra" });
  await vault.waitFor();
  await extra.waitFor();
  assert.equal(await vault.inputValue(), "private", "the main folder shows its default name");
  assert.equal(await extra.inputValue(), "extra", "the second folder shows its default name");
  const notice = page.getByRole("note");
  await notice.waitFor();
  assert.match(await notice.innerText(), /share one computer account/);
  assert.equal((await trace()).includes("import-started"), false, "notice shows before approval");
  await shot("1-check-defaults-and-notice");

  // A bad name is refused and writes nothing.
  await extra.fill("private");
  await check();
  await page.locator('[role="alert"]').first().waitFor();
  assert.deepEqual(await listing(), [], "a clashing folder name writes no destination");
  await page.getByRole("textbox", { name: "Folder name for /data/vaults" }).waitFor();
  assert.equal(
    await page.getByRole("button", { name: "Move", exact: true }).isDisabled(),
    true,
    "a refused name keeps the folders on screen and Move off"
  );
  await shot("2-clashing-name-refused");

  // Choose names, check again, and Move waits for that check.
  await vault.fill("Main");
  await extra.fill("Archive");
  assert.equal(
    await page.getByRole("button", { name: "Move", exact: true }).isDisabled(),
    true,
    "an unchecked name keeps Move off"
  );
  await check();
  await page.waitForFunction(() => {
    const move = document.querySelector("[data-move]");
    return move && !move.disabled;
  });
  assert.equal(
    await page.getByRole("textbox", { name: "Folder name for /data/extra" }).inputValue(),
    "Archive"
  );
  await shot("3-chosen-names-checked");

  await page.getByRole("button", { name: "Move", exact: true }).click();
  await page.getByRole("heading", { name: "Move checked", exact: true }).waitFor();
  await page.getByText(/2 accounts, \d+ tables checked/).waitFor();
  await shot("4-result");
  await page.getByRole("button", { name: "Activate this Moss", exact: true }).click();
  await page.getByRole("heading", { name: "This Moss is active", exact: true }).waitFor();
  await shot("5-done");

  const roots = (await listing()).filter((n) => n.startsWith("imported-"));
  assert.equal(roots.length, 1, "exactly one imported Moss was published");
  const dest = path.join(config.data, "servers", roots[0]);
  const out = execFileSync(config.fixture, ["settings", dest, config.postgres], {
    encoding: "utf8"
  });
  const state = JSON.parse(out.trim().split("\n").pop());
  const [first, second] = config.owners;
  const pref = (owner, key) =>
    state.preferences.find((p) => p.owner === owner && p.key === key)?.value;
  assert.equal(
    pref(first, "notes-source-path"),
    JSON.stringify(path.join(dest, "vault/Archive/notes")),
    "the notes folder resolves to the destination the owner picked"
  );
  assert.equal(
    pref(second, "people-notes-folder"),
    JSON.stringify(path.join(dest, "vault/Main", second, "people")),
    "the people folder resolves to the destination the owner picked"
  );
  for (const row of state.preferences) {
    assert.equal(row.value.includes("/data/"), false, "no setting still points at the Docker path");
  }
  assert.equal(state.notices.length, 2, "each imported account has the shared-account notice");
  assert.deepEqual(state.notices.map((n) => n.recipient).sort(), [first, second].sort());
  assert.match(state.notices[0].body, /share one computer account/);
  for (const folder of ["vault/Archive/notes/a.md"]) {
    await readFile(path.join(dest, folder), "utf8");
  }
  console.log("ok: folder choices, notice before approval, resolved settings, per-account notices");
} finally {
  await browser.close();
}
