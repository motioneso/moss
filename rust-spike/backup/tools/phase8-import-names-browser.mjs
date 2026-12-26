// Real Docker import UI with accented, emoji and symbol file names. No route interception
// or fake replies. mode "import" moves and activates, then compares every file by name and
// sha256. mode "refuse" checks an archive with a name clash and reads the refusal text.
import { chromium } from "@playwright/test";
import { readFile, readdir, mkdir } from "node:fs/promises";
import { createHash } from "node:crypto";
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

  await page.goto(config.origin);
  await page.getByRole("heading", { name: "Move from Docker", exact: true }).waitFor();
  const choice = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Choose file", exact: true }).click();
  await (await choice).setFiles(config.archive);
  await page.getByText(path.basename(config.archive), { exact: true }).waitFor();
  await page.getByRole("textbox", { name: "Export key words" }).fill(config.words.join(" "));
  await page.getByRole("button", { name: "Check export", exact: true }).click();

  if (config.mode === "refuse") {
    await page.getByText(/These files cannot move as they are/).waitFor();
    const text = await page.locator("body").innerText();
    for (const line of config.expect) {
      assert.match(text, new RegExp(line), `the screen names ${line}`);
    }
    assert.match(text, /moss-docker-export start-old-app .*\.fence\.json --nothing-imported/);
    assert.equal(await page.locator("[data-move]:not([disabled])").count(), 0, "Move stays off");
    assert.equal((await trace()).includes("import-started"), false, "nothing was moved");
    await shot("refusal-lists-files");
    console.log("ok: refusal lists the named files and the restart command; nothing moved");
  } else {
    await page.getByText("Accounts", { exact: true }).waitFor();
    await page.locator("[data-move]:not([disabled])").waitFor();
    await shot("1-check-ok");
    await page.getByRole("button", { name: "Move", exact: true }).click();
    await page.getByRole("heading", { name: "Move checked", exact: true }).waitFor();
    await shot("2-result");
    await page.getByRole("button", { name: "Activate this Moss", exact: true }).click();
    await page.getByRole("heading", { name: "This Moss is active", exact: true }).waitFor();
    await shot("3-done");
    const roots = (await readdir(path.join(config.data, "servers"))).filter((n) =>
      n.startsWith("imported-")
    );
    assert.equal(roots.length, 1, "exactly one imported Moss was published");
    const base = path.join(config.data, "servers", roots[0], "vault/private", config.owner);
    for (const [name, sha] of Object.entries(config.files)) {
      const bytes = await readFile(path.join(base, ...name.split("/")));
      assert.equal(createHash("sha256").update(bytes).digest("hex"), sha, `${name} arrives intact`);
    }
    console.log(`ok: ${Object.keys(config.files).length} notes arrive under their original names`);
  }
} finally {
  await browser.close();
}
