// Real M5 screen journey. Uses generated records and archive bytes, never intercepted replies.
/* global document, innerWidth */
import { chromium } from "@playwright/test";
import { mkdir, readFile, realpath, rename, stat, writeFile } from "node:fs/promises";
import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import path from "node:path";
import assert from "node:assert/strict";
import { setTimeout as delay } from "node:timers/promises";

let input = "";
for await (const chunk of process.stdin) input += chunk;
const config = JSON.parse(input);
let checkpoint = "start";
const browser = await chromium.launch({ args: ["--no-sandbox", "--force-prefers-reduced-motion"] });
const complete = Symbol("probe complete");
function command(program, args, options = {}) {
  const result = spawnSync(program, args, { encoding: "utf8", timeout: 30_000, ...options });
  assert.ok(result.status === 0, "disposable key store command succeeds");
  return result.stdout;
}
try {
  await mkdir(config.proof, { recursive: true });
  const contexts = [];
  for (const [name, viewport] of [
    ["desktop", { width: 1280, height: 900 }],
    ["phone", { width: 390, height: 844 }]
  ]) {
    const context = await browser.newContext({ ignoreHTTPSErrors: true, viewport });
    const page = await context.newPage();
    page.setDefaultTimeout(180_000);
    contexts.push({ name, context, page });
  }
  const { page, context } = contexts[0];
  const phone = contexts[1].page;
  async function signIn(page) {
    await page.goto(config.origin + "/sign-in");
    await page.getByLabel("Email", { exact: true }).fill(config.email);
    await page.getByLabel("Password", { exact: true }).fill(config.password);
    await page.getByRole("button", { name: "Sign in", exact: true }).click();
    await page.waitForURL((url) => !url.pathname.startsWith("/sign-in"));
  }
  async function open(page) {
    await page.goto(config.origin + "/settings/backups");
    await page.getByRole("heading", { name: "Backups", exact: true }).first().waitFor();
    await page.locator("#schedule:not([disabled])").waitFor();
  }
  async function shotAll(name) {
    for (const item of contexts) {
      if (item.page !== page) await open(item.page);
      assert.ok(
        (await item.page.locator("#words").inputValue()) === "",
        "proof contains no recovery input"
      );
      assert.ok(
        await item.page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
        "screen fits viewport"
      );
      await item.page.screenshot({
        path: path.join(config.proof, `${name}-${item.name}.png`),
        fullPage: true
      });
    }
  }
  async function listing() {
    const response = await context.request.get(config.origin + "/api/backups");
    assert.ok(response.status() === 200, "signed-in admin reads backup metadata");
    const text = await response.text();
    for (const secret of [config.words.join(" "), config.marker, config.content, config.password]) {
      assert.ok(
        !text.includes(secret),
        "backup API excludes generated phrase, content and password"
      );
    }
    const result = JSON.parse(text);
    for (const entry of result.backups) {
      assert.deepEqual(
        Object.keys(entry).sort(),
        ["createdAt", "id", "pinned", "size", "verified", "verifyFailed"].sort()
      );
    }
    return result;
  }
  async function action(button, status, actor = page, timeout = 180_000) {
    const response = actor.waitForResponse(
      (r) => r.url() === config.origin + "/api/backups" && r.request().method() === "POST",
      { timeout }
    );
    await button.click();
    assert.ok((await response).status() === status, "backup action returns expected status");
    await actor.locator("#back-up:not([disabled])").waitFor({ timeout });
  }
  const folderRow = page.locator(".backup-row", { has: page.locator("#change-folder") });
  async function chooseFolder(folder) {
    await page.locator("#change-folder:not([disabled])").click();
    await page.locator("#folder-input").fill(folder);
    await page.locator("#folder-continue").click();
  }
  async function moveFolder(folder, confirm) {
    await chooseFolder(folder);
    const dialog = page.locator("#move-dialog");
    await dialog.waitFor();
    await dialog.getByRole("button", { name: confirm, exact: true }).click();
    const moving = page.locator("#folder-move:not([hidden])");
    const finished = page.locator('#folder-status:is([data-state="done"], [data-state="settled"])');
    return { moving, finished };
  }
  checkpoint = "access controls";
  const anonymous = await browser.newContext({ ignoreHTTPSErrors: true });
  for (const [method, route, data] of [
    ["GET", "/settings-pane/backups"],
    ["GET", "/api/backups"],
    ["POST", "/api/backups", { action: "backup" }],
    ["PUT", "/api/backups/settings", { hour: null }],
    ["POST", "/api/backups/folder/check", { folder: config.folder }],
    ["POST", "/api/backups/folder", { folder: config.folder }],
    ["POST", "/api/backups/restore", { id: "missing", words: "" }]
  ]) {
    const response = await anonymous.request.fetch(config.origin + route, {
      method,
      data,
      maxRedirects: 0
    });
    assert.ok(
      [401, 403, 303, 302, 307].includes(response.status()),
      "anonymous backup route is refused"
    );
  }
  await anonymous.close();
  for (const item of contexts) await signIn(item.page);
  if (config.probe === "metadata") {
    checkpoint = "metadata projection";
    await listing();
    throw complete;
  }
  checkpoint = "empty screen";
  // Enter through the shipped settings link before any direct screen reloads.
  // A phone shows the Settings list only on the index.
  for (const item of contexts) {
    await item.page.goto(config.origin + "/settings");
    await item.page.getByRole("link", { name: "Backups", exact: true }).click();
    await item.page.waitForURL(config.origin + "/settings/backups");
    await item.page.locator("#schedule:not([disabled])").waitFor();
  }
  await page.getByText("No backups yet", { exact: true }).waitFor();
  await page.locator("#schedule").selectOption("off");
  await page.locator("#schedule:not([disabled])").waitFor();
  await shotAll("empty");
  checkpoint = "member sign-in";
  // Installed signup closes after owner setup and has no user-approval route. The generated
  // active member must sign in through production auth before its backup refusals count.
  const ordinary = await browser.newContext({ ignoreHTTPSErrors: true });
  const member = config.member;
  const signedIn = await ordinary.request.post(config.origin + "/api/auth/sign-in/email", {
    data: { email: member.email, password: config.password },
    headers: { origin: config.origin }
  });
  checkpoint = `member sign-in HTTP ${signedIn.status()}`;
  assert.ok(signedIn.status() === 200, "member signs in through the real route");
  const memberSession = await ordinary.request.get(config.origin + "/api/me");
  checkpoint = `member session HTTP ${memberSession.status()}`;
  assert.ok(memberSession.status() === 200, "ordinary account has an active authenticated session");
  const identity = (await memberSession.json()).user;
  assert.ok(
    identity.id === member.id && identity.status === "active" && !identity.isInstanceAdmin,
    "real authenticated session belongs to the active non-admin fixture"
  );
  checkpoint = "access controls";
  for (const route of ["/settings-pane/backups", "/api/backups"]) {
    const response = await ordinary.request.get(config.origin + route, { maxRedirects: 0 });
    assert.ok(response.status() === 403, "signed-in member cannot read backups");
  }
  for (const [method, route, data] of [
    ["POST", "/api/backups", { action: "backup" }],
    ["PUT", "/api/backups/settings", { hour: null }],
    ["POST", "/api/backups/folder/check", { folder: config.folder }],
    ["POST", "/api/backups/folder", { folder: config.folder }],
    ["POST", "/api/backups/restore", { id: "missing", words: "" }]
  ]) {
    assert.ok(
      (
        await ordinary.request.fetch(config.origin + route, {
          method,
          data,
          headers: { origin: config.origin }
        })
      ).status() === 403,
      "signed-in member cannot mutate backups"
    );
  }
  await ordinary.close();
  if (config.probe === "permissions") throw complete;
  checkpoint = "backup verify and pin";
  await action(page.getByRole("button", { name: "Back up now", exact: true }), 200);
  let current = await listing();
  assert.ok(current.backups.length === 1, "Back up now creates a real archive");
  const good = current.backups[0].id;
  const row = (actor = page) => actor.locator(`[data-backup="${good}"]`);
  await open(phone);
  await action(row(phone).getByRole("button", { name: "Verify", exact: true }), 200, phone);
  await open(page);
  await row().getByText("Verified", { exact: true }).waitFor();
  await action(row().getByRole("button", { name: "Pin", exact: true }), 200);
  assert.ok(
    (await listing()).backups.find((b) => b.id === good).pinned,
    "Pin persists in real ledger"
  );
  await shotAll("verified-pinned");
  await action(row(phone).getByRole("button", { name: "Unpin", exact: true }), 200, phone);
  await open(page);
  assert.ok(
    !(await listing()).backups.find((b) => b.id === good).pinned,
    "Unpin persists in real ledger"
  );
  checkpoint = "failed verify";
  await action(phone.getByRole("button", { name: "Back up now", exact: true }), 200, phone);
  await open(page);
  current = await listing();
  const damaged = current.backups.find((b) => b.id !== good).id;
  const archive = path.join(current.settings.folder, damaged + ".mossbak");
  const bytes = await readFile(archive);
  bytes[bytes.length - 1] ^= 1;
  await writeFile(archive, bytes);
  await action(
    page.locator(`[data-backup="${damaged}"]`).getByRole("button", { name: "Verify", exact: true }),
    422
  );
  await page.locator('[data-code="app_backup_verify_failed"]').waitFor();
  assert.ok(
    (await listing()).backups.find((b) => b.id === damaged).verifyFailed,
    "failed verify persists"
  );
  await shotAll("failed-verify");
  await action(
    phone
      .locator(`[data-backup="${damaged}"]`)
      .getByRole("button", { name: "Verify", exact: true }),
    422,
    phone
  );
  await phone.locator('[data-code="app_backup_verify_failed"]').waitFor();
  checkpoint = "remote admin recovery boundary";
  if (config.remote) {
    const enabled = await context.request.put(config.origin + "/api/network", {
      data: { sharing: true },
      headers: { origin: config.origin }
    });
    assert.ok(enabled.status() === 200, "real authenticated route enables sharing");
    const remote = await browser.newContext({
      ignoreHTTPSErrors: true,
      viewport: { width: 390, height: 844 }
    });
    try {
      const remotePage = await remote.newPage();
      await remotePage.goto(config.remote + "/sign-in");
      await remotePage.getByLabel("Email", { exact: true }).fill(config.email);
      await remotePage.getByLabel("Password", { exact: true }).fill(config.password);
      await remotePage.getByRole("button", { name: "Sign in", exact: true }).click();
      await remotePage.waitForURL((url) => !url.pathname.startsWith("/sign-in"));
      await remotePage.goto(config.remote + "/settings/backups");
      await remotePage.getByText("Desktop app only", { exact: true }).waitFor();
      for (const route of [
        "/settings-pane/backups",
        "/api/backups",
        "/api/backups?recovery=true",
        "/api/recovery-key",
        "/api/backups/recovery-key",
        "/api/keystore/recovery-key"
      ]) {
        const response = await remote.request.get(config.remote + route);
        const text = await response.text();
        assert.ok(
          !text.includes(config.words.join(" ")),
          "remote admin cannot obtain generated recovery phrase"
        );
      }
      assert.ok((await remotePage.locator('[aria-label="Recovery words"]').count()) === 0);
      await remotePage.screenshot({
        path: path.join(config.proof, "remote-admin-phone.png"),
        fullPage: true
      });
    } finally {
      await remote.close();
      const disabled = await context.request.put(config.origin + "/api/network", {
        data: { sharing: false },
        headers: { origin: config.origin }
      });
      assert.ok(disabled.status() === 200, "real route closes sharing after remote proof");
    }
  }
  checkpoint = "recovery words unavailable over HTTP";
  // The independent signed-in browser sees the same projection and no recovery display control.
  for (const item of contexts) {
    await open(item.page);
    assert.ok((await item.page.getByText("Desktop app only", { exact: true }).count()) === 1);
    assert.ok((await item.page.locator('[aria-label="Recovery words"]').count()) === 0);
    for (const route of [
      "/api/backups",
      "/api/backups?recovery=true",
      "/settings-pane/backups",
      "/api/recovery-key",
      "/api/backups/recovery-key",
      "/api/keystore/recovery-key"
    ]) {
      const response = await item.context.request.get(config.origin + route);
      const text = await response.text();
      assert.ok(
        !text.includes(config.words.join(" ")),
        "HTTP response does not reveal generated recovery phrase"
      );
    }
  }
  if (config.linux && config.probe === "locked") {
    checkpoint = "locked store";
    const alias = command("gdbus", [
      "call",
      "--session",
      "--dest",
      "org.freedesktop.secrets",
      "--object-path",
      "/org/freedesktop/secrets",
      "--method",
      "org.freedesktop.Secret.Service.ReadAlias",
      "default"
    ]);
    const collection = alias.match(/objectpath '([^']+)'/)[1];
    command("gdbus", [
      "call",
      "--session",
      "--dest",
      "org.freedesktop.secrets",
      "--object-path",
      "/org/freedesktop/secrets",
      "--method",
      "org.freedesktop.Secret.Service.Lock",
      `[objectpath '${collection}']`
    ]);
    await action(page.getByRole("button", { name: "Back up now", exact: true }), 422);
    const lockedResponse = await context.request.post(config.origin + "/api/backups", {
      data: { action: "backup" },
      headers: { origin: config.origin }
    });
    assert.ok(
      lockedResponse.status() === 422 &&
        (await lockedResponse.json()).code === "app_keystore_locked",
      "locked store reports the actionable code"
    );
    await page.locator('[data-code="app_keystore_locked"]').waitFor();
    // Preserve the error on each viewport by exercising the real operation there too.
    await page.screenshot({ path: path.join(config.proof, "locked-desktop.png"), fullPage: true });
    await phone.getByRole("button", { name: "Back up now", exact: true }).click();
    await phone.locator('[data-code="app_keystore_locked"]').waitFor();
    await phone.screenshot({ path: path.join(config.proof, "locked-phone.png"), fullPage: true });
    // Make the real saved schedule due; the background scheduler, not an HTTP fake,
    // must persist its failure. All records belong to this disposable instance.
    const settingsFile = path.join(config.instance, "backup-settings.json");
    const saved = JSON.parse(await readFile(settingsFile, "utf8"));
    await writeFile(settingsFile, JSON.stringify({ ...saved, hour: 3, lastDay: 0, problem: null }));
    const deadline = Date.now() + 90_000;
    while ((await listing()).settings.problem !== "app_keystore_locked") {
      assert.ok(Date.now() < deadline, "due scheduler persists locked-store failure");
      await delay(1000);
    }
    await open(page);
    await page.locator('[data-code="app_keystore_locked"]').waitFor();
    await page.screenshot({
      path: path.join(config.proof, "scheduled-locked-desktop.png"),
      fullPage: true
    });
    throw complete;
  }
  checkpoint = "wrong recovery input";
  await open(phone);
  await row(phone).getByRole("button", { name: "Restore", exact: true }).click();
  await phone.screenshot({
    path: path.join(config.proof, "restore-confirm-phone.png"),
    fullPage: true
  });
  await phone
    .getByRole("textbox", { name: "Recovery key words" })
    .fill([...config.words].reverse().join(" "));
  await phone
    .locator("#restore-form")
    .getByRole("button", { name: "Restore", exact: true })
    .click();
  await phone.locator('[data-code="app_backup_wrong_key"]').waitFor();
  assert.ok(
    (await phone.locator("#words").inputValue()) === "",
    "failed restore clears recovery input"
  );
  await phone.screenshot({ path: path.join(config.proof, "wrong-key-phone.png"), fullPage: true });
  await open(page);
  checkpoint = "restore cutover";
  await writeFile(
    path.join(config.instance, "vault/after-backup.txt"),
    "generated after-backup fixture"
  );
  await row().getByRole("button", { name: "Restore", exact: true }).click();
  await page.screenshot({
    path: path.join(config.proof, "restore-confirm-desktop.png"),
    fullPage: true
  });
  await page.getByRole("textbox", { name: "Recovery key words" }).fill(config.words.join(" "));
  await page.locator("#restore-form").getByRole("button", { name: "Restore", exact: true }).click();
  await page.getByRole("heading", { name: "Restoring", exact: true }).waitFor();
  await page.screenshot({
    path: path.join(config.proof, "restore-progress-desktop.png"),
    fullPage: true
  });
  if (config.probe === "activation") {
    checkpoint = "activated restore stays selected";
    await page.locator('[data-code="app_restore_failed"]').waitFor({ timeout: 600_000 });
    assert.ok((await listing()).operation.code === "app_restore_failed");
    await assert.rejects(stat(path.join(config.instance, "vault/after-backup.txt")), {
      code: "ENOENT"
    });
    await shotAll("activation-failed");
    throw complete;
  }
  if (config.probe === "rollback" || config.probe === "worker") {
    checkpoint =
      config.probe === "worker"
        ? "worker failure returns to source"
        : "failed restore returns to source";
    await page
      .locator('[data-code="app_restore_failed"]')
      .waitFor({ timeout: config.probe === "worker" ? 30_000 : 600_000 });
    assert.ok(
      (await listing()).operation.code === "app_restore_failed",
      "failed restore returns to original authenticated server"
    );
    assert.ok(await page.locator("#progress").isHidden(), "failed restore ends progress display");
    assert.ok(await page.locator("#back-up").isEnabled(), "failed restore allows another backup");
    assert.ok(
      (await readFile(path.join(config.instance, "vault/after-backup.txt"), "utf8")) ===
        "generated after-backup fixture",
      "failed restore keeps the newer original file"
    );
    await shotAll("restore-failed");
    checkpoint = "dismiss stale restore result";
    const retried = page.waitForResponse((r) => r.url() === config.origin + "/api/backups");
    await page.getByRole("button", { name: "Retry", exact: true }).click();
    assert.equal((await retried).status(), 200);
    await page.locator("#back-up:not([disabled])").waitFor();
    assert.equal((await listing()).operation, null, "retry dismisses the failed restore result");
    for (const item of contexts) {
      await open(item.page);
      assert.equal(await item.page.locator('[data-code="app_restore_failed"]').count(), 0);
      assert.ok(await item.page.locator("#progress").isHidden());
      assert.ok(await item.page.locator("#done").isHidden());
    }
    console.log("ok: retry clears a real failed restore across desktop, phone and reload");
    throw complete;
  }
  await page.getByRole("heading", { name: "Done", exact: true }).waitFor({ timeout: 600_000 });
  current = await listing();
  assert.ok(current.operation.step === "done", "same-instance restore reaches done after restart");
  assert.ok(current.backups.length === 2, "default backup folder and ledger survive cutover");
  await shotAll("restored");
  checkpoint = "dismiss completed restore result";
  await page.getByRole("link", { name: "Open Moss", exact: true }).click();
  await page.waitForURL(config.origin + "/today");
  assert.equal((await listing()).operation, null, "Open Moss dismisses the completed restore");
  for (const item of contexts) {
    await open(item.page);
    assert.ok(await item.page.locator("#done").isHidden(), "completed restore stays dismissed");
  }
  console.log("ok: Open Moss clears completed restore across desktop, phone and reload");
  checkpoint = "refused folder";
  await chooseFolder(path.join(config.folder, "missing"));
  await page.locator('#folder-check[data-state="failed"]').waitFor();
  assert.equal(await page.locator("#folder-check").innerText(), "Folder not found.");
  assert.ok(await page.locator("#move-dialog").isHidden(), "a refused folder asks nothing more");
  await page.locator("#folder-dialog").screenshot({
    path: path.join(config.proof, "folder-refused-desktop.png")
  });
  await page.locator("#folder-cancel").click();
  checkpoint = "folder move";
  if (config.bulk) {
    // Two larger real archives make the move last long enough to watch it advance,
    // whichever order the folder lists them in.
    const backUp = page.getByRole("button", { name: "Back up now", exact: true });
    for (const name of ["bulk-1.bin", "bulk-2.bin"]) {
      await writeFile(path.join(config.instance, "vault", name), randomBytes(config.bulk));
      await action(backUp, 200, page, 900_000);
    }
  }
  const before = await listing();
  const original = before.settings.folder;
  await chooseFolder(config.folder);
  await page.locator("#move-dialog").waitFor();
  assert.equal(
    await page.locator("#move-title").innerText(),
    `Move ${before.backups.length} backups?`
  );
  await page.locator("#move-dialog").screenshot({
    path: path.join(config.proof, "folder-confirm-desktop.png")
  });
  await page.locator("#move-cancel").click();
  await moveFolder(config.folder, "Move backups");
  if (config.bulk) {
    await page
      .locator("#folder-moving", { hasText: /^Moving backups\. [1-9]\d* of \d+$/ })
      .waitFor();
    await folderRow.screenshot({ path: path.join(config.proof, "folder-moving-desktop.png") });
  }
  // The success line holds its full wording for a few seconds, then settles to a stamp.
  await page.locator('#folder-status[data-state="done"]').waitFor({ timeout: 600_000 });
  assert.match(
    await page.locator("#folder-status").innerText(),
    new RegExp(`Backups now go to .+\\. ${before.backups.length} moved\\.`)
  );
  await folderRow.screenshot({ path: path.join(config.proof, "folder-moved-desktop.png") });
  current = await listing();
  assert.equal(
    await realpath(path.dirname(current.settings.folder)),
    await realpath(config.folder),
    "folder selection persists inside the chosen directory"
  );
  assert.ok(current.backups.length === before.backups.length, "move retains archive list");
  assert.ok(current.move.state === "done", "listing reports the finished move");
  for (const entry of current.backups) {
    assert.ok((await stat(path.join(original, entry.id + ".mossbak"))).isFile(), "old copy kept");
    assert.ok((await stat(path.join(current.settings.folder, entry.id + ".mossbak"))).isFile());
  }
  await page.locator("#schedule").selectOption("23");
  await page.locator("#schedule:not([disabled])").waitFor();
  assert.ok((await listing()).settings.hour === 23, "daily schedule persists");
  await shotAll("settings");
  checkpoint = "unreachable folder";
  current = await listing();
  const unavailable = current.settings.folder;
  const retained = unavailable + "-offline";
  await rename(unavailable, retained);
  await page.reload();
  await page.locator('[data-code="app_backup_unavailable"]').waitFor();
  await phone.reload();
  await phone.locator('[data-code="app_backup_unavailable"]').waitFor();
  for (const item of contexts) {
    await item.page.screenshot({
      path: path.join(config.proof, `unreachable-folder-${item.name}.png`),
      fullPage: true
    });
  }
  await assert.rejects(stat(unavailable), { code: "ENOENT" });
  const replacement = config.folder + "-replacement";
  await mkdir(replacement);
  await (await moveFolder(replacement, "Use folder")).finished.waitFor({ timeout: 60_000 });
  current = await listing();
  assert.equal(await realpath(path.dirname(current.settings.folder)), await realpath(replacement));
  assert.ok(current.settings.hour === 23, "replacement folder preserves the saved schedule");
  assert.ok(current.backups.length === 0, "explicit replacement starts an empty backup store");
  assert.ok((await stat(path.join(retained, good + ".mossbak"))).isFile());
  await assert.rejects(stat(unavailable), { code: "ENOENT" });
  await shotAll("replacement-folder");
  console.log(
    "ok: desktop and phone empty, capture, verify, pin, damaged archive, restore and settings"
  );
  console.log("not proven in this journey: locked store UI (separate Linux probe)");
  console.log(
    config.remote
      ? "ok: signed-in admin over real non-loopback socket cannot read recovery phrase"
      : "not proven: remote socket on this platform"
  );
  console.log("not proven: native recovery password/export UI");
} catch (error) {
  if (error === complete) {
    console.log("ok: focused security probe");
  } else {
    console.log(`FAIL: phase7_backup_screens checkpoint: ${checkpoint}`);
    process.exitCode = 1;
  }
} finally {
  await browser.close();
}
