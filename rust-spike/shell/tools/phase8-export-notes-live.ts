/**
 * Real release server and sign-in. Private notes are written into each person's own vault
 * folder (the app has no screen that writes a note file), then the owner prepares and downloads
 * the export through the real screen. The decoded files must match what was written, and the
 * second person's note must be absent. No request interception or response rewriting.
 */
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { createHash } from "node:crypto";
import pg from "pg";
import { chromium, expect as playwrightExpect } from "@playwright/test";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

const expect = playwrightExpect.configure({ timeout: 60_000 });

assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use verify-gate");
const target = process.env.CARGO_TARGET_DIR!;
const dist = process.env.EXPORT_NOTES_DIST!;
const out = process.env.EXPORT_OUT!;
mkdirSync(out, { recursive: true });
const hold = mkdtempSync(join(out, "fixture-"));
writeFileSync(join(out, "active-fixture"), hold);
const urls = getMossDatabaseUrls();
const fixture = spawn(
  "cargo",
  [
    "+1.95.0",
    "test",
    "--offline",
    "--locked",
    "--manifest-path",
    "rust-spike/module-host/Cargo.toml",
    "--test",
    "phase6_catalog_screens",
    "--",
    "--ignored",
    "--nocapture",
    "--test-threads=1"
  ],
  {
    stdio: ["ignore", "inherit", "inherit"],
    env: {
      ...process.env,
      CATALOG_HOLD: hold,
      CATALOG_WEB: join(dist, "web"),
      JS43_APP_URL: urls.app,
      JS43_WORKER_URL: urls.worker,
      JS43_BOOTSTRAP_URL: urls.bootstrap,
      JS43_MIGRATION_URL: urls.migration,
      JS170_AUTH_URL: urls.auth,
      JS170_SERVER: join(dist, "moss-server"),
      JS170_CERTIFICATE: join(target, "debug/moss-network")
    }
  }
);
let fixtureExit: number | null = null;
const exited = new Promise<number>((resolve) =>
  fixture.on("exit", (code) => {
    fixtureExit = code ?? 1;
    resolve(fixtureExit);
  })
);
async function waitFor(path: string, timeout = 900_000) {
  const until = Date.now() + timeout;
  while (!existsSync(path)) {
    assert.equal(fixtureExit, null, `fixture ended before ${path}`);
    assert(Date.now() < until, `deadline ${path}`);
    await delay(250);
  }
}
let browser: Awaited<ReturnType<typeof chromium.launch>> | undefined;
try {
  await waitFor(join(hold, "ready.json"));
  const { origin } = JSON.parse(readFileSync(join(hold, "ready.json"), "utf8")) as {
    origin: string;
  };
  browser = await chromium.launch({
    headless: true,
    args: ["--no-sandbox", "--force-prefers-reduced-motion"]
  });
  const context = await browser.newContext({
    ignoreHTTPSErrors: true,
    viewport: { width: 1200, height: 800 },
    reducedMotion: "reduce",
    acceptDownloads: true
  });
  const email = "bootstrap-owner@example.test";
  const signIn = await context.request.post(`${origin}/api/auth/sign-in/email`, {
    headers: { origin },
    data: { email, password: "temporary-bootstrap-password-179-not-a-real-secret" }
  });
  assert.equal(signIn.status(), 200, "real sign-in");
  const ownerNotes: Record<string, string> = {
    "notes/proof-one.md": "# Proof one\nOWNER-NOTE-ONE caf\u00e9\n",
    "journal/proof-two.md": "Proof two OWNER-NOTE-TWO\n"
  };
  const otherNote = { "notes/proof-theirs.md": "SECOND-ACCOUNT-NOTE\n" };
  const db = new pg.Client({ connectionString: urls.bootstrap });
  await db.connect();
  const idOf = async (mail: string) =>
    (await db.query("SELECT id FROM app.users WHERE email=$1", [mail])).rows[0].id as string;
  const ownerId = await idOf(email);
  const otherId = await idOf("policy-member@example.test");
  await db.end();
  const instance = (
    JSON.parse(readFileSync(join(hold, "ready.json"), "utf8")) as { instance: string }
  ).instance;
  const dataFolder = (
    JSON.parse(readFileSync(join(instance, "modules.json"), "utf8")) as { data: string }
  ).data;
  const vaultBase = join(dataFolder, "vault", "private");
  mkdirSync(vaultBase, { recursive: true, mode: 0o700 });
  const plant = (id: string, files: Record<string, string>) => {
    for (const [path, body] of Object.entries(files)) {
      const full = join(vaultBase, id, path);
      mkdirSync(join(full, ".."), { recursive: true, mode: 0o700 });
      writeFileSync(full, body, { mode: 0o600 });
    }
  };
  plant(ownerId, ownerNotes);
  plant(otherId, otherNote);
  // The fixture needs two media files before it goes on; a plain screenshot of the app serves.
  const warm = await context.newPage();
  await warm.goto(`${origin}/`);
  await warm.screenshot({ path: join(hold, "overview.png") });
  await warm.screenshot({ path: join(hold, "activity.png") });
  await warm.close();
  writeFileSync(join(hold, "media-ready"), "publish");
  await waitFor(join(hold, "published"), 120_000);

  const page = await context.newPage();
  await page.goto(`${origin}/settings/export`);
  await expect(page.getByRole("heading", { name: "Your data", exact: true })).toBeVisible();
  await page.screenshot({ path: join(out, "1-idle.png") });
  await page.getByRole("button", { name: "Prepare export", exact: true }).click();
  const download = page.getByRole("link", { name: "Download", exact: true });
  await expect(download).toBeVisible({ timeout: 90_000 });
  await page.screenshot({ path: join(out, "2-ready.png") });
  const dlHref = await download.getAttribute("href");
  const [saved] = await Promise.all([page.waitForEvent("download"), download.click()]);
  assert.match(saved.suggestedFilename(), /^moss-export-\d{4}-\d{2}-\d{2}\.json$/);
  const file = join(out, "downloaded-export.json");
  await saved.saveAs(file);
  const text = readFileSync(file, "utf8");
  assert(text.startsWith('{\n  "format": "jarvis-archive/v1"'), "archive format");
  assert(text.includes(email), "the owner's own record is in the file");
  const archive = JSON.parse(text);
  const files = archive.sections.vault_files as {
    path: string;
    encoding: string;
    content: string;
    byteLength: number;
    sha256: string;
  }[];
  assert.deepEqual(
    files.map((f) => f.path),
    Object.keys(ownerNotes).sort(),
    "the two notes, in order"
  );
  const unpack = join(out, "unpacked");
  mkdirSync(unpack, { recursive: true });
  for (const f of files) {
    const bytes = Buffer.from(f.content, "base64");
    assert.equal(bytes.toString("utf8"), ownerNotes[f.path], `${f.path} matches what was written`);
    assert.equal(f.byteLength, bytes.length);
    assert.equal(f.sha256, createHash("sha256").update(bytes).digest("hex"));
    mkdirSync(join(unpack, f.path, ".."), { recursive: true });
    writeFileSync(join(unpack, f.path), bytes);
  }
  const vm = archive.manifest.vaultFiles;
  assert.equal(vm.status, "complete");
  assert.equal(vm.includedCount, 2);
  // The second person's note is absent from the archive, text and decoded bytes alike.
  assert(!text.includes("proof-theirs"), "the second person's note path is absent");
  for (const f of files) {
    assert(!Buffer.from(f.content, "base64").toString("utf8").includes("SECOND-ACCOUNT-NOTE"));
  }
  assert(
    !text.includes("policy-member@example.test"),
    "another person's record is not in the file"
  );
  const forbidden = ["password_hash", "refresh_token", "encrypted_secret", "encrypted_credential"];
  for (const word of forbidden) assert(!text.includes(word), `no ${word} in the file`);
  // A second sign-in must not be able to fetch this person's file.
  const other = await browser.newContext({ ignoreHTTPSErrors: true });
  const otherIn = await other.request.post(`${origin}/api/auth/sign-in/email`, {
    headers: { origin },
    data: {
      email: "policy-member@example.test",
      password: "temporary-bootstrap-password-179-not-a-real-secret"
    }
  });
  assert.equal(otherIn.status(), 200, "second person signs in");
  const denied = await other.request.get(`${origin}${dlHref}`);
  assert.equal(denied.status(), 404, "another person cannot download this export");
  writeFileSync(
    join(out, "results.txt"),
    "PASS phase8-export-notes-live: two private notes exported through the real screen and unpacked byte for byte; the second account's note is absent; another sign-in gets 404\n"
  );
  console.log("PASS phase8-export-notes-live");
} finally {
  await browser?.close();
  writeFileSync(join(hold, "release"), "finished");
}
assert.equal(await exited, 0, "fixture completed");
