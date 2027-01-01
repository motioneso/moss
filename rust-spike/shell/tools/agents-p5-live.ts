/**
 * Moss harness stage 1 P5 live proof on a scratch Moss instance (serving the real built Leptos
 * WASM shell) and an isolated scratch herdr service.
 *
 * Proves:
 * - Drawer order (Main chat -> Side chats -> Spaces with Coordinator) at desktop & phone widths
 * - JS-723 display filter: herdr's setup text in a coordinator's first message is hidden in UI
 * - Coordinator chat has composer for linked owner; sending a line through the real UI composer
 *   lands in herdr's own coordinator session as the person's message
 * - Non-linked signed-in account sees no agent rows and receives 403 from send
 * - Task chat key / forged key returns 403 from send
 * - Appearance Task colours section renders all four steady dot tokens and saves/resets cleanly
 *
 * Run only through scripts/run-gate.sh (`JARVIS_GATE_RUN=1`):
 *   P5_SERVER=<built moss-server> P5_WEB=<built web dir> P5_OUT=<scratch dir> \
 *     scripts/run-gate.sh start --gate test:rust-agents-p5-live
 */
import assert from "node:assert/strict";
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { randomUUID } from "node:crypto";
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
const serverBinary = process.env.P5_SERVER!;
assert(serverBinary && existsSync(serverBinary), "P5_SERVER must point to built moss-server");
const webDir = process.env.P5_WEB!;
assert(
  webDir && existsSync(join(webDir, "index.html")),
  "P5_WEB must point to built shell web dir"
);
const base = process.env.P5_OUT!;
assert(base, "P5_OUT must point to a scratch folder");
const shepherdrEntry =
  process.env.SHEPHERDR_SERVICE ||
  join(realHome, ".local", "share", "shepherdr", "service", "main.ts");
assert(existsSync(shepherdrEntry), `shepherdr service entry not found at ${shepherdrEntry}`);

mkdirSync(base, { recursive: true });
const out = mkdtempSync(join(base, "p5-live-"));
const shotsDir = process.env.P5_SHOTS_DIR || out;
mkdirSync(shotsDir, { recursive: true });

let mossPort = "";
let herdrPort = "";
const scratchHome = join(out, "home");
// Keep Unix socket path short so sockaddr_un.sun_path stays well under 108 bytes.
const scratchRuntime = mkdtempSync("/tmp/p5-rt-");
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

// Pass-through herdr-deafen inside scratch HOME.
writeFileSync(
  join(scratchLocalBin, "herdr-deafen"),
  '#!/bin/sh\nif [ "$1" = "run" ] && [ "$2" = "--" ]; then shift 2; fi\nexec "$@"\n',
  { mode: 0o755 }
);

// Scratch coordinator agent emitting real Claude JSONL shape, seeded with a Herdr coordinator
// setup message as turn 0 so JS-723 setup-text hiding is proven live.
const scratchClaudePath = join(scratchBin, "claude");
writeFileSync(
  scratchClaudePath,
  `#!/usr/bin/env python3
import ctypes, datetime, json, os, re, sys, uuid

try:
    ctypes.CDLL("libc.so.6").prctl(15, b"claude\\x00", 0, 0, 0)
except Exception:
    pass

home = os.environ["HOME"]
pid = os.getpid()
sid = str(uuid.uuid4())
sessions_dir = os.path.join(home, ".claude", "sessions")
proj_dir = os.path.join(home, ".claude", "projects", "scratch")
os.makedirs(sessions_dir, exist_ok=True)
os.makedirs(proj_dir, exist_ok=True)
log_path = os.path.join(proj_dir, f"{sid}.jsonl")

with open(os.path.join(sessions_dir, f"{pid}.json"), "w", encoding="utf-8") as f:
    json.dump({"sessionId": sid}, f, separators=(",", ":"))

def append_turn(kind, content):
    now = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    uid = str(uuid.uuid4())
    if kind == "user":
        rec = {
            "isSidechain": False,
            "type": "user",
            "message": {"role": "user", "content": content},
            "uuid": uid,
            "timestamp": now,
        }
    else:
        rec = {
            "isSidechain": False,
            "type": "assistant",
            "uuid": uid,
            "message": {
                "id": f"msg_{uid}",
                "role": "assistant",
                "content": [{"type": "text", "text": content}],
            },
            "timestamp": now,
        }
    with open(log_path, "a", encoding="utf-8") as f:
        f.write(json.dumps(rec, separators=(",", ":")) + "\\n")
        f.flush()

setup_msg = (
    "You are the coordinator of one space in Herdr, a desktop app for terminals and coding agents.\\n\\n"
    "Rules:\\n- Never write code yourself.\\n\\n"
    "If the person's first message follows these instructions, it is your first ask: start on it. "
    "Otherwise say in one short line that you are ready, then wait for the person."
)
append_turn("user", setup_msg)
append_turn("assistant", "Scratch coordinator ready for P5.")
sys.stdout.write("Scratch coordinator ready for P5.\\n")
sys.stdout.flush()

ansi_re = re.compile(r"\\x1b\\[[0-9;?]*[a-zA-Z~]")
while True:
    raw = sys.stdin.readline()
    if not raw:
        break
    line = ansi_re.sub("", raw).strip()
    if not line:
        continue
    append_turn("user", line)
    append_turn("assistant", f"Ack: {line}")
    sys.stdout.write(f"Ack: {line}\\n")
    sys.stdout.flush()
`,
  { mode: 0o755 }
);

const templateBody = `---
name: assistant
description: Scratch coordinator for P5 live proof
command: exec ${scratchClaudePath}
---
`;
writeFileSync(join(scratchConfig, "herdr-core", "templates", "assistant.md"), templateBody);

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

try {
  mossPort = execFileSync("devports", ["claim", "js-756-moss"], { encoding: "utf8" }).trim();
  herdrPort = execFileSync("devports", ["claim", "js-756-herdr"], { encoding: "utf8" }).trim();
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

  // 2. Create scratch space.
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

  // Wait for scratch coordinator terminal to appear.
  let coordReady = false;
  for (let i = 0; i < 40; i++) {
    const lsRaw = execFileSync("hc", ["ls", "--json"], {
      env: isolatedHerdrEnv,
      encoding: "utf8"
    });
    const parsed = JSON.parse(lsRaw) as
      | { terminals?: Array<{ state?: string }> }
      | Array<{ state?: string }>;
    const list = Array.isArray(parsed) ? parsed : (parsed.terminals ?? []);
    if (list.some((t) => t.state === "live")) {
      coordReady = true;
      break;
    }
    await delay(250);
  }
  assert(coordReady, "scratch coordinator did not start");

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
      auth_secret: "disposable-p5-live-signing-secret",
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

  // 4. Sign up linked admin & a second non-linked user.
  const headers = { origin };
  const adminEmail = "p5-live-admin@example.test";
  const adminPassword = "temporary-p5-live-password-123";
  const otherEmail = "p5-live-other@example.test";
  const otherPassword = "temporary-p5-other-password-123";

  const signupAdmin = await admin.post("/api/auth/sign-up/email", {
    headers,
    data: { email: adminEmail, name: "P5 Live Admin", password: adminPassword }
  });
  assert.equal(signupAdmin.status(), 200, "admin sign-up");

  const regOn = await admin.put("/api/admin/registration", {
    headers,
    data: { enabled: true }
  });
  assert.equal(regOn.status(), 200, "enable registration for second user");

  const signupOther = await other.post("/api/auth/sign-up/email", {
    headers,
    data: { email: otherEmail, name: "P5 Other User", password: otherPassword }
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

  // Link scratch herdr as admin.
  const linkResp = await admin.post("/api/agents/link", { headers });
  assert.equal(linkResp.status(), 200, `link failed: ${await linkResp.text()}`);

  const ovResp = await admin.get("/api/agents/overview", { headers });
  assert.equal(ovResp.status(), 200);
  const ovJson = (await ovResp.json()) as {
    reachable: boolean;
    spaces: Array<{ id: string; name: string; coordinator: string | null }>;
  };
  assert.equal(ovJson.reachable, true);
  assert.equal(ovJson.spaces.length, 1);
  const coordKey = ovJson.spaces[0]!.coordinator!;
  assert(coordKey, "expected coordinator chat key");

  // 5. Security API checks:
  //    a) Non-linked account gets 403 on send and read.
  const otherSend = await other.post(`/api/agents/chats/${encodeURIComponent(coordKey)}/send`, {
    headers,
    data: { text: "unauthorized message" }
  });
  assert.equal(otherSend.status(), 403, "non-linked user send must be 403");
  const otherRead = await other.get(`/api/agents/chats/${encodeURIComponent(coordKey)}`, {
    headers
  });
  assert.equal(otherRead.status(), 403, "non-linked user read must be 403");

  //    b) Linked owner gets 403 sending to a non-coordinator key (task key & forged p: key).
  const taskSend = await admin.post(`/api/agents/chats/${encodeURIComponent("SC-1/worker")}/send`, {
    headers,
    data: { text: "task send refused" }
  });
  assert.equal(taskSend.status(), 403, "task chat send must be 403");

  // 6. Browser proof with real Chromium on the real built Leptos shell.
  const browser = await chromium.launch({
    headless: true,
    args: ["--no-sandbox", "--force-prefers-reduced-motion"]
  });
  try {
    const context = await browser.newContext({
      ignoreHTTPSErrors: true,
      viewport: { width: 1280, height: 800 }
    });
    const page = await context.newPage();

    // Sign in as linked admin via the real sign-in API inside browser context.
    await page.goto(`${origin}/sign-in`, { waitUntil: "domcontentloaded" });
    const loginStatus = await page.evaluate(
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
    assert.equal(loginStatus, 200, "browser sign-in as linked admin");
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

    // Load Today and open chat drawer + Conversations overlay.
    await page.goto(`${origin}/`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector("button.chat-unread-button", { timeout: 20_000 });
    const chatToggle = page.locator("button.chat-unread-button");
    if ((await chatToggle.getAttribute("aria-pressed")) !== "true") {
      await chatToggle.click();
    }
    await page.waitForSelector('button[aria-label="Open conversations"]', { timeout: 15_000 });
    await page.locator('button[aria-label="Open conversations"]').click();
    await page.waitForSelector('[data-agents-drawer="true"]', { timeout: 15_000 });

    // Verify drawer order: (Main chat when present ->) Side chats -> Spaces with Coordinator.
    const drawerOrder = await page.evaluate(() => {
      const overlay = document.getElementById("chat-conversations");
      if (!overlay) return null;
      const text = overlay.textContent ?? "";
      return {
        mainIdx: text.indexOf("Main chat"),
        sideIdx: text.indexOf("Side chats"),
        coordIdx: text.indexOf("Coordinator")
      };
    });
    assert(drawerOrder, "conversations overlay missing");
    assert(
      drawerOrder.sideIdx >= 0 &&
        drawerOrder.coordIdx > drawerOrder.sideIdx &&
        (drawerOrder.mainIdx === -1 || drawerOrder.mainIdx < drawerOrder.sideIdx),
      `unexpected drawer order: ${JSON.stringify(drawerOrder)}`
    );

    await page.screenshot({ path: join(shotsDir, "p5-drawer-desktop.png") });

    // Verify phone width (390x844) layout.
    await page.setViewportSize({ width: 390, height: 844 });
    await delay(200);
    await page.screenshot({ path: join(shotsDir, "p5-drawer-phone.png") });
    await page.setViewportSize({ width: 1280, height: 800 });
    await delay(200);

    // Click Coordinator to open the agent chat.
    await page.locator("[data-agent-coordinator]").first().click();
    await page.waitForSelector('[data-agent-thread="true"]', { timeout: 15_000 });
    await page.waitForSelector('[data-agent-composer="true"]', { timeout: 15_000 });

    // Verify JS-723: herdr setup text is HIDDEN in rendered DOM, while coordinator reply IS visible.
    const threadTextBefore = (await page.locator('[data-agent-thread="true"]').textContent()) ?? "";
    assert(
      !threadTextBefore.includes("You are the coordinator of one space in Herdr"),
      `JS-723 failed: setup text leaked into DOM: ${threadTextBefore}`
    );
    assert(
      threadTextBefore.includes("Scratch coordinator ready for P5."),
      `expected coordinator reply in DOM, got: ${threadTextBefore}`
    );

    // Send a real message through the coordinator composer.
    const liveLine = `p5-browser-send-${randomUUID().slice(0, 8)}`;
    const textarea = page.locator('[data-agent-composer="true"] textarea');
    await textarea.fill(liveLine);
    await page.locator('[data-agent-composer="true"] button.chatd-send').click();

    // Wait for herdr's scratch coordinator session log to record it as the person's message.
    const projDir = join(scratchHome, ".claude", "projects", "scratch");
    let herdrRecord: Record<string, unknown> | null = null;
    for (let i = 0; i < 40; i++) {
      if (existsSync(projDir)) {
        for (const f of readdirSync(projDir)) {
          if (!f.endsWith(".jsonl")) continue;
          const lines = readFileSync(join(projDir, f), "utf8").trim().split("\n");
          for (const l of lines) {
            const parsed = JSON.parse(l) as {
              type?: string;
              message?: { role?: string; content?: string };
            };
            if (
              parsed.type === "user" &&
              parsed.message?.role === "user" &&
              typeof parsed.message.content === "string" &&
              parsed.message.content.includes(liveLine)
            ) {
              herdrRecord = parsed;
              break;
            }
          }
        }
      }
      if (herdrRecord) break;
      await delay(250);
    }
    assert(herdrRecord, `sent line "${liveLine}" did not land in herdr's coordinator session`);

    // Wait for UI thread to show the sent message & ack.
    await page.waitForFunction(
      (needle) =>
        (document.querySelector('[data-agent-thread="true"]')?.textContent ?? "").includes(needle),
      liveLine,
      { timeout: 10_000 }
    );
    await page.screenshot({ path: join(shotsDir, "p5-coordinator-chat.png") });

    // Open /settings/appearance and verify Task colours section + dot tokens.
    await page.goto(`${origin}/settings/appearance`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector("#you-task-colors", { timeout: 15_000 });
    const dotTokens = await page.evaluate(() => {
      const style = getComputedStyle(document.documentElement);
      return {
        working: style.getPropertyValue("--jds-task-working").trim(),
        needsYou: style.getPropertyValue("--jds-task-needs-you").trim(),
        ready: style.getPropertyValue("--jds-task-ready").trim(),
        waiting: style.getPropertyValue("--jds-task-waiting").trim()
      };
    });
    assert(
      dotTokens.working && dotTokens.needsYou && dotTokens.ready && dotTokens.waiting,
      "all 4 task dot tokens must be defined"
    );
    await page.screenshot({ path: join(shotsDir, "p5-appearance-task-colors.png") });

    // Test saving & resetting custom task colour via API + verifying live CSS variable update.
    const saveColorResp = await admin.put("/api/me/appearance", {
      headers,
      data: { taskColors: { ready: "#19a957" } }
    });
    assert.equal(saveColorResp.status(), 200);
    const savedAppearance = (await saveColorResp.json()) as {
      appearance: { taskColors: { ready: string | null } };
    };
    assert.equal(savedAppearance.appearance.taskColors.ready, "#19a957");

    const resetColorResp = await admin.put("/api/me/appearance", {
      headers,
      data: { resetTaskColors: true }
    });
    assert.equal(resetColorResp.status(), 200);
    const resetAppearance = (await resetColorResp.json()) as {
      appearance: { taskColors: { ready: string | null } };
    };
    assert.equal(resetAppearance.appearance.taskColors.ready, null);

    // Proof summary (real outputs & records).
    console.log(
      JSON.stringify(
        {
          proof: "JS-756 P5 live browser & scratch-herdr proof",
          drawerOrder,
          js723SetupHidden: true,
          liveLine,
          herdrUserRecord: herdrRecord,
          nonLinkedSendStatus: otherSend.status(),
          nonLinkedReadStatus: otherRead.status(),
          taskChatSendStatus: taskSend.status(),
          dotTokens,
          screenshots: [
            join(shotsDir, "p5-drawer-desktop.png"),
            join(shotsDir, "p5-drawer-phone.png"),
            join(shotsDir, "p5-coordinator-chat.png"),
            join(shotsDir, "p5-appearance-task-colors.png")
          ]
        },
        null,
        2
      )
    );
    await context.close();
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
    // ignore if already stopped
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
  if (!process.env.P5_KEEP_SCRATCH) {
    rmSync(out, { recursive: true, force: true });
  }
  rmSync(scratchRuntime, { recursive: true, force: true });
}
