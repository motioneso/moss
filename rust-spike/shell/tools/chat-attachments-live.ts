/** Real server/database attachment persistence gate. Launch only through run-gate.sh. */
import assert from "node:assert/strict";
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { createHash } from "node:crypto";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  readFileSync,
  rmSync,
  writeFileSync
} from "node:fs";
import { join } from "node:path";
import { homedir } from "node:os";
import { setTimeout as delay } from "node:timers/promises";
import { chromium, expect, request } from "@playwright/test";
import pg from "pg";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use scripts/run-gate.sh");
const out = process.env.CHAT_ATTACHMENTS_OUT!;
const dist = process.env.CHAT_ATTACHMENTS_DIST!;
const target = process.env.CARGO_TARGET_DIR!;
assert(out && dist && target, "Set CHAT_ATTACHMENTS_OUT, CHAT_ATTACHMENTS_DIST, CARGO_TARGET_DIR");
mkdirSync(out, { recursive: true });
const root = mkdtempSync(join(out, "instance-"));
const runnerDir = mkdtempSync(join(out, "r-"));
const urls = getMossDatabaseUrls();
const ports: string[] = [];
function claim() {
  const r = spawnSync("devports", ["claim", `chat-attachments-${process.pid}`], {
    encoding: "utf8"
  });
  assert.equal(r.status, 0);
  ports.push(r.stdout.trim());
  return ports.at(-1)!;
}
const port = claim();
const cdp = claim();
const origin = `https://localhost:${port}`;
const password = "disposable-attachment-fixture-password-1";
let server: ChildProcess | undefined;
let runner: ChildProcess | undefined;
let browser: Awaited<ReturnType<typeof chromium.launch>> | undefined;
let passed = false;
const db = new pg.Client({ connectionString: urls.bootstrap });
const api = await request.newContext({ ignoreHTTPSErrors: true });
function run(program: string, args: string[]) {
  const r = spawnSync(program, args, { encoding: "utf8" });
  assert.equal(r.status, 0, `${program}: ${r.stderr}`);
  return r.stdout;
}
async function stop() {
  if (!server || server.exitCode !== null || server.signalCode !== null) return;
  const proc = server;
  const exited = new Promise((resolve) => proc.once("exit", resolve));
  proc.kill("SIGTERM");
  await Promise.race([exited, delay(15_000)]);
  if (proc.exitCode === null && proc.signalCode === null) {
    proc.kill("SIGKILL");
    await Promise.race([exited, delay(5_000)]);
  }
  assert(proc.exitCode !== null || proc.signalCode !== null, "server stopped");
}
async function stopRunner() {
  if (!runner || runner.exitCode !== null || runner.signalCode !== null) return;
  const proc = runner;
  const exited = new Promise((resolve) => proc.once("exit", resolve));
  proc.kill("SIGTERM");
  await Promise.race([exited, delay(10_000)]);
  if (proc.exitCode === null && proc.signalCode === null) {
    proc.kill("SIGKILL");
    await Promise.race([exited, delay(5_000)]);
  }
  assert(proc.exitCode !== null || proc.signalCode !== null, "runner stopped");
}
async function start() {
  server = spawn(
    join(dist, "moss-server"),
    [
      "--network",
      join(root, "network.json"),
      "--modules",
      join(root, "modules.json"),
      "--web",
      join(dist, "web"),
      "--runner",
      runnerDir
    ],
    {
      stdio: ["ignore", "ignore", openSync(join(root, "server.log"), "a")]
    }
  );
  for (let i = 0; i < 300; i++) {
    assert.equal(server.exitCode, null, "server start");
    if ((await api.get(`${origin}/api/hello`).catch(() => null))?.ok()) return;
    await delay(200);
  }
  assert.fail("server start deadline");
}
try {
  run(join(target, "debug/moss-network"), ["local-certificate", join(root, "tls"), origin]);
  writeFileSync(
    join(root, "credentials.json"),
    JSON.stringify({
      app_url: urls.app,
      auth_url: urls.auth,
      auth_secret: "disposable-attachment-fixture-signing-secret-1",
      connector_key: "ab".repeat(32)
    }),
    { mode: 0o600 }
  );
  writeFileSync(
    join(root, "network.json"),
    JSON.stringify({
      listen: `127.0.0.1:${port}`,
      origins: [origin],
      sharing: false,
      certificate: join(root, "tls/certificate.pem"),
      private_key: join(root, "tls/key.pem"),
      credentials: join(root, "credentials.json")
    }),
    { mode: 0o600 }
  );
  writeFileSync(
    join(root, "modules.json"),
    JSON.stringify({
      data: root,
      connector_key: "ab".repeat(32),
      migrations_url: urls.migration,
      producer_url: urls.app,
      worker_url: urls.worker
    }),
    { mode: 0o600 }
  );
  await db.connect();
  await start();
  const email = `attachment-${process.pid}@fixture.invalid`;
  const signup = await api.post(`${origin}/api/auth/sign-up/email`, {
    headers: { origin },
    data: { email, name: "Attachment proof", password }
  });
  assert.equal(signup.status(), 200);
  const owner = (await db.query("SELECT id FROM app.users WHERE email=$1", [email])).rows[0]
    .id as string;
  await stop();
  const signin = join(runnerDir, "accounts", owner, "signin");
  mkdirSync(signin, { recursive: true, mode: 0o700 });
  writeFileSync(
    join(root, "runner.json"),
    JSON.stringify({
      root: runnerDir,
      gateway_bin: join(target, "debug/moss-tool-gateway"),
      confine_bin: null,
      accounts: {
        [owner]: {
          kind: "claude",
          program: join(process.cwd(), "rust-spike/shell/tools/chat_documents_stand_in_agent.py"),
          sign_in_home: signin,
          person_home: false,
          model: null
        }
      }
    }),
    { mode: 0o600 }
  );
  runner = spawn(join(target, "debug/moss-runner"), [join(root, "runner.json")], {
    stdio: ["ignore", "ignore", openSync(join(root, "runner.log"), "a")]
  });
  for (let i = 0; i < 100 && !existsSync(join(runnerDir, "runner.sock")); i++) await delay(200);
  assert(existsSync(join(runnerDir, "runner.sock")));
  await start();
  browser = await chromium.launch({
    executablePath: process.env.CHAT_ATTACHMENTS_CHROMIUM,
    args: ["--no-sandbox", "--force-prefers-reduced-motion", `--remote-debugging-port=${cdp}`]
  });
  const ctx = await browser.newContext({
    ignoreHTTPSErrors: true,
    viewport: { width: 1400, height: 1000 },
    reducedMotion: "reduce"
  });
  const login = await ctx.request.post(`${origin}/api/auth/sign-in/email`, {
    headers: { origin },
    data: { email, password }
  });
  assert.equal(login.status(), 200);
  const page = await ctx.newPage();
  await page.goto(origin);
  const openChat = async () => {
    await page
      .getByRole("button", { name: "Chat with Moss", exact: true })
      .click({ timeout: 45_000 });
    await expect(page.getByRole("button", { name: "Attach files", exact: true })).toBeEnabled();
  };
  await openChat();
  const proof = process.env.CHAT_ATTACHMENTS_HERDR === "1";
  const taskBrowser = join(homedir(), ".local/bin/herdr-browser");
  if (proof) run(taskBrowser, ["connect", cdp]);
  const shot = async (name: string) => {
    if (proof) {
      writeFileSync(join(out, `${name}-snapshot.txt`), run(taskBrowser, ["snapshot", "-i"]));
      run(taskBrowser, ["screenshot", join(out, `${name}.png`)]);
    } else await page.screenshot({ path: join(out, `${name}.png`) });
  };
  await shot("composer-enabled");
  const documents = [
    {
      name: "f45-proof.pdf",
      mimeType: "application/pdf",
      buffer: readFileSync("rust-spike/shell/attachments/src/fixtures/text.pdf")
    },
    {
      name: "f45-proof.docx",
      mimeType: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
      buffer: readFileSync("tests/fixtures/chat-attachments/resume.docx")
    }
  ];
  const documentMetas: Array<{ id: string; fileName: string }> = [];
  // A renamed payload must produce the real error UI and no successful chip.
  const refused = page.waitForResponse(
    (r) => new URL(r.url()).pathname === "/api/chat/attachments" && r.request().method() === "POST"
  );
  const badChooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Attach files", exact: true }).click();
  await (
    await badChooser
  ).setFiles({
    name: "disguised.pdf",
    mimeType: "application/pdf",
    buffer: Buffer.from("not a PDF")
  });
  assert.equal((await refused).status(), 415);
  await expect(page.locator(".chatd-attach__chip.is-error")).toContainText("disguised.pdf");
  await shot("invalid-document-control");
  await page.getByRole("button", { name: "Remove disguised.pdf", exact: true }).click();
  for (const document of documents) {
    const response = page.waitForResponse(
      (r) =>
        new URL(r.url()).pathname === "/api/chat/attachments" && r.request().method() === "POST"
    );
    const chooser = page.waitForEvent("filechooser");
    await page.getByRole("button", { name: "Attach files", exact: true }).click();
    await (await chooser).setFiles(document);
    const upload = await response;
    assert.equal(upload.status(), 201);
    documentMetas.push((await upload.json()).attachment);
    await expect(
      page.locator(".chatd-attach__chip:not(.is-uploading)").filter({ hasText: document.name })
    ).toBeVisible();
  }
  await shot("document-chips");
  const text = Buffer.from("Synthetic attachment persistence proof.\n");
  const response = page.waitForResponse(
    (r) => new URL(r.url()).pathname === "/api/chat/attachments" && r.request().method() === "POST"
  );
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Attach files", exact: true }).click();
  await (await chooser).setFiles({ name: "f41-proof.txt", mimeType: "text/plain", buffer: text });
  const uploaded = await response;
  assert.equal(uploaded.status(), 201);
  const meta = (await uploaded.json()).attachment;
  await expect(
    page.locator(".chatd-attach__chip:not(.is-uploading)").filter({ hasText: "f41-proof.txt" })
  ).toBeVisible();
  await shot("text-chip");
  const png =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aF9sAAAAASUVORK5CYII=";
  const pasted = page.waitForResponse(
    (r) => new URL(r.url()).pathname === "/api/chat/attachments" && r.request().method() === "POST"
  );
  await page.locator("textarea").evaluate((element, encoded) => {
    const bytes = Uint8Array.from(globalThis.atob(encoded), (c) => c.charCodeAt(0));
    const transfer = new globalThis.DataTransfer();
    transfer.items.add(new globalThis.File([bytes], "f41-paste.png", { type: "image/png" }));
    element.dispatchEvent(
      new globalThis.ClipboardEvent("paste", {
        clipboardData: transfer,
        bubbles: true,
        cancelable: true
      })
    );
  }, png);
  const image = await pasted;
  assert.equal(image.status(), 201);
  const imageMeta = (await image.json()).attachment;
  await expect(
    page.locator(".chatd-attach__chip:not(.is-uploading)").filter({ hasText: "f41-paste.png" })
  ).toBeVisible();
  await shot("pasted-image-chip");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect(
    page.getByText("Document replay: no. PDF read: yes. Word read: yes.", { exact: true })
  ).toBeVisible({ timeout: 45_000 });
  await expect(page.locator(".chatd-attach__sent .chatd-attach__chip")).toHaveCount(4);
  await page.reload();
  await openChat();
  await expect(page.locator(".chatd-attach__sent .chatd-attach__chip")).toHaveCount(4);
  await expect(page.locator(".chatd-attach__sent")).toContainText("f41-proof.txt");
  await expect(page.locator(".chatd-attach__sent")).toContainText("f41-paste.png");
  await expect(page.getByText("Attached files", { exact: true })).toBeVisible();
  await shot("chips-after-reload");
  await stop();
  // Force a new agent process as well as a new server; no in-memory prompt can pass replay.
  await stopRunner();
  rmSync(runnerDir, { recursive: true, force: true });
  mkdirSync(signin, { recursive: true, mode: 0o700 });
  runner = spawn(join(target, "debug/moss-runner"), [join(root, "runner.json")], {
    stdio: ["ignore", "ignore", openSync(join(root, "runner.log"), "a")]
  });
  for (let i = 0; i < 100 && !existsSync(join(runnerDir, "runner.sock")); i++) await delay(200);
  assert(existsSync(join(runnerDir, "runner.sock")));
  await start();
  await page.reload();
  await openChat();
  await expect(page.locator(".chatd-attach__sent .chatd-attach__chip")).toHaveCount(4);
  for (const [attachment, bytes] of [
    [meta, text],
    [imageMeta, Buffer.from(png, "base64")],
    ...documentMetas.map((meta, i) => [meta, documents[i].buffer] as const)
  ] as const) {
    const folder = join(root, "vault/private", owner, "attachments", attachment.id);
    assert.deepEqual(readFileSync(join(folder, "blob")), bytes);
    assert(JSON.parse(readFileSync(join(folder, "meta.json"), "utf8")).sentAt);
  }
  await shot("chips-after-server-restart");
  if (process.env.CHAT_ATTACHMENTS_REPLAY_CONTROL === "1") {
    await db.query(
      "UPDATE app.chat_messages SET tool_metadata = tool_metadata - 'attachments' WHERE role='user'"
    );
  }
  await page.locator("textarea").fill("Read the documents from my saved turn again.");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect(
    page.getByText("Document replay: yes. PDF read: yes. Word read: yes.", { exact: true })
  ).toBeVisible({ timeout: 45_000 });
  await shot("saved-document-replay-and-reads");
  const saved = (
    await db.query(
      "SELECT tool_metadata FROM app.chat_messages WHERE role='user' AND tool_metadata ? 'attachments'"
    )
  ).rows;
  for (const meta of documentMetas) {
    assert(
      saved.some((row) =>
        row.tool_metadata.attachments.some((a: { id: string }) => a.id === meta.id)
      ),
      "document metadata persisted in PostgreSQL"
    );
  }
  const digest = createHash("sha256").update(text).digest("hex");
  const results = {
    upload_status: uploaded.status(),
    paste_status: image.status(),
    attachment_only_send: true,
    chips_after_reload: 4,
    chips_after_server_restart: 4,
    stored_bytes_match: true,
    invalid_document_status: 415,
    document_replay_and_reads: true,
    documents: documents.map((document) => ({
      name: document.name,
      sha256: createHash("sha256").update(document.buffer).digest("hex")
    })),
    text_sha256: digest
  };
  writeFileSync(join(out, "results.json"), JSON.stringify(results, null, 2));
  console.log(
    "PASS PDF/DOCX upload, on-demand reads, invalid-document control, attachment-only send, PostgreSQL reload, fresh-runner replay, exact bytes; image/text retained"
  );
  console.log(JSON.stringify(results));
  passed = true;
} finally {
  await browser?.close();
  await stop();
  await stopRunner();
  await db.end();
  await api.dispose();
  rmSync(runnerDir, { recursive: true, force: true });
  if (passed) rmSync(root, { recursive: true, force: true });
  for (const reserved of ports) spawnSync("devports", ["release", reserved]);
}
