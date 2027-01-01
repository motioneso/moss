/**
 * Live proof for the agent event stream on a scratch Moss server (real built web shell), an
 * isolated scratch herdr service and a real browser.
 *
 * Proves a reply typed into herdr reaches the open chat without a page reload, and that the
 * chat recovers after the Moss server and then the herdr service restart.
 *
 * Run only through scripts/run-gate.sh (`JARVIS_GATE_RUN=1`):
 *   EV_SERVER=<built moss-server> EV_WEB=<built web dir> EV_OUT=<scratch dir> \
 *     EV_SHOTS_DIR=<dir> scripts/run-gate.sh start --gate test:rust-agents-events-live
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
const serverBinary = process.env.EV_SERVER!;
assert(serverBinary && existsSync(serverBinary), "EV_SERVER must point to built moss-server");
const webDir = process.env.EV_WEB!;
assert(
  webDir && existsSync(join(webDir, "index.html")),
  "EV_WEB must point to built shell web dir"
);
const base = process.env.EV_OUT!;
assert(base, "EV_OUT must point to a scratch folder");
const shepherdrEntry =
  process.env.SHEPHERDR_SERVICE ||
  join(realHome, ".local", "share", "shepherdr", "service", "main.ts");
assert(existsSync(shepherdrEntry), `shepherdr service entry not found at ${shepherdrEntry}`);

mkdirSync(base, { recursive: true });
const out = mkdtempSync(join(base, "events-live-"));
const shotsDir = process.env.EV_SHOTS_DIR || out;
mkdirSync(shotsDir, { recursive: true });

let mossPort = "";
let herdrPort = "";
const scratchHome = join(out, "home");
// Keep Unix socket path short so sockaddr_un.sun_path stays well under 108 bytes.
const scratchRuntime = mkdtempSync("/tmp/ev-rt-");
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
import ctypes, datetime, json, os, re, sys, time, uuid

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
    now = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%fZ")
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
append_turn("assistant", "Scratch coordinator ready.")
sys.stdout.write("Scratch coordinator ready.\\n")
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
    if line.startswith("slow-"):
        # OSC 7501 is how a program tells herdr that it is busy, so the last reply is unfinished.
        sys.stdout.write("\\x1b]7501;state=working\\x07")
        sys.stdout.flush()
        time.sleep(1)
        append_turn("assistant", f"Partial {line} api_key=PLANTED-805-NOT-REAL and more to come")
        sys.stdout.write("Thinking\\n")
        sys.stdout.flush()
        time.sleep(8)
        append_turn("assistant", f"Ack: {line} [written {int(time.time() * 1000)}]")
        sys.stdout.write("\\x1b]7501;state=idle\\x07")
        sys.stdout.flush()
        continue
    append_turn("assistant", f"Ack: {line} [written {int(time.time() * 1000)}]")
    sys.stdout.write(f"Ack: {line}\\n")
    sys.stdout.flush()
`,
  { mode: 0o755 }
);

const templateBody = `---
name: assistant
description: Scratch coordinator for the stream live proof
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
  mossPort = execFileSync("devports", ["claim", "js-805-moss"], { encoding: "utf8" }).trim();
  herdrPort = execFileSync("devports", ["claim", "js-805-herdr"], { encoding: "utf8" }).trim();
  isolatedHerdrEnv.SHEPHERDR_PORT = herdrPort;
  const origin = `https://localhost:${mossPort}`;
  admin = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
  other = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
  anonymous = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });

  // 1. Start isolated scratch herdr-core + shepherdr.
  execFileSync("hc", ["server", "start"], { env: isolatedHerdrEnv, stdio: "ignore" });
  const startShepherdr = (): void => {
    const shepLog = openSync(join(out, "shepherdr.log"), "a", 0o600);
    shepherdrProc = spawn("bun", [shepherdrEntry], {
      env: isolatedHerdrEnv,
      stdio: ["ignore", shepLog, shepLog]
    });
    closeSync(shepLog);
  };
  startShepherdr();

  const tokenFile = join(scratchShepherdrData, "token");
  let token = "";
  for (let i = 0; i < 80; i++) {
    assert(shepherdrProc!.exitCode === null, "scratch shepherdr exited early");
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
      auth_secret: "disposable-events-live-signing-secret",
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

  const startMoss = async (): Promise<void> => {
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
  };
  await startMoss();

  // 4. Sign up linked admin & a second non-linked user.
  const headers = { origin };
  const adminEmail = "events-live-admin@example.test";
  const adminPassword = "temporary-events-live-password-123";
  const otherEmail = "events-live-other@example.test";
  const otherPassword = "temporary-p5-other-password-123";

  const signupAdmin = await admin.post("/api/auth/sign-up/email", {
    headers,
    data: { email: adminEmail, name: "Live Admin", password: adminPassword }
  });
  assert.equal(signupAdmin.status(), 200, "admin sign-up");

  const regOn = await admin.put("/api/admin/registration", {
    headers,
    data: { enabled: true }
  });
  assert.equal(regOn.status(), 200, "enable registration for second user");

  const signupOther = await other.post("/api/auth/sign-up/email", {
    headers,
    data: { email: otherEmail, name: "Other User", password: otherPassword }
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

  // 5. Browser proof with real Chromium on the real built shell.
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
    const calls: Array<{ at: number; path: string }> = [];
    page.on("request", (r) => {
      const url = new URL(r.url());
      if (url.pathname.startsWith("/api/agents/")) {
        calls.push({ at: Date.now(), path: url.pathname + url.search });
      }
    });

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
    assert.equal(loginStatus, 200, "browser sign-in");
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

    await page.goto(`${origin}/`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector("button.chat-unread-button", { timeout: 20_000 });
    const chatToggle = page.locator("button.chat-unread-button");
    if ((await chatToggle.getAttribute("aria-pressed")) !== "true") await chatToggle.click();
    await page.locator('button[aria-label="Open conversations"]').click();
    await page.locator("[data-agent-coordinator]").first().click();
    await page.waitForSelector('[data-agent-thread="true"]', { timeout: 15_000 });

    let pageLoads = 0;
    page.on("framenavigated", (frame) => {
      if (frame === page.mainFrame()) pageLoads += 1;
    });

    // An unnamed terminal has no name in the JSON listing, so read its id from the table.
    const table = execFileSync("hc", ["ls", "--table"], {
      env: isolatedHerdrEnv,
      encoding: "utf8"
    });
    const terminal = /^\S\s+(t[0-9a-z]+)\s/m.exec(table)?.[1];
    assert(terminal, `no live scratch terminal in: ${table}`);

    // Typed straight into herdr, so nothing in the browser asks for the reply.
    const typeInHerdr = (text: string): void => {
      execFileSync("hc", ["send", terminal, text], { env: isolatedHerdrEnv, stdio: "ignore" });
    };
    const seenInThread = async (needle: string, timeout: number): Promise<number> => {
      const handle = await page.waitForFunction(
        (text) =>
          (document.querySelector('[data-agent-thread="true"]')?.textContent ?? "").includes(text)
            ? Date.now()
            : 0,
        needle,
        { polling: 25, timeout }
      );
      return (await handle.jsonValue()) as number;
    };
    const threadText = async (): Promise<string> =>
      (await page.locator('[data-agent-thread="true"]').textContent()) ?? "";
    const notice = page.locator(".chatd-agent-notice");
    const shot = (name: string) => page.screenshot({ path: join(shotsDir, name), fullPage: true });

    // A. A quiet stretch with no chat requests shows polling is off while the stream is up.
    await delay(4000);
    const quietFrom = Date.now();
    await delay(8000);
    const quietChatReads = calls.filter(
      (c) => c.at >= quietFrom && c.path.startsWith("/api/agents/chats/")
    ).length;

    const timings: number[] = [];
    for (let i = 0; i < 3; i++) {
      const mark = `live-${randomUUID().slice(0, 8)}`;
      typeInHerdr(mark);
      const seenAt = await seenInThread(`Ack: ${mark}`, 15_000);
      const written = Number(
        new RegExp(`Ack: ${mark} \\[written (\\d+)\\]`).exec(await threadText())![1]
      );
      timings.push(seenAt - written);
      await delay(2500);
    }
    await shot("events-live-reply.png");

    // A1. A reply still being written shows as it grows, with the planted key masked.
    const slow = `slow-${randomUUID().slice(0, 8)}`;
    typeInHerdr(slow);
    const bubble = page.locator('[data-agent-streaming="true"]');
    await bubble.getByText(`Partial ${slow}`).waitFor({ timeout: 8_000 });
    const partial = (await bubble.textContent()) ?? "";
    assert(partial.includes("[redacted]") && !partial.includes("PLANTED-805"), partial);
    await shot("events-live-unfinished.png");
    await seenInThread(`Ack: ${slow}`, 20_000);
    await bubble.waitFor({ state: "hidden", timeout: 10_000 });

    // A2. A hidden tab lets go of the stream and catches up when shown again. Headless
    // Chromium never hides a tab, so the page's own visibility flag is set by hand.
    // Passed as text because tsx rewrites nested functions in a way the browser cannot run.
    const setHidden = (hidden: boolean) =>
      page.evaluate(
        `Object.defineProperty(document, "hidden", { configurable: true, get: () => ${hidden} });
         document.dispatchEvent(new Event("visibilitychange"));`
      );
    await setHidden(true);
    const unseen = `unseen-${randomUUID().slice(0, 8)}`;
    typeInHerdr(unseen);
    await delay(4000);
    assert(!(await threadText()).includes(unseen), "a hidden tab must not be streaming");
    const shownAt = Date.now();
    await setHidden(false);
    const msFromShownToMissedReply = (await seenInThread(`Ack: ${unseen}`, 10_000)) - shownAt;

    // B. Stop the Moss server, type into herdr, start it again.
    // A scratch server cannot install the default add-ons, and the page then checks every 30
    // seconds and reloads if the check fails to connect. Stop the server just after a check.
    await page
      .waitForResponse((r) => r.url().endsWith("/api/modules/navigation"), { timeout: 35_000 })
      .catch(() => undefined);
    mossProc!.kill("SIGTERM");
    // Long enough for the page to lose the stream and start retrying.
    await delay(4000);
    const missed = `missed-${randomUUID().slice(0, 8)}`;
    typeInHerdr(missed);
    await delay(3000);
    assert(!(await threadText()).includes(missed), "nothing can arrive while the server is down");
    const restartedAt = Date.now();
    await startMoss();
    const recoveredAt = await seenInThread(`Ack: ${missed}`, 30_000);
    await shot("events-server-back.png");

    // C. Stop the herdr service. Messages stay on screen and the chat says so.
    // The keeper saves on a chat change, so one more reply also saves what arrived during B.
    const saved = `saved-${randomUUID().slice(0, 8)}`;
    typeInHerdr(saved);
    await seenInThread(`Ack: ${saved}`, 15_000);
    await delay(8000);
    shepherdrProc!.kill("SIGTERM");
    await notice.waitFor({ state: "visible", timeout: 30_000 });
    const stored = await threadText();
    assert(stored.includes(`Ack: ${missed}`) && stored.includes(`Ack: ${saved}`), stored);
    await shot("events-herdr-down.png");
    startShepherdr();
    await notice.waitFor({ state: "hidden", timeout: 45_000 });
    const after = `after-${randomUUID().slice(0, 8)}`;
    typeInHerdr(after);
    await seenInThread(`Ack: ${after}`, 20_000);
    await shot("events-herdr-back.png");

    const result = {
      quietSeconds: 8,
      quietChatReads,
      msFromHerdrToScreen: timings,
      msFromServerRestartToMissedReply: recoveredAt - restartedAt,
      unfinishedReplyShownMasked: true,
      storedMessagesShownWhileHerdrDown: true,
      msFromShownToMissedReply,
      pageLoads,
      streamRequests: calls.filter((c) => c.path.startsWith("/api/agents/events")).length
    };
    console.log("EVENTS_LIVE_RESULT " + JSON.stringify(result));
    assert.equal(quietChatReads, 0, "chat was polled while the stream was up");
    assert(Math.max(...timings) < 2000, `reply took ${timings.join(", ")} ms`);
    assert.equal(pageLoads, 0, "the page must not reload");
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
  if (!process.env.EV_KEEP_SCRATCH) {
    rmSync(out, { recursive: true, force: true });
  }
  rmSync(scratchRuntime, { recursive: true, force: true });
}
