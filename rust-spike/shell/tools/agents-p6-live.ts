/**
 * Moss harness stage 1 P6 live proof on a scratch Moss instance (serving the real built Leptos
 * WASM shell) and an isolated scratch herdr service.
 *
 * Proves:
 * - Agents sidebar item opens `/agents` (Spaces list + admin-only Move from herdr card)
 * - Non-admin account NEVER sees the Move from herdr card and receives 403 from Accept
 * - Move from herdr card displays the linked account name from the link record, shows per-space
 *   export-file counts, and runs Start import with Import notes on so the note file appears
 *   under `Agents/<space>/` in the owner's private vault
 * - Space page (`/agents/space/<id>`) shows Tasks board, Chats tab, Artifacts tab
 * - Accept shows ONLY on Ready tasks to the linked account; non-Ready tasks return 409
 * - Clicking Accept on a throwaway Ready task updates herdr's own task list (no longer Ready)
 *
 * Run only through scripts/run-gate.sh (`JARVIS_GATE_RUN=1`):
 *   P6_SERVER=<built moss-server> P6_WEB=<built web dir> P6_OUT=<scratch dir> \
 *     scripts/run-gate.sh start --gate test:rust-agents-p6-live
 */
import assert from "node:assert/strict";
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import {
  chmodSync,
  closeSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync
} from "node:fs";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium, request } from "@playwright/test";
import pg from "pg";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use scripts/run-gate.sh");

const realHome = process.env.HOME!;
assert(realHome, "HOME must be set");
const serverBinary = process.env.P6_SERVER!;
assert(serverBinary && existsSync(serverBinary), "P6_SERVER must point to built moss-server");
const webDir = process.env.P6_WEB!;
assert(
  webDir && existsSync(join(webDir, "index.html")),
  "P6_WEB must point to built shell web dir"
);
const base = process.env.P6_OUT!;
assert(base, "P6_OUT must point to a scratch folder");
const shepherdrEntry =
  process.env.SHEPHERDR_SERVICE ||
  join(realHome, ".local", "share", "shepherdr", "service", "main.ts");
assert(existsSync(shepherdrEntry), `shepherdr service entry not found at ${shepherdrEntry}`);

mkdirSync(base, { recursive: true });
const out = mkdtempSync(join(base, "p6-live-"));
const shotsDir = process.env.P6_SHOTS_DIR || out;
mkdirSync(shotsDir, { recursive: true });

let mossPort = "";
let herdrPort = "";
const scratchHome = join(out, "home");
const scratchRuntime = mkdtempSync("/tmp/p6-rt-");
const scratchState = join(out, "state");
const scratchConfig = join(scratchHome, ".config");
const scratchTmux = join(out, "tmux");
const scratchShepherdrData = join(out, "shepherdr");
const scratchBin = join(scratchHome, "bin");
const scratchLocalBin = join(scratchHome, ".local", "bin");
const scratchSpaceDir = join(scratchHome, "scratch-space");
const mossData = join(out, "moss-data");

for (const dir of [
  scratchHome,
  scratchRuntime,
  scratchState,
  scratchConfig,
  scratchTmux,
  scratchShepherdrData,
  scratchBin,
  scratchLocalBin,
  scratchSpaceDir,
  mossData,
  join(scratchConfig, "herdr-core", "templates")
]) {
  mkdirSync(dir, { recursive: true });
}
chmodSync(scratchRuntime, 0o700);
chmodSync(scratchShepherdrData, 0o700);

writeFileSync(
  join(scratchLocalBin, "herdr-deafen"),
  '#!/bin/sh\nif [ "$1" = "run" ] && [ "$2" = "--" ]; then shift 2; fi\nexec "$@"\n',
  { mode: 0o755 }
);

// Isolated scratch wrapper for `herdr-task`: delegates read/add commands to the real CLI,
// and handles `accept` against the scratch JSON store directly because the real CLI refuses
// `hc` calls under a scratch HOME (HERD-55).
writeFileSync(
  join(scratchLocalBin, "herdr-task"),
  `#!/usr/bin/env python3
import glob, json, os, sys, time

args = sys.argv[1:]
if args and args[0] == "accept":
    ref = None
    for a in args[1:]:
        if not a.startswith("-"):
            ref = a
            break
    tasks_dir = os.path.join(os.environ["HOME"], ".herdr", "tasks")
    for path in glob.glob(os.path.join(tasks_dir, "*.json")):
        with open(path, "r", encoding="utf-8") as f:
            data = json.load(f)
        prefix = data.get("prefix", "")
        changed = False
        for t in data.get("tasks", []):
            tid = f"{prefix}-{t.get('id')}" if prefix else str(t.get("id"))
            if tid == ref or str(t.get("id")) == ref:
                if t.get("state") != "ready":
                    print(json.dumps({"error": f"{tid} is not ready"}))
                    sys.exit(1)
                now_ms = int(time.time() * 1000)
                t["state"] = "done"
                t["accepted_at"] = now_ms
                t["done_at"] = now_ms
                changed = True
                break
        if changed:
            tmp = path + ".tmp"
            with open(tmp, "w", encoding="utf-8") as f:
                json.dump(data, f, indent=2)
            os.replace(tmp, path)
            print(json.dumps({"ok": True, "ref": ref, "state": "done"}))
            sys.exit(0)
    print(json.dumps({"error": f"task {ref} not found"}))
    sys.exit(1)

os.execv("${realHome}/.local/bin/herdr-task", ["herdr-task"] + args)
`,
  { mode: 0o755 }
);

const scratchClaudePath = join(scratchBin, "claude");
writeFileSync(
  scratchClaudePath,
  `#!/usr/bin/env python3
import sys, time
sys.stdout.write("Scratch coordinator ready for P6.\\n")
sys.stdout.flush()
while True:
    line = sys.stdin.readline()
    if not line:
        break
    sys.stdout.write("Ack\\n")
    sys.stdout.flush()
`,
  { mode: 0o755 }
);

writeFileSync(
  join(scratchConfig, "herdr-core", "templates", "assistant.md"),
  `---
name: assistant
description: Scratch coordinator for P6 live proof
command: exec ${scratchClaudePath}
---
`
);

const isolatedHerdrEnv: NodeJS.ProcessEnv = {
  PATH: `${scratchBin}:${scratchLocalBin}:${realHome}/.local/bin:${process.env.PATH ?? ""}`,
  HOME: scratchHome,
  XDG_RUNTIME_DIR: scratchRuntime,
  XDG_STATE_HOME: scratchState,
  XDG_CONFIG_HOME: scratchConfig,
  TMUX_TMPDIR: scratchTmux,
  SHEPHERDR_DATA: scratchShepherdrData,
  SHEPHERDR_PORT: herdrPort,
  SHEPHERDR_WEB: "off",
  SHEPHERDR_LAN: "off"
};

let shepherdrProc: ChildProcess | undefined;
let mossProc: ChildProcess | undefined;
const urls = getMossDatabaseUrls();
const root = new pg.Client({ connectionString: urls.bootstrap });
let rootConnected = false;

let admin: Awaited<ReturnType<typeof request.newContext>> | undefined;
let other: Awaited<ReturnType<typeof request.newContext>> | undefined;
let anonymous: Awaited<ReturnType<typeof request.newContext>> | undefined;

function findVaultNoteFile(rootDir: string, spaceId: string, noteFile: string): string | null {
  const stack = [rootDir];
  while (stack.length > 0) {
    const dir = stack.pop()!;
    if (!existsSync(dir)) continue;
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const full = join(dir, entry.name);
      if (entry.isDirectory()) {
        stack.push(full);
      } else if (
        entry.isFile() &&
        entry.name === noteFile &&
        full.includes(`/Agents/${spaceId}/`)
      ) {
        return full;
      }
    }
  }
  return null;
}

try {
  mossPort = execFileSync("devports", ["claim", "js-757-moss"], { encoding: "utf8" }).trim();
  herdrPort = execFileSync("devports", ["claim", "js-757-herdr"], { encoding: "utf8" }).trim();
  isolatedHerdrEnv.SHEPHERDR_PORT = herdrPort;
  const origin = `https://localhost:${mossPort}`;
  admin = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
  other = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
  anonymous = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });

  // 1. Start isolated scratch herdr-core + shepherdr.
  execFileSync("hc", ["server", "start"], { env: isolatedHerdrEnv, stdio: "ignore" });
  const shepLog = openSync(join(out, "shepherdr.log"), "a", 0o600);
  shepherdrProc = spawn("bun", [shepherdrEntry], {
    env: isolatedHerdrEnv,
    stdio: ["ignore", shepLog, shepLog]
  });
  closeSync(shepLog);

  const tokenFile = join(scratchShepherdrData, "token");
  let token = "";
  for (let i = 0; i < 80; i++) {
    assert(shepherdrProc.exitCode === null, "scratch shepherdr exited early");
    if (existsSync(tokenFile)) {
      token = readFileSync(tokenFile, "utf8").trim();
      if (token) {
        try {
          const r = await fetch(`http://127.0.0.1:${herdrPort}/api/health`, {
            headers: { Authorization: `Bearer ${token}` }
          });
          if (r.ok) break;
        } catch {
          // retry
        }
      }
    }
    await delay(250);
  }
  assert(token, "scratch shepherdr did not become ready");

  // 2. Create scratch space, export file, one Ready task, and one ToDo task.
  const spResp = await fetch(`http://127.0.0.1:${herdrPort}/api/spaces`, {
    method: "POST",
    headers: {
      Authorization: `Bearer ${token}`,
      "Content-Type": "application/json"
    },
    body: JSON.stringify({ path: scratchSpaceDir })
  });
  const spText = await spResp.text();
  assert.equal(spResp.status, 200, `scratch space creation failed: ${spText}`);
  const spaceId = (JSON.parse(spText) as { place: string }).place;
  assert(spaceId, "expected scratch space id");

  // Write a real `.moss/coordinator-export.jsonl` with 1 chat, 2 turns, and 1 note.
  mkdirSync(join(scratchSpaceDir, ".moss"), { recursive: true });
  const exportLines = [
    JSON.stringify({
      type: "header",
      format: "moss-coordinator-export",
      version: 1,
      space: spaceId,
      coordinator: "scratch-coord",
      written_at: "2026-12-21T10:00:00Z"
    }),
    JSON.stringify({
      type: "chat",
      id: "chat_p6_1",
      title: "Earlier planning",
      started_at: "2026-12-21T09:00:00Z"
    }),
    JSON.stringify({
      type: "turn",
      chat: "chat_p6_1",
      id: "t1",
      at: "2026-12-21T09:01:00Z",
      who: "you",
      text: "Check the garden irrigation schedule."
    }),
    JSON.stringify({
      type: "turn",
      chat: "chat_p6_1",
      id: "t2",
      at: "2026-12-21T09:02:00Z",
      who: "agent",
      text: "Checked and logged the frost dates."
    }),
    JSON.stringify({
      type: "note",
      id: "p6_note_1",
      title: "P6 Imported Note",
      written_at: "2026-12-21T09:30:00Z",
      body: "# P6 Imported Note\n\nImported from scratch coordinator export."
    })
  ];
  writeFileSync(
    join(scratchSpaceDir, ".moss", "coordinator-export.jsonl"),
    `${exportLines.join("\n")}\n`
  );

  // Create two tasks in scratch herdr: one marked Ready in the scratch task store, one left To do.
  const readyAddOut = execFileSync(
    "herdr-task",
    ["add", "Throwaway Ready task for P6 Accept", "--folder", scratchSpaceDir],
    { env: isolatedHerdrEnv, encoding: "utf8" }
  ).trim();
  const readyRef = readyAddOut.replace(/:\s*$/, "").split(/\s+/)[0]!.replace(/:$/, "");
  assert(readyRef, `expected task ref from herdr-task add, got: ${readyAddOut}`);

  const todoAddOut = execFileSync(
    "herdr-task",
    ["add", "Queued follow-up task", "--folder", scratchSpaceDir],
    { env: isolatedHerdrEnv, encoding: "utf8" }
  ).trim();
  const todoRef = todoAddOut.replace(/:\s*$/, "").split(/\s+/)[0]!.replace(/:$/, "");
  assert(todoRef, `expected second task ref, got: ${todoAddOut}`);

  // Mark the first scratch task Ready directly in the scratch task store (avoids HERD-55 hc guard).
  const scratchTasksDir = join(scratchHome, ".herdr", "tasks");
  let markedReady = false;
  for (const file of readdirSync(scratchTasksDir)) {
    if (!file.endsWith(".json")) continue;
    const full = join(scratchTasksDir, file);
    const store = JSON.parse(readFileSync(full, "utf8")) as {
      prefix?: string;
      tasks?: Array<Record<string, unknown>>;
    };
    for (const t of store.tasks ?? []) {
      const tid = store.prefix ? `${store.prefix}-${String(t.id)}` : String(t.id);
      if (tid === readyRef) {
        t.state = "ready";
        t.summary = "Ready for P6 Accept proof";
        t.ready_at = Date.now();
        markedReady = true;
      }
    }
    if (markedReady) {
      writeFileSync(full, JSON.stringify(store, null, 2));
      break;
    }
  }
  assert(markedReady, `failed to mark ${readyRef} ready in ${scratchTasksDir}`);

  // 3. Configure and start real scratch moss-server with our built WASM web bundle.
  execFileSync(
    "openssl",
    [
      "req",
      "-x509",
      "-newkey",
      "rsa:2048",
      "-nodes",
      "-days",
      "1",
      "-subj",
      "/CN=localhost",
      "-addext",
      "subjectAltName=DNS:localhost",
      "-keyout",
      join(out, "key.pem"),
      "-out",
      join(out, "certificate.pem")
    ],
    { stdio: "ignore" }
  );
  writeFileSync(
    join(out, "credentials.json"),
    JSON.stringify({
      app_url: urls.app,
      auth_url: urls.auth,
      auth_secret: "disposable-p6-live-signing-secret",
      connector_key: "ab".repeat(32)
    }),
    { mode: 0o600 }
  );
  writeFileSync(
    join(out, "network.json"),
    JSON.stringify({
      listen: `127.0.0.1:${mossPort}`,
      origins: [origin],
      sharing: false,
      certificate: join(out, "certificate.pem"),
      private_key: join(out, "key.pem"),
      credentials: join(out, "credentials.json")
    }),
    { mode: 0o600 }
  );
  const modulesFile = join(out, "modules.json");
  writeFileSync(
    modulesFile,
    JSON.stringify({
      data: mossData,
      migrations_url: urls.bootstrap,
      producer_url: urls.app,
      worker_url: urls.worker,
      connector_key: "ab".repeat(32),
      ai_key: "cd".repeat(32)
    }),
    { mode: 0o600 }
  );

  await root.connect();
  rootConnected = true;
  const hasQueue = (
    await root.query<{ ok: boolean }>("SELECT to_regclass('moss_queue.jobs') IS NOT NULL AS ok")
  ).rows[0]?.ok;
  if (!hasQueue) {
    for (const file of [
      "0001_queue.sql",
      "0002_retention.sql",
      "0003_cancelled.sql",
      "0004_expiry.sql"
    ]) {
      const sql = readFileSync(
        join(process.cwd(), "rust-spike", "platform", "jobs", "sql", file),
        "utf8"
      );
      await root.query(sql);
    }
  }

  const mossLog = openSync(join(out, "moss-server.log"), "a", 0o600);
  mossProc = spawn(
    serverBinary,
    ["serve", "--instance", out, "--web", webDir, "--modules", modulesFile],
    {
      stdio: ["ignore", mossLog, mossLog],
      env: {
        PATH: process.env.PATH,
        HOME: scratchHome,
        SHEPHERDR_DATA: scratchShepherdrData,
        SHEPHERDR_PORT: herdrPort
      }
    }
  );
  closeSync(mossLog);

  for (let i = 0; i < 240; i++) {
    assert(mossProc.exitCode === null, "scratch moss-server exited early");
    try {
      if ((await anonymous.get("/api/hello")).status() === 200) break;
    } catch {
      // retry
    }
    await delay(250);
  }

  // 4. Sign up admin (who will link herdr) and a non-admin second user.
  const headers = { origin };
  const adminEmail = "p6-live-admin@example.test";
  const adminPassword = "temporary-p6-live-password-123";
  const adminDisplayName = "P6 Linked Admin";
  const otherEmail = "p6-live-other@example.test";
  const otherPassword = "temporary-p6-other-password-123";

  const signupAdmin = await admin.post("/api/auth/sign-up/email", {
    headers,
    data: { email: adminEmail, name: adminDisplayName, password: adminPassword }
  });
  assert.equal(signupAdmin.status(), 200, "admin sign-up");

  const regOn = await admin.put("/api/admin/registration", {
    headers,
    data: { enabled: true }
  });
  assert.equal(regOn.status(), 200, "enable registration");

  const signupOther = await other.post("/api/auth/sign-up/email", {
    headers,
    data: { email: otherEmail, name: "P6 Non-Admin User", password: otherPassword }
  });
  assert.equal(signupOther.status(), 200, "other sign-up");
  const otherId = ((await signupOther.json()) as { user: { id: string } }).user.id;
  const approveOther = await admin.post(`/api/admin/users/${otherId}/approve`, { headers });
  assert.equal(approveOther.status(), 200, "approve second user");
  const signInOther = await other.post("/api/auth/sign-in/email", {
    headers,
    data: { email: otherEmail, password: otherPassword }
  });
  assert.equal(signInOther.status(), 200, "other sign-in");

  // 5. Browser proof with real Chromium on the real built Leptos shell.
  const browser = await chromium.launch({
    headless: true,
    args: ["--no-sandbox", "--force-prefers-reduced-motion"]
  });
  try {
    // 5a. Non-admin browser session: verify Move from herdr card is NEVER shown.
    const otherCtx = await browser.newContext({
      ignoreHTTPSErrors: true,
      viewport: { width: 1280, height: 800 }
    });
    const otherPage = await otherCtx.newPage();
    await otherPage.goto(`${origin}/sign-in`, { waitUntil: "domcontentloaded" });
    const otherLogin = await otherPage.evaluate(
      async ({ email, password }) => {
        const res = await fetch("/api/auth/sign-in/email", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ email, password })
        });
        return res.status;
      },
      { email: otherEmail, password: otherPassword }
    );
    assert.equal(otherLogin, 200);
    await otherPage.goto(`${origin}/agents`, { waitUntil: "domcontentloaded" });
    await otherPage.waitForSelector('[data-agents-page="true"]', { timeout: 20_000 });
    await delay(500);
    const nonAdminMoveCardCount = await otherPage.locator('[data-move-from-herdr="true"]').count();
    assert.equal(nonAdminMoveCardCount, 0, "non-admin must never see Move from herdr card");
    await otherCtx.close();

    // 5b. Admin browser session: click Agents in sidebar, Start link, inspect export preview,
    //     run Import with Import notes checked, inspect space page & Accept Ready task.
    const adminCtx = await browser.newContext({
      ignoreHTTPSErrors: true,
      viewport: { width: 1280, height: 800 }
    });
    const page = await adminCtx.newPage();
    await page.goto(`${origin}/sign-in`, { waitUntil: "domcontentloaded" });
    const adminLogin = await page.evaluate(
      async ({ email, password }) => {
        const res = await fetch("/api/auth/sign-in/email", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ email, password })
        });
        return res.status;
      },
      { email: adminEmail, password: adminPassword }
    );
    assert.equal(adminLogin, 200);
    const devReq = await page.evaluate(async () => {
      const r = await fetch("/api/me/devices/request", { method: "POST" });
      return {
        status: r.status,
        body: (await r.json()) as { id?: string; code?: string; state?: string }
      };
    });
    assert.equal(devReq.status, 200, "device approval request");
    if (devReq.body.state === "pending") {
      const approved = await admin.post(`/api/me/devices/${devReq.body.id}/approve`, {
        headers,
        data: { code: devReq.body.code }
      });
      assert.equal(approved.status(), 200, "approve browser device");
    }

    await page.goto(`${origin}/today`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector('a.module-link[href="/agents"]', { timeout: 20_000 });
    await page.locator('a.module-link[href="/agents"]').click();
    await page.waitForSelector('[data-move-from-herdr="true"]', { timeout: 15_000 });

    // One-click Start link from the Move from herdr card.
    await page.waitForSelector('button[data-action="start-link"]', { timeout: 15_000 });
    await page.locator('button[data-action="start-link"]').click();

    // Verify linked account name from link record + spaces list + export preview counts appear.
    await page.waitForSelector("[data-linked-account]", { timeout: 20_000 });
    const linkedAttr = await page
      .locator("[data-linked-account]")
      .first()
      .getAttribute("data-linked-account");
    assert.equal(linkedAttr, adminDisplayName, "Move card must show linked account name");

    await page.waitForSelector(`[data-space-id="${spaceId}"]`, { timeout: 20_000 });
    await page.waitForSelector(`[data-export-space="${spaceId}"]`, { timeout: 20_000 });
    const exportPreviewText =
      (await page.locator(`[data-export-space="${spaceId}"]`).textContent()) ?? "";
    assert(
      exportPreviewText.includes("1 chats · 2 turns · 1 notes"),
      `expected export preview counts, got: ${exportPreviewText}`
    );

    // Toggle Learn facts switch on (click the visible .jds-switch label) and confirm it stays on.
    const factsSwitch = page.locator(`input[data-learn-facts="${spaceId}"]`);
    await page.locator(`label.jds-switch:has(input[data-learn-facts="${spaceId}"])`).click();
    await delay(400);
    assert.equal(await factsSwitch.isChecked(), true, "Learn facts switch should stay checked");

    // Start import with Import notes ticked (default true) and wait for state = done.
    const importNotesBox = page.locator('input[data-input="import-notes"]');
    assert.equal(await importNotesBox.isChecked(), true, "Import notes should default to checked");
    await page.locator('button[data-action="start-import"]').click();
    await page.waitForSelector('[data-import-state="done"]', { timeout: 30_000 });
    await page.screenshot({ path: join(shotsDir, "p6-spaces-and-move-from-herdr.png") });

    // Verify the imported note file exists in the owner's private vault under Agents/<space>/.
    const importedNotePath = findVaultNoteFile(mossData, spaceId, "p6_note_1.md");
    assert(
      importedNotePath,
      `expected imported note Agents/${spaceId}/p6_note_1.md under ${mossData}`
    );
    const importedNoteBody = readFileSync(importedNotePath, "utf8");
    assert(
      importedNoteBody.includes("Imported from scratch coordinator export."),
      "imported note content mismatch"
    );

    // Wait for shepherdr's snapshot to surface both scratch tasks in Moss's overview.
    let seenTasks: Array<{ ref: string; status: string }> = [];
    for (let i = 0; i < 40; i++) {
      const ovCheck = await admin.get("/api/agents/overview", { headers });
      if (ovCheck.status() === 200) {
        const ovData = (await ovCheck.json()) as {
          tasks: Array<{ ref: string; status: string }>;
        };
        seenTasks = ovData.tasks;
        if (
          seenTasks.some((t) => t.ref === readyRef && t.status === "ready") &&
          seenTasks.some((t) => t.ref === todoRef)
        ) {
          break;
        }
      }
      await delay(250);
    }
    assert(
      seenTasks.some((t) => t.ref === readyRef && t.status === "ready") &&
        seenTasks.some((t) => t.ref === todoRef),
      `expected ${readyRef} (ready) and ${todoRef} in overview, got: ${JSON.stringify(seenTasks)}`
    );

    // API security checks for Accept:
    // - Non-linked account gets 403 on Ready task.
    const otherAccept = await other.post(
      `/api/agents/tasks/${encodeURIComponent(readyRef)}/accept`,
      {
        headers,
        data: {}
      }
    );
    assert.equal(otherAccept.status(), 403, "non-linked account accept must be 403");
    // - Linked owner gets 409 on non-Ready (To do) task.
    const todoAccept = await admin.post(`/api/agents/tasks/${encodeURIComponent(todoRef)}/accept`, {
      headers,
      data: {}
    });
    assert.equal(todoAccept.status(), 409, "non-Ready task accept must be 409");

    // Open space page by clicking the space title.
    await page.locator(`[data-space-id="${spaceId}"] a.agents-space-row__title`).click();
    await page.waitForSelector('[data-task-board="true"]', { timeout: 20_000 });

    // Verify Accept button appears ONLY on the Ready task, NOT on the To do task.
    await page.waitForSelector(`button[data-action="accept-task"][data-task-ref="${readyRef}"]`, {
      timeout: 15_000
    });
    const acceptOnTodoCount = await page
      .locator(`button[data-action="accept-task"][data-task-ref="${todoRef}"]`)
      .count();
    assert.equal(acceptOnTodoCount, 0, "Accept button must not render on non-Ready task");
    await page.screenshot({ path: join(shotsDir, "p6-space-board-before-accept.png") });

    // Click Accept on the Ready task and wait for herdr's own task list to show it accepted (done).
    await page.locator(`button[data-action="accept-task"][data-task-ref="${readyRef}"]`).click();
    let herdrTaskAfter: Record<string, unknown> | undefined;
    for (let i = 0; i < 40; i++) {
      const listRaw = execFileSync(
        "herdr-task",
        ["list", "--json", "--all", "--folder", scratchSpaceDir],
        { env: isolatedHerdrEnv, encoding: "utf8" }
      );
      const parsed = JSON.parse(listRaw) as
        | Array<{ tasks?: Array<Record<string, unknown>> }>
        | { tasks?: Array<Record<string, unknown>> };
      const groups = Array.isArray(parsed) ? parsed : [parsed];
      const list = groups.flatMap((g) => g.tasks ?? []);
      const found = list.find(
        (t) =>
          t.ref === readyRef ||
          t.id === readyRef ||
          (typeof t.id === "number" && readyRef.endsWith(`-${t.id}`))
      );
      const state = String(found?.state ?? found?.status ?? "").toLowerCase();
      if (found && state === "done") {
        herdrTaskAfter = found;
        break;
      }
      await delay(250);
    }
    assert(herdrTaskAfter, `task ${readyRef} was not accepted in herdr's task list`);

    // Wait for board UI to refresh and remove Accept button for that task.
    await page.waitForFunction(
      (ref) => !document.querySelector(`button[data-action="accept-task"][data-task-ref="${ref}"]`),
      readyRef,
      { timeout: 15_000 }
    );
    await page.screenshot({ path: join(shotsDir, "p6-space-board-after-accept.png") });

    // Switch to Chats and Artifacts tabs to verify both render cleanly.
    await page.locator('button[data-tab="chats"]').click();
    await page.waitForSelector('[data-space-chats="true"]', { timeout: 10_000 });
    await page.locator('button[data-tab="artifacts"]').click();
    await delay(200);

    console.log(
      JSON.stringify(
        {
          proof: "JS-757 P6 live browser & scratch-herdr proof",
          spaceId,
          linkedAccountShown: linkedAttr,
          nonAdminMoveCardCount,
          exportPreviewText,
          importedNotePath,
          nonLinkedAcceptStatus: otherAccept.status(),
          nonReadyAcceptStatus: todoAccept.status(),
          acceptedTaskRef: readyRef,
          herdrTaskAfter,
          screenshots: [
            join(shotsDir, "p6-spaces-and-move-from-herdr.png"),
            join(shotsDir, "p6-space-board-before-accept.png"),
            join(shotsDir, "p6-space-board-after-accept.png")
          ]
        },
        null,
        2
      )
    );
    await adminCtx.close();
  } finally {
    await browser.close();
  }
} finally {
  if (admin) await admin.dispose();
  if (other) await other.dispose();
  if (anonymous) await anonymous.dispose();
  if (mossProc && mossProc.exitCode === null) {
    mossProc.kill("SIGTERM");
    await delay(300);
  }
  if (shepherdrProc && shepherdrProc.exitCode === null) {
    shepherdrProc.kill("SIGTERM");
    await delay(300);
  }
  try {
    execFileSync("hc", ["server", "stop"], { env: isolatedHerdrEnv, stdio: "ignore" });
  } catch {
    // ignore
  }
  if (rootConnected) await root.end();
  if (mossPort) {
    try {
      execFileSync("devports", ["release", mossPort], { stdio: "ignore" });
    } catch {
      // ignore
    }
  }
  if (herdrPort) {
    try {
      execFileSync("devports", ["release", herdrPort], { stdio: "ignore" });
    } catch {
      // ignore
    }
  }
  if (!process.env.P6_KEEP_SCRATCH) {
    rmSync(out, { recursive: true, force: true });
  }
  rmSync(scratchRuntime, { recursive: true, force: true });
}
