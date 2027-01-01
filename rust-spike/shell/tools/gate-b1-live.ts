/**
 * Gate B1 live run: a real person's daily-work flow through the real built Moss screens on
 * desktop and phone, with an isolated scratch Herdr service and the Herdr window closed.
 *
 * A real Claude Haiku coordinator runs in the scratch service. The sign-in token arrives in
 * the gate environment (herdr-secret run MOSS_TEST_CLAUDE_TOKEN) and reaches the scratch
 * Claude through a named pipe; the scratch Herdr and Moss processes never hold it.
 *
 * Run through scripts/run-gate.sh:
 *   B1_SERVER=<moss-server> B1_WEB=<web dir> B1_OUT=<scratch> B1_SHOTS_DIR=<dir> \
 *     B1_PICTURE=<png> B1_BUILD_COMMIT=<sha> \
 *     herdr-secret run MOSS_TEST_CLAUDE_TOKEN -- \
 *     scripts/run-gate.sh start --gate test:rust-agents-gate-b1-live
 */
import assert from "node:assert/strict";
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { randomUUID } from "node:crypto";
import {
  chmodSync,
  closeSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync
} from "node:fs";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium, request, type Browser, type BrowserContextOptions } from "@playwright/test";
import pg from "pg";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use scripts/run-gate.sh");

const signIn = process.env.MOSS_TEST_CLAUDE_TOKEN ?? "";
delete process.env.MOSS_TEST_CLAUDE_TOKEN;
assert(signIn, "run through herdr-secret with MOSS_TEST_CLAUDE_TOKEN");

const realHome = process.env.HOME!;
const serverBinary = process.env.B1_SERVER!;
const webDir = process.env.B1_WEB!;
const base = process.env.B1_OUT!;
const shotsDir = process.env.B1_SHOTS_DIR || join(base, "shots");
const wrapperSrc = join(process.cwd(), "rust-spike/shell/tools/gate-b1-herdr-task-standin.py");
assert(serverBinary && existsSync(serverBinary), "B1_SERVER must point to built moss-server");
assert(webDir && existsSync(join(webDir, "index.html")), "B1_WEB must be built web dir");
assert(base, "B1_OUT must point to a scratch folder");
const picture = process.env.B1_PICTURE!;
assert(picture && existsSync(picture), "B1_PICTURE must point to a png");
const buildCommit = process.env.B1_BUILD_COMMIT!;
assert(buildCommit, "B1_BUILD_COMMIT must name the built commit");
mkdirSync(base, { recursive: true });
mkdirSync(shotsDir, { recursive: true });

const out = realpathSync(mkdtempSync(join(base, "gate-b1-")));
const scratchHome = join(out, "home");
const scratchRuntime = mkdtempSync("/tmp/b1-rt-");
const scratchState = join(out, "state");
const scratchConfig = join(scratchHome, ".config");
const scratchTmux = join(out, "tmux");
const scratchShepherdrData = join(out, "shepherdr");
const scratchBin = join(scratchHome, "bin");
const scratchLocalBin = join(scratchHome, ".local", "bin");
const scratchSpaceDir = join(scratchHome, "scratch-space");
const mossData = join(out, "moss-data");
const proofDir = join(out, "proof");
const callsFile = join(scratchHome, "herdr-app-calls.log");

for (const dir of [
  scratchHome,
  scratchState,
  scratchConfig,
  scratchTmux,
  scratchShepherdrData,
  scratchBin,
  scratchLocalBin,
  scratchSpaceDir,
  mossData,
  proofDir,
  join(scratchHome, ".claude"),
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
copyFileSync(wrapperSrc, join(scratchLocalBin, "herdr-task"));
chmodSync(join(scratchLocalBin, "herdr-task"), 0o755);
for (const name of ["herdr-artifact"]) {
  execFileSync("ln", ["-s", join(realHome, ".local", "bin", name), join(scratchLocalBin, name)]);
}
// A stand-in logs every herdr-app call. Only `check`, which draws a proof without any window,
// reaches the real program; anything that needs the window is refused.
writeFileSync(
  join(scratchLocalBin, "herdr-app"),
  `#!/bin/sh\necho "$(date +%s) $*" >> ${JSON.stringify(callsFile)}\n` +
    `[ "$1" = check ] && exec ${JSON.stringify(join(realHome, ".local", "bin", "herdr-app"))} "$@"\n` +
    `echo "herdr-app: no Herdr window" >&2\nexit 2\n`,
  { mode: 0o755 }
);

const askHook = join(realHome, ".config", "herdr-app", "mods", "chat", "ask-hook.sh");
const claudeBinary = join(realHome, ".local", "bin", "claude");
writeFileSync(
  join(scratchHome, ".claude", "settings.json"),
  JSON.stringify({
    permissions: {
      allow: [
        "Bash(sleep:*)",
        "Bash(sleep *)",
        "Bash(herdr-task:*)",
        "Bash(herdr-task *)",
        "Bash(herdr-artifact:*)",
        "Bash(herdr-artifact *)",
        "Bash(hc:*)",
        "Bash(hc *)"
      ],
      defaultMode: "default"
    },
    hooks: {
      PermissionRequest: [
        { hooks: [{ type: "command", command: `sh '${askHook}'`, timeout: 1800 }] }
      ]
    }
  })
);
writeFileSync(
  join(scratchHome, ".claude.json"),
  JSON.stringify({
    hasCompletedOnboarding: true,
    theme: "dark",
    projects: {
      [scratchSpaceDir]: { hasTrustDialogAccepted: true, hasCompletedProjectOnboarding: true }
    }
  })
);

const signInPipe = join(scratchRuntime, "sign-in");
execFileSync("mkfifo", ["-m", "600", signInPipe]);
writeFileSync(
  join(scratchBin, "claude"),
  `#!/bin/sh
TOKEN="$(cat '${signInPipe}')"
CLAUDE_CODE_OAUTH_TOKEN="$TOKEN"
export CLAUDE_CODE_OAUTH_TOKEN DISABLE_AUTOUPDATER=1
unset ANTHROPIC_API_KEY
exec '${claudeBinary}' "$@"
`,
  { mode: 0o755 }
);
writeFileSync(
  join(scratchConfig, "herdr-core", "templates", "assistant.md"),
  `---\nname: assistant\ndescription: Scratch coordinator for the Gate B1 live run\ncommand: exec ${scratchBin}/claude --model haiku --permission-mode default\n---\n`
);

// Proof recipe with one picture.
copyFileSync(picture, join(proofDir, "board.png"));
writeFileSync(
  join(proofDir, "recipe.json"),
  JSON.stringify({
    recipe: 1,
    blocks: [
      { type: "heading", text: "Gate B1 proof", level: 2 },
      {
        type: "text",
        md: "A scratch proof with a picture, opened from the board's **Proof** button."
      },
      { type: "image", src: "board.png", caption: "Scratch proof picture" }
    ]
  })
);

const isolatedHerdrEnv: NodeJS.ProcessEnv = {
  PATH: `${scratchBin}:${scratchLocalBin}:${realHome}/.local/bin:${process.env.PATH ?? ""}`,
  HOME: scratchHome,
  XDG_RUNTIME_DIR: scratchRuntime,
  XDG_STATE_HOME: scratchState,
  XDG_CONFIG_HOME: scratchConfig,
  TMUX_TMPDIR: scratchTmux,
  SHEPHERDR_DATA: scratchShepherdrData,
  SHEPHERDR_WEB: "off",
  SHEPHERDR_LAN: "off"
};

let mossPort = "";
let herdrPort = "";
let shepherdrProc: ChildProcess | undefined;
let mossProc: ChildProcess | undefined;
let pipeWriter: ChildProcess | undefined;
const urls = getMossDatabaseUrls();
const root = new pg.Client({ connectionString: urls.bootstrap });
let rootConnected = false;
let admin: Awaited<ReturnType<typeof request.newContext>> | undefined;

const hc = (...args: string[]): string =>
  execFileSync("hc", args, { env: isolatedHerdrEnv, encoding: "utf8" });

async function until<T>(what: string, ms: number, fn: () => T | Promise<T>): Promise<T> {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    const v = await fn();
    if (v) return v;
    await delay(250);
  }
  throw new Error(`timed out waiting for ${what}`);
}

function realWindowClosed(): { closed: boolean; exit: number; line: string } {
  try {
    execFileSync(join(realHome, ".local", "bin", "herdr-app"), ["status"], {
      env: { ...process.env, HOME: realHome },
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"]
    });
    return { closed: false, exit: 0, line: "herdr-app status exited 0" };
  } catch (e) {
    const err = e as { status?: number; stderr?: string };
    const line = (err.stderr ?? "").trim().split("\n").pop() ?? "";
    return {
      closed: err.status === 2 && line.includes("no Herdr window"),
      exit: err.status ?? -1,
      line
    };
  }
}

function taskState(ref: string): string {
  const r = execFileSync("herdr-task", ["list", "--json", "--folder", scratchSpaceDir], {
    env: isolatedHerdrEnv,
    encoding: "utf8"
  });
  const data = JSON.parse(r) as { tasks: Array<{ ref?: string; id?: number; state?: string }> };
  return data.tasks.find((t) => t.ref === ref)?.state ?? "";
}

function findArtifact(titlePart: string): { id: string; title: string } | undefined {
  const store = join(scratchHome, ".herdr", "artifacts");
  if (!existsSync(store)) return undefined;
  for (const f of readdirSync(store).filter((n) => n.endsWith(".json"))) {
    try {
      const data = JSON.parse(readFileSync(join(store, f), "utf8")) as
        | {
            artifacts?: Array<{ id: string; title: string }>;
          }
        | Array<{ id: string; title: string }>;
      const arts = Array.isArray(data) ? data : (data.artifacts ?? []);
      const hit = arts.find((a) => a.title.toLowerCase().includes(titlePart.toLowerCase()));
      if (hit) return hit;
    } catch {
      // ignore other files
    }
  }
  return undefined;
}

const scratch = {
  origin: "",
  spaceId: "",
  coordKey: "",
  ownerEmail: "gate-b1-owner@example.test",
  password: "temporary-gate-b1-live-password-123",
  headers: { origin: "" }
};

/** Prints the scratch terminals and coordinator chat so a failed run can be read. */
function dumpScratch() {
  try {
    const listed: unknown = JSON.parse(hc("ls", "--all", "--json"));
    console.error("TERMINALS", JSON.stringify(listed).slice(0, 2000));
  } catch (e) {
    console.error("dump failed", (e as Error).message);
  }
}

async function runFlow(
  browser: Browser,
  label: "desktop" | "phone",
  screen: BrowserContextOptions
) {
  const spaceId = scratch.spaceId;
  const coordKey = scratch.coordKey;
  const { origin, ownerEmail, password, headers } = scratch;
  const context = await browser.newContext({ ignoreHTTPSErrors: true, ...screen });
  const page = await context.newPage();
  const dialogs: string[] = [];
  page.on("dialog", (dialog) => {
    dialogs.push(dialog.message());
    void dialog.dismiss();
  });
  await page.goto(`${origin}/sign-in`, { waitUntil: "domcontentloaded" });
  const loginStatus = await page.evaluate(
    async ({ email, password }) =>
      (
        await fetch("/api/auth/sign-in/email", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ email, password })
        })
      ).status,
    { email: ownerEmail, password }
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
    const approved = await admin!.post(`/api/me/devices/${devReq.body.id}/approve`, {
      headers,
      data: { code: devReq.body.code }
    });
    assert.equal(approved.status(), 200, "approve browser device");
  }
  let pageLoads = 0;
  page.on("load", () => {
    pageLoads += 1;
  });

  const shot = (name: string, fullPage = false) =>
    page.screenshot({ path: join(shotsDir, `${label}-${name}`), fullPage });
  const nonce = randomUUID().slice(0, 8);
  const titleMarker = `B1 ${label} check ${nonce}`;
  const replyMarker = `B1-${nonce} ready`;
  const proofTitle = `Gate B1 proof ${nonce}`;
  const touchMarker = join(scratchSpaceDir, `b1-touch-${nonce}`);

  // Board and New task dialog.
  await page.goto(`${origin}/agents/space/${spaceId}`, { waitUntil: "domcontentloaded" });
  await page.waitForSelector('[data-task-board="true"]', { timeout: 30_000 });
  await page.locator('button[data-action="open-new-task"]').click();
  await page.locator('input[data-input="new-task-title"]').fill(titleMarker);
  await page
    .locator('textarea[data-input="new-task-brief"]')
    .fill(
      `Run the shell command \`sleep 2\`. Then publish my proof: run \`herdr-artifact publish --title "${proofTitle}" ${proofDir}\`. Then run \`herdr-task ready --summary "Proof published" --proof <ID>\`, replacing <ID> with the artifact id the publish command printed. Do nothing else.`
    );
  await page.locator('button[data-action="submit-new-task"]').click();
  const card = page.locator("article.agents-tcard", { hasText: titleMarker }).first();
  await card.waitFor({ timeout: 30_000 });
  const taskRef = (await card.getAttribute("data-task-ref"))!;
  assert(taskRef, "new task has no ref");
  await shot("00-board-new-task.png");
  const states: string[] = [taskState(taskRef)];

  // Message the coordinator from Moss chat; watch the reply arrive without a reload.
  await page.locator('button[data-action="open-coordinator-chat"]').click();
  await page.waitForSelector('[data-agent-thread="true"]', { timeout: 30_000 });
  const composer = page.locator('textarea[aria-label="Message the coordinator"]');
  // The marker is split in the prompt, so only a real reply can contain it whole.
  await composer.fill(
    `Please start task ${taskRef}: run \`herdr-task start ${taskRef} --now --model claude-haiku-5-5 --effort low\` in the space folder. After it starts, reply with one line made of B1-${nonce}, then one space, then the word ready.`
  );
  const loadsAtSend = pageLoads;
  let detectedAt = 0;
  let seenAt = 0;
  // Watch the screen and the service together, so the screen's time is not held back.
  const onScreen = page
    .waitForFunction(
      (needle) =>
        [...document.querySelectorAll('[data-agent-thread="true"] .chatd-msg')].some(
          (m) =>
            m.querySelector(".chatd-agent-origin")?.textContent === "Coordinator" &&
            (m.querySelector(".chatd-bubble")?.textContent ?? "").includes(needle)
        ),
      replyMarker,
      { timeout: 135_000, polling: 100 }
    )
    .then(() => {
      seenAt = Date.now();
    });
  await composer.press("Enter");
  await Promise.all([
    onScreen,
    until("coordinator reply in the service chat", 120_000, async () => {
      const r = await admin!.get(`/api/agents/chats/${encodeURIComponent(coordKey)}`, { headers });
      if (r.status() !== 200) return false;
      const body = (await r.json()) as { messages: Array<{ sender: string; text: string }> };
      const hit = body.messages.some(
        (m) => m.sender === "coordinator" && m.text.includes(replyMarker)
      );
      if (hit && !detectedAt) detectedAt = Date.now();
      return hit;
    })
  ]);
  const loadsDuringReply = pageLoads - loadsAtSend;
  await shot("01-chat-live-reply.png");

  // Answer a permission request in the chat.
  await composer.fill(
    `Run exactly this shell command and nothing else: touch ${touchMarker}. If it is refused, reply refused and do not try again.`
  );
  await composer.press("Enter");
  const cardLoc = page.locator(".action-request-card").first();
  await cardLoc.waitFor({ state: "visible", timeout: 120_000 });
  assert(!existsSync(touchMarker), "the command ran before the answer");
  await shot("02-request-card.png");
  await page.locator('[data-action="approve-ask"]').click();
  await until("the approved command file", 60_000, () => existsSync(touchMarker));
  await cardLoc.waitFor({ state: "hidden", timeout: 30_000 });
  await delay(1500);
  await shot("03-request-approved.png");

  // Wait for the task's worker to publish its proof and mark the task Ready.
  await until("task ready", 240_000, () => {
    const s = taskState(taskRef);
    if (states[states.length - 1] !== s) states.push(s);
    return s === "ready";
  });
  const proof = await until("proof artifact", 60_000, () => findArtifact(proofTitle));
  const artifactId = proof!.id;

  // Board -> Proof button -> proof page with pictures.
  await page.goto(`${origin}/agents/space/${spaceId}`, { waitUntil: "domcontentloaded" });
  await page.waitForSelector(`button[data-action="open-proof"][data-task-ref="${taskRef}"]`, {
    timeout: 30_000
  });
  await shot("04-board-ready.png");
  // A proof published seconds ago may not be listed yet; the screen says to try again.
  const proofAskedAt = Date.now();
  let proofTries = 0;
  await until(`${label} proof page`, 90_000, async () => {
    proofTries += 1;
    await page.locator(`button[data-action="open-proof"][data-task-ref="${taskRef}"]`).click();
    const opened = await page
      .waitForSelector(`[data-artifact-view="${artifactId}"]`, { timeout: 3_000 })
      .then(() => true)
      .catch(() => false);
    if (!opened) await shot("05-proof-not-yet.png", true);
    return opened;
  }).catch(async (error) => {
    const evidence = await admin!.get(`/api/agents/tasks/${taskRef}/evidence`, { headers });
    console.error("PROOF_PAGE", evidence.status(), (await evidence.text()).slice(0, 800));
    throw error;
  });
  const proofOpen = { tries: proofTries, ms: Date.now() - proofAskedAt };
  await page.waitForFunction(
    () =>
      [...document.querySelectorAll<HTMLImageElement>("[data-artifact-view] img")].some(
        (i) => i.complete && i.naturalWidth > 0
      ),
    undefined,
    { timeout: 20_000 }
  );
  const images = await page.evaluate(() =>
    [...document.querySelectorAll<HTMLImageElement>("[data-artifact-view] img")].map((i) => ({
      width: i.naturalWidth,
      height: i.naturalHeight
    }))
  );
  const proofPath = new URL(page.url()).pathname;
  assert(proofPath.includes(`/artifacts/${artifactId}`), `unexpected proof path ${proofPath}`);
  await shot("05-proof.png");

  const accept = page.locator('button[data-action="accept-task"]');
  await accept.waitFor({ state: "visible", timeout: 15_000 });
  await accept.click();
  await until("task accepted", 60_000, () => {
    const s = taskState(taskRef);
    if (states[states.length - 1] !== s) states.push(s);
    return s === "done";
  });
  await accept.waitFor({ state: "detached", timeout: 30_000 });
  await delay(800);
  await shot("06-proof-accepted.png", true);

  assert.deepEqual(dialogs, [], "no browser prompts");
  const liveReplyLatencyMs = Math.max(0, seenAt - detectedAt);
  assert.equal(loadsDuringReply, 0, `${label}: the reply must arrive without a page reload`);
  assert(liveReplyLatencyMs < 2000, `${label}: live reply took ${liveReplyLatencyMs} ms`);
  assert(images.length > 0 && images.every((i) => i.width > 0), "proof picture did not draw");
  await context.close();
  return {
    taskRef,
    artifactId,
    proofPath,
    proofOpen,
    states,
    liveReplyLatencyMs,
    proofImages: images
  };
}

try {
  // Persistent writer: every scratch Claude process reads the token from the pipe at start.
  pipeWriter = spawn(
    "sh",
    // The pause lets one reader finish, so it never receives the token twice.
    ["-c", 'while true; do printf %s "$SIGN_IN" > "$1" || break; sleep 1; done', "sh", signInPipe],
    { env: { PATH: process.env.PATH, SIGN_IN: signIn }, stdio: "ignore" }
  );
  const windowBefore = realWindowClosed();
  assert(windowBefore.closed, `Herdr window must be closed: ${windowBefore.line}`);

  mossPort = execFileSync("devports", ["claim", "js-818-b1-moss"], { encoding: "utf8" }).trim();
  herdrPort = execFileSync("devports", ["claim", "js-818-b1-herdr"], { encoding: "utf8" }).trim();
  isolatedHerdrEnv.SHEPHERDR_PORT = herdrPort;
  const origin = `https://localhost:${mossPort}`;
  admin = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
  const anonymous = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });

  // 1. Scratch Herdr service and scratch space (starts the Haiku coordinator).
  const shepherdrEntry = join(realHome, ".local", "share", "shepherdr", "service", "main.ts");
  execFileSync("hc", ["server", "start"], { env: isolatedHerdrEnv, stdio: "ignore" });
  const shepLog = openSync(join(out, "shepherdr.log"), "a", 0o600);
  shepherdrProc = spawn("bun", [shepherdrEntry], {
    env: isolatedHerdrEnv,
    stdio: ["ignore", shepLog, shepLog]
  });
  closeSync(shepLog);
  const tokenFile = join(scratchShepherdrData, "token");
  let token = "";
  await until("scratch herdr service", 40_000, async () => {
    if (!existsSync(tokenFile)) return false;
    token = readFileSync(tokenFile, "utf8").trim();
    if (!token) return false;
    const r = await fetch(`http://127.0.0.1:${herdrPort}/api/health`, {
      headers: { Authorization: `Bearer ${token}` }
    }).catch(() => null);
    return r?.ok ?? false;
  });
  const spResp = await fetch(`http://127.0.0.1:${herdrPort}/api/spaces`, {
    method: "POST",
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    body: JSON.stringify({ path: scratchSpaceDir })
  });
  assert.equal(spResp.status, 200, "scratch space creation");
  const spaceId = ((await spResp.json()) as { place: string }).place;
  await until("scratch coordinator terminal", 20_000, () => {
    const ls = hc("ls", "--json");
    const parsed = JSON.parse(ls) as
      | { terminals?: Array<{ state?: string }> }
      | Array<{ state?: string }>;
    const list = Array.isArray(parsed) ? parsed : (parsed.terminals ?? []);
    return list.some((t) => t.state === "live");
  });

  // 2. Scratch Moss server with the built web bundle.
  execFileSync(
    "openssl",
    [
      ..."req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=localhost".split(" "),
      ..."-addext subjectAltName=DNS:localhost".split(" "),
      "-keyout",
      join(out, "key.pem"),
      "-out",
      join(out, "certificate.pem")
    ],
    { stdio: "ignore" }
  );
  const secretFile = (name: string, body: unknown) =>
    writeFileSync(join(out, name), JSON.stringify(body), { mode: 0o600 });
  secretFile("credentials.json", {
    app_url: urls.app,
    auth_url: urls.auth,
    auth_secret: "disposable-gate-b1-live-signing-secret",
    connector_key: "ab".repeat(32)
  });
  secretFile("network.json", {
    listen: `127.0.0.1:${mossPort}`,
    origins: [origin],
    sharing: false,
    certificate: join(out, "certificate.pem"),
    private_key: join(out, "key.pem"),
    credentials: join(out, "credentials.json")
  });
  secretFile("modules.json", {
    data: mossData,
    migrations_url: urls.bootstrap,
    producer_url: urls.app,
    worker_url: urls.worker,
    connector_key: "ab".repeat(32),
    ai_key: "cd".repeat(32)
  });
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
      await root.query(
        readFileSync(join(process.cwd(), "rust-spike", "platform", "jobs", "sql", file), "utf8")
      );
    }
  }
  const mossLog = openSync(join(out, "moss-server.log"), "a", 0o600);
  mossProc = spawn(
    serverBinary,
    ["serve", "--instance", out, "--web", webDir, "--modules", join(out, "modules.json")],
    {
      stdio: ["ignore", mossLog, mossLog],
      env: {
        PATH: `${scratchLocalBin}:${process.env.PATH ?? ""}`,
        HOME: scratchHome,
        SHEPHERDR_DATA: scratchShepherdrData,
        SHEPHERDR_PORT: herdrPort
      }
    }
  );
  closeSync(mossLog);
  await until("scratch moss-server", 90_000, async () => {
    assert(mossProc!.exitCode === null, "scratch moss-server exited early");
    return (await anonymous.get("/api/hello").catch(() => null))?.status() === 200;
  });

  // 3. Owner account, linked scratch herdr.
  const headers = { origin };
  const { ownerEmail, password } = scratch;
  const signUp = await admin.post("/api/auth/sign-up/email", {
    headers,
    data: { email: ownerEmail, name: "Scratch Owner", password }
  });
  assert.equal(signUp.status(), 200, "owner sign-up");
  const linkResp = await admin.post("/api/agents/link", { headers });
  assert.equal(linkResp.status(), 200, `link failed: ${await linkResp.text()}`);

  const overview = async () =>
    (await (await admin!.get("/api/agents/overview", { headers })).json()) as {
      spaces: Array<{ id: string; coordinator: string | null }>;
    };
  const coordKey = (await overview()).spaces.find((s) => s.id === spaceId)?.coordinator;
  assert(coordKey, "scratch space has no coordinator chat key");

  Object.assign(scratch, { origin, spaceId, coordKey, headers });

  // 4. Real screens in Chromium.
  const browser = await chromium.launch({
    headless: true,
    args: ["--no-sandbox", "--force-prefers-reduced-motion"]
  });
  try {
    const desktop = await runFlow(browser, "desktop", {
      viewport: { width: 1280, height: 800 }
    });
    const phone = await runFlow(browser, "phone", {
      viewport: { width: 390, height: 844 },
      isMobile: true,
      hasTouch: true
    });

    const windowAfter = realWindowClosed();
    assert(windowAfter.closed, `Herdr window must stay closed: ${windowAfter.line}`);
    const herdrAppCalls = existsSync(callsFile)
      ? readFileSync(callsFile, "utf8").trim().split("\n").filter(Boolean)
      : [];
    const windowCalls = herdrAppCalls.filter((line) => line.split(" ")[1] !== "check");
    const result = {
      gate: "B1 live workflow",
      commit: buildCommit,
      desktop,
      phone,
      windowBefore,
      windowAfter,
      proofDrawChecks: herdrAppCalls.length - windowCalls.length,
      herdrWindowCalls: windowCalls
    };
    writeFileSync(join(base, "gate-b1-result.json"), JSON.stringify(result, null, 2));
    console.log("GATE_B1_LIVE_RESULT " + JSON.stringify(result));
    assert.equal(windowCalls.length, 0, `herdr-app window calls: ${windowCalls.join("; ")}`);
  } finally {
    await browser.close();
  }
} catch (error) {
  console.error("GATE_B1_LIVE_FAILED", (error as Error).message);
  dumpScratch();
  throw error;
} finally {
  try {
    execFileSync("hc", ["server", "stop"], { env: isolatedHerdrEnv, stdio: "ignore" });
  } catch {
    // already stopped
  }
  if (admin) await admin.dispose();
  for (const proc of [pipeWriter, mossProc, shepherdrProc]) {
    if (proc && proc.exitCode === null) {
      proc.kill("SIGTERM");
      await delay(300);
    }
  }
  if (rootConnected) await root.end();
  for (const port of [mossPort, herdrPort]) {
    if (!port) continue;
    try {
      execFileSync("devports", ["release", port], { stdio: "ignore" });
    } catch {
      // already released
    }
  }
  if (!process.env.B1_KEEP_SCRATCH) rmSync(out, { recursive: true, force: true });
  rmSync(scratchRuntime, { recursive: true, force: true });
}
