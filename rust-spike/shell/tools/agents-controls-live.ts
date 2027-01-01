/**
 * Live proof for the Agents task controls, stop and autopilot, on a scratch Moss instance (real
 * built Leptos WASM shell) and an isolated scratch herdr service. Every control is clicked once
 * and read back from the scratch task list.
 *
 * herdr-task refuses to call `hc` under a scratch HOME, to protect the real window. So hold,
 * unhold, resume and comment go to a stand-in that records the call and edits the scratch list.
 * Every other command is the real one.
 *
 * Run only through scripts/run-gate.sh (`JARVIS_GATE_RUN=1`):
 *   CTL_SERVER=<built moss-server> CTL_WEB=<built web dir> CTL_OUT=<scratch dir> \
 *     scripts/run-gate.sh start --gate test:rust-agents-controls-live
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
const serverBinary = process.env.CTL_SERVER!;
assert(serverBinary && existsSync(serverBinary), "CTL_SERVER must point to built moss-server");
const webDir = process.env.CTL_WEB!;
assert(webDir && existsSync(join(webDir, "index.html")), "CTL_WEB must point to the web dir");
const base = process.env.CTL_OUT!;
assert(base, "CTL_OUT must point to a scratch folder");
const shepherdrEntry = join(realHome, ".local", "share", "shepherdr", "service", "main.ts");
assert(existsSync(shepherdrEntry), `shepherdr service entry not found at ${shepherdrEntry}`);

mkdirSync(base, { recursive: true });
const out = mkdtempSync(join(base, "run-"));
const shots = join(base, "shots");
mkdirSync(shots, { recursive: true });

const scratchHome = join(out, "home");
// Unix socket paths must stay short.
const scratchRuntime = mkdtempSync("/tmp/ctl-rt-");
const scratchConfig = join(scratchHome, ".config");
const scratchShepherdrData = join(out, "shepherdr");
const scratchBin = join(scratchHome, "bin");
const scratchLocalBin = join(scratchHome, ".local", "bin");
const scratchSpaceDir = join(scratchHome, "scratch-space");
const mossData = join(out, "moss-data");
const receivedDir = join(scratchHome, "received");
const callsFile = join(scratchHome, "stand-in-calls.log");

for (const dir of [
  scratchHome,
  join(out, "state"),
  join(out, "tmux"),
  scratchShepherdrData,
  scratchBin,
  scratchLocalBin,
  scratchSpaceDir,
  mossData,
  receivedDir,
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

writeFileSync(
  join(scratchLocalBin, "herdr-task"),
  `#!/usr/bin/env python3
import glob, json, os, sys, time

args = sys.argv[1:]
verb = args[0] if args else ""

if verb in ("hold", "unhold", "resume", "comment"):
    with open(${JSON.stringify(callsFile)}, "a") as f:
        f.write(json.dumps(args) + "\\n")
    words = args[1:]
    rest = words[words.index("--") + 1:] if "--" in words else []
    positional = rest or [a for a in words if not a.startswith("-")]
    for path in glob.glob(os.path.join(os.environ["HOME"], ".herdr", "tasks", "*.json")):
        with open(path, encoding="utf-8") as f:
            data = json.load(f)
        for t in data.get("tasks", []):
            if f"{data.get('prefix', '')}-{t.get('id')}" not in words:
                continue
            now = int(time.time() * 1000)
            if verb == "hold":
                t["on_hold"] = now
            elif verb == "unhold":
                t.pop("on_hold", None)
            elif verb == "comment":
                t.setdefault("notes", []).append({"at": now, "by": "person", "text": "Comment: " + positional[-1]})
            with open(path + ".tmp", "w", encoding="utf-8") as f:
                json.dump(data, f, indent=2)
            os.replace(path + ".tmp", path)
            if verb == "resume":
                # Slow, so the task can be closed while Moss is still waiting.
                time.sleep(2)
                print(json.dumps({"ok": True, "terminal": "t:stand-in"}))
            else:
                print(json.dumps({"ok": True}))
            sys.exit(0)
    print(json.dumps({"error": "task not found"}))
    sys.exit(1)

if verb == "show" or (verb == "--on" and "show" in args):
    args.insert(args.index("show") + 1, "--snapshot")

os.execv("${realHome}/.local/bin/herdr-task", ["herdr-task"] + args)
`,
  { mode: 0o755 }
);

// Stand-in coordinator and worker. Each logs what herdr types into it, the stop key included.
const scratchClaudePath = join(scratchBin, "claude");
writeFileSync(
  scratchClaudePath,
  `#!/usr/bin/env python3
import ctypes, datetime, json, os, re, signal, sys, time, tty, uuid

try:
    ctypes.CDLL("libc.so.6").prctl(15, b"claude\\x00", 0, 0, 0)
except Exception:
    pass

home = os.environ["HOME"]
role = sys.argv[1] if len(sys.argv) > 1 else "coordinator"
received = os.path.join(${JSON.stringify(receivedDir)}, role + ".log")
sid = str(uuid.uuid4())
sessions_dir = os.path.join(home, ".claude", "sessions")
proj_dir = os.path.join(home, ".claude", "projects", "scratch")
os.makedirs(sessions_dir, exist_ok=True)
os.makedirs(proj_dir, exist_ok=True)
log_path = os.path.join(proj_dir, f"{sid}.jsonl")
with open(os.path.join(sessions_dir, f"{os.getpid()}.json"), "w") as f:
    json.dump({"sessionId": sid}, f, separators=(",", ":"))

def turn(kind, content):
    rec = {"isSidechain": False, "type": kind, "uuid": str(uuid.uuid4()),
           "timestamp": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")}
    if kind == "user":
        rec["message"] = {"role": "user", "content": content}
    else:
        rec["message"] = {"id": "msg_" + rec["uuid"], "role": "assistant",
                          "content": [{"type": "text", "text": content}]}
    with open(log_path, "a") as f:
        f.write(json.dumps(rec, separators=(",", ":")) + "\\n")

def note(line):
    with open(received, "a") as f:
        f.write(line + "\\n")

# The terminal service reads an agent's state from OSC 7501, which Claude Code prints.
# The chat is sent again when its log changes, not on state alone, so log lines follow the report.
def report(state):
    sys.stdout.write("\\033]7501;state=" + state + "\\033\\\\")

def busy():
    report("working")
    print("\\033[2J\\033[H* Working... (esc to interrupt)", flush=True)

def idle():
    report("idle")
    print("\\033[2J\\033[HReady.\\n> ", flush=True)

def stopped(*_):
    note("STOP KEY")
    idle()
    time.sleep(2)
    turn("assistant", "Stopped.")

signal.signal(signal.SIGINT, stopped)
tty.setcbreak(sys.stdin.fileno())
turn("user", "Look after this space.")
turn("assistant", "Ready.")
if role == "worker":
    busy()
else:
    idle()
ansi = re.compile(r"\\x1b\\[[0-9;?]*[a-zA-Z~]")
line = ""
while True:
    chunk = os.read(sys.stdin.fileno(), 4096).decode("utf-8", "replace")
    if not chunk:
        break
    chunk = ansi.sub("", chunk)
    if chunk == "\\x1b" or "\\x1b[27u" in chunk:
        stopped()
        continue
    for ch in chunk:
        if ch in "\\r\\n":
            if line.strip():
                note(line.strip())
                busy()
                time.sleep(2)
                turn("user", line.strip())
                turn("assistant", "On it.")
            line = ""
        else:
            line += ch
`,
  { mode: 0o755 }
);

writeFileSync(
  join(scratchConfig, "herdr-core", "templates", "assistant.md"),
  `---
name: assistant
description: Scratch coordinator for the controls proof
command: exec ${scratchClaudePath}
---
`
);

const env: NodeJS.ProcessEnv = {
  PATH: `${scratchBin}:${scratchLocalBin}:${realHome}/.local/bin:${process.env.PATH ?? ""}`,
  HOME: scratchHome,
  XDG_RUNTIME_DIR: scratchRuntime,
  XDG_STATE_HOME: join(out, "state"),
  XDG_CONFIG_HOME: scratchConfig,
  TMUX_TMPDIR: join(out, "tmux"),
  SHEPHERDR_DATA: scratchShepherdrData,
  SHEPHERDR_WEB: "off",
  SHEPHERDR_LAN: "off"
};

let shepherdrProc: ChildProcess | undefined;
let mossProc: ChildProcess | undefined;
let mossPort = "";
let herdrPort = "";
const urls = getMossDatabaseUrls();
const root = new pg.Client({ connectionString: urls.bootstrap });
let rootConnected = false;

async function until<T>(what: string, check: () => T | Promise<T>, tries = 120): Promise<T> {
  for (let i = 0; i < tries; i++) {
    const value = await check();
    if (value) return value;
    await delay(250);
  }
  throw new Error(`timed out waiting for ${what}`);
}

try {
  mossPort = execFileSync("devports", ["claim", "js-811-moss"], { encoding: "utf8" }).trim();
  herdrPort = execFileSync("devports", ["claim", "js-811-herdr"], { encoding: "utf8" }).trim();
  env.SHEPHERDR_PORT = herdrPort;
  const origin = `https://localhost:${mossPort}`;
  const admin = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
  const other = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });

  // 1. Isolated herdr service, one scratch space, one task.
  execFileSync("hc", ["server", "start"], { env, stdio: "ignore" });
  const shepLog = openSync(join(out, "shepherdr.log"), "a", 0o600);
  shepherdrProc = spawn("bun", [shepherdrEntry], { env, stdio: ["ignore", shepLog, shepLog] });
  closeSync(shepLog);
  const tokenFile = join(scratchShepherdrData, "token");
  const herdr = `http://127.0.0.1:${herdrPort}`;
  const token = await until("shepherdr", async () => {
    if (!existsSync(tokenFile)) return "";
    const value = readFileSync(tokenFile, "utf8").trim();
    const health = await fetch(`${herdr}/api/health`, {
      headers: { Authorization: `Bearer ${value}` }
    }).catch(() => null);
    return health?.ok ? value : "";
  });
  const spaceReply = await fetch(`${herdr}/api/spaces`, {
    method: "POST",
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    body: JSON.stringify({ path: scratchSpaceDir })
  });
  assert.equal(spaceReply.status, 200, "scratch space creation");
  const spaceId = ((await spaceReply.json()) as { place: string }).place;
  const task = (...args: string[]) =>
    execFileSync("herdr-task", [...args, "--folder", scratchSpaceDir], {
      env,
      encoding: "utf8"
    });
  const add = (title: string) =>
    task("add", title)
      .trim()
      .split(/[\s:]+/)[0]!;
  const [shed, seeds, watering, fence] = [
    "Label the shed shelves",
    "Sort the seed packets",
    "Check the watering times",
    "Paint the back fence"
  ].map(add) as [string, string, string, string];

  // The last two need states that only an agent reaches, so they are written into the list.
  const tasksDir = join(scratchHome, ".herdr", "tasks");
  const listName = readdirSync(tasksDir).find(
    (f) =>
      f.endsWith(".json") &&
      Array.isArray(JSON.parse(readFileSync(join(tasksDir, f), "utf8")).tasks)
  );
  assert(listName, `no task list among ${readdirSync(tasksDir).join(", ")}`);
  const listFile = join(tasksDir, listName);
  const list = JSON.parse(readFileSync(listFile, "utf8")) as {
    prefix: string;
    tasks: Array<Record<string, unknown>>;
  };
  for (const t of list.tasks) {
    const ref = `${list.prefix}-${t.id}`;
    if (ref === watering) Object.assign(t, { state: "ready", ready_at: Date.now() });
    if (ref === fence) Object.assign(t, { state: "running", started: Date.now() });
  }
  writeFileSync(listFile, JSON.stringify(list, null, 2));
  const fenceKey = `${listFile
    .split("/")
    .pop()!
    .replace(/\.json$/, "")}#${fence.split("-")[1]}`;
  execFileSync(
    "hc",
    [
      "run",
      "--bg",
      "--no-parent",
      "--name",
      "scratch-worker",
      "--cwd",
      scratchSpaceDir,
      "--label",
      `herdr.task=${fenceKey}`,
      "--label",
      `herdr.space=${spaceId}`,
      "--",
      scratchClaudePath,
      "worker"
    ],
    { env, stdio: "ignore" }
  );

  // 2. Real scratch moss-server with the built web bundle.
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
  const secret = (name: string, value: unknown) =>
    writeFileSync(join(out, name), JSON.stringify(value), { mode: 0o600 });
  secret("credentials.json", {
    app_url: urls.app,
    auth_url: urls.auth,
    auth_secret: "disposable-controls-live-signing-secret",
    connector_key: "ab".repeat(32)
  });
  secret("network.json", {
    listen: `127.0.0.1:${mossPort}`,
    origins: [origin],
    sharing: false,
    certificate: join(out, "certificate.pem"),
    private_key: join(out, "key.pem"),
    credentials: join(out, "credentials.json")
  });
  secret("modules.json", {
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
    const sqlDir = join(process.cwd(), "rust-spike", "platform", "jobs", "sql");
    for (const file of readdirSync(sqlDir).sort()) {
      await root.query(readFileSync(join(sqlDir, file), "utf8"));
    }
  }
  const serverLog = join(out, "moss-server.log");
  const mossLog = openSync(serverLog, "a", 0o600);
  mossProc = spawn(
    serverBinary,
    ["serve", "--instance", out, "--web", webDir, "--modules", join(out, "modules.json")],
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
  await until("moss-server", async () => {
    assert(mossProc!.exitCode === null, "scratch moss-server exited early");
    return (await admin.get("/api/hello").catch(() => null))?.status() === 200;
  });

  // 3. An owner who links herdr, and a second account.
  const headers = { origin };
  const password = "temporary-controls-live-password-123";
  const ownerEmail = "controls-owner@example.test";
  const otherEmail = "controls-other@example.test";
  const signUp = await admin.post("/api/auth/sign-up/email", {
    headers,
    data: { email: ownerEmail, name: "Scratch Owner", password }
  });
  assert.equal(signUp.status(), 200, "owner sign-up");
  await admin.put("/api/admin/registration", { headers, data: { enabled: true } });
  const otherSignUp = await other.post("/api/auth/sign-up/email", {
    headers,
    data: { email: otherEmail, name: "Scratch Other", password }
  });
  const otherId = ((await otherSignUp.json()) as { user: { id: string } }).user.id;
  await admin.post(`/api/admin/users/${otherId}/approve`, { headers });
  const otherSignIn = await other.post("/api/auth/sign-in/email", {
    headers,
    data: { email: otherEmail, password }
  });
  assert.equal(otherSignIn.status(), 200, "other sign-in");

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
    const dialogs: string[] = [];
    page.on("dialog", (dialog) => {
      dialogs.push(dialog.message());
      void dialog.dismiss();
    });
    await page.goto(`${origin}/sign-in`, { waitUntil: "domcontentloaded" });
    const login = await page.evaluate(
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
    assert.equal(login, 200);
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
    await page.goto(`${origin}/agents`, { waitUntil: "domcontentloaded" });
    await page.locator('button[data-action="start-link"]').click({ timeout: 30_000 });
    await page.locator(`[data-space-id="${spaceId}"] a.agents-space-row__title`).click();
    await page.waitForSelector('[data-task-board="true"]', { timeout: 30_000 });
    await page.getByText("Label the shed shelves").first().waitFor();

    const readBack: string[] = [];
    const show = (ref: string, what: string) => {
      const text = execFileSync("herdr-task", ["show", ref, "--folder", scratchSpaceDir], {
        env,
        encoding: "utf8"
      });
      readBack.push(`== ${what}\n${text}`);
      return text;
    };
    const received = (role: string) => {
      const file = join(receivedDir, `${role}.log`);
      return existsSync(file) ? readFileSync(file, "utf8") : "";
    };
    const calls = () => (existsSync(callsFile) ? readFileSync(callsFile, "utf8") : "");
    const dialog = page.getByRole("dialog");
    const control = (action: string) => page.locator(`button[data-action="${action}"]`);
    const box = page.locator('textarea[data-input="task-control-text"]');
    const openTask = async (ref: string) => {
      await page.goto(`${origin}/agents/space/${spaceId}`, { waitUntil: "domcontentloaded" });
      await page
        .locator(`button[data-action="open-task-detail"][data-task-ref="${ref}"]`)
        .click({ timeout: 30_000 });
      await page.locator('[data-task-controls="true"]').waitFor({ timeout: 30_000 });
    };
    const more = control("task-more");
    // Opens More first when the control is under it.
    const press = async (action: string) => {
      const button = control(`task-${action}`);
      if (!(await button.isVisible())) await more.click();
      await button.click();
    };
    // Every control the task offers, on show or under More.
    const offered = async () => {
      const buttons = page.locator('[data-task-controls="true"] button');
      const hasMore = await more.isVisible();
      const shown = await buttons.allInnerTexts();
      assert(shown.length <= (hasMore ? 4 : 3), `too many buttons on show: ${shown.join(", ")}`);
      if (!hasMore) return shown;
      await more.click();
      const all = await buttons.allInnerTexts();
      await more.click();
      return all.filter((label) => label !== "More");
    };
    const submit = async (action: string, text: string) => {
      await press(action);
      await box.fill(text).catch(async (error) => {
        await shot("99-no-text-box");
        throw error;
      });
      await control("confirm-control").click();
    };
    const shot = (name: string) => page.screenshot({ path: join(shots, `${name}.png`) });

    await shot("01-space");

    // Autopilot.
    await page.locator('[data-autopilot="true"] .jds-switch__track').click();
    // The switch must not fall back while the board catches up.
    const seen: boolean[] = [];
    for (let i = 0; i < 35; i++) {
      seen.push(await page.locator('[data-autopilot="true"] input').isChecked());
      await page.waitForTimeout(200);
    }
    if (seen.includes(false))
      throw new Error(`autopilot switch fell back: ${seen.map(Number).join("")}`);
    const autopilotState = () =>
      JSON.parse(
        execFileSync("herdr-task", ["autopilot", "show", "--space", spaceId, "--json"], {
          env,
          encoding: "utf8"
        })
      ) as { on: boolean };
    await until("autopilot on", () => autopilotState().on);
    readBack.push(`== autopilot after the switch\n${JSON.stringify(autopilotState())}`);
    await shot("02-autopilot-on");

    // Reorder.
    // `herdr-task list` needs `hc`, so the To do order comes from the scratch list itself.
    const placeOf = (ref: string) => {
      const stored = JSON.parse(readFileSync(listFile, "utf8")) as {
        prefix: string;
        tasks: Array<{ id: number; order?: number }>;
      };
      return stored.tasks.find((t) => `${stored.prefix}-${t.id}` === ref)?.order;
    };
    const order = () => (placeOf(seeds) ?? Infinity) < (placeOf(shed) ?? Infinity);
    assert.equal(order(), false, "seeds starts below shed");
    await openTask(seeds);
    await press("move-first");
    await until("seeds at the top", order);
    readBack.push(
      `== order after Move to top\n${seeds}: ${placeOf(seeds)}, ${shed}: ${placeOf(shed)}`
    );

    // Edit brief and add note.
    await openTask(shed);
    const offeredToDo = await offered();
    await shot("03-todo-controls");
    const restingAt = await more.boundingBox();
    await more.click();
    await shot("03b-todo-more");
    // Opening the menu neither scrolls the dialog nor spills out of it.
    assert.deepEqual(await more.boundingBox(), restingAt, "More does not move");
    const menuAt = await page.getByRole("menu").boundingBox();
    const dialogAt = await dialog.boundingBox();
    assert(menuAt && dialogAt && menuAt.y >= dialogAt.y, "the menu stays inside the dialog");
    // The keyboard moves through the menu, and Escape closes it but leaves the task open.
    const focused = () =>
      page.evaluate(() => document.activeElement?.getAttribute("data-action") ?? "");
    const onFocus = async (action: string) =>
      until(`focus on ${action}`, async () => (await focused()) === action);
    const closed = async () => {
      await control("task-close").waitFor({ state: "detached" });
      await page.waitForTimeout(300);
      assert(await dialog.isVisible(), "the task stays open");
    };
    await onFocus("task-move-first");
    await page.keyboard.press("ArrowDown");
    await onFocus("task-move-last");
    await page.keyboard.press("End");
    await onFocus("task-close");
    await page.keyboard.press("Escape");
    await closed();
    await onFocus("task-more");
    await page.keyboard.press("Enter");
    await onFocus("task-move-first");
    await page.keyboard.press("Tab");
    await closed();
    await more.focus();
    await page.keyboard.press("ArrowUp");
    await onFocus("task-close");
    await dialog.getByRole("heading", { name: "Controls" }).click();
    await closed();
    await submit("edit", "Label every shelf, left to right.");
    await until("the new brief", () => show(shed, "edit brief").includes("left to right"));
    // The controls are redrawn once the screen has reloaded the task.
    await dialog.locator('[data-task-brief="true"]').getByText("left to right").waitFor();
    await submit("note", "x".repeat(1001));
    await dialog.getByText("at most 1000", { exact: false }).waitFor();
    assert.equal((await box.inputValue()).length, 1001, "nothing was cut");
    await shot("04-note-too-long");
    assert(!show(shed, "after the refused note").includes("xxxx"), "nothing was saved");
    await box.fill("The labels are in the blue drawer.");
    await control("confirm-control").click();
    await until("the note", () => show(shed, "add note").includes("blue drawer"));

    // Hold and release.
    await press("hold");
    await control("task-release").waitFor();
    show(shed, "hold");
    await shot("05-on-hold");
    await press("release");
    await control("task-hold").waitFor();
    show(shed, "release");

    // Comment, on the Ready task only.
    await openTask(watering);
    const offeredReady = await offered();
    await submit("comment", "Please check the Sunday time too.");
    await until("the comment", () => calls().includes("Sunday"));
    show(watering, "comment");
    await shot("06-ready-controls");

    // Stop and resume, on the working task.
    await openTask(fence);
    const offeredWorking = await offered();
    await shot("07-working-controls");
    await press("stop");
    await until("the stop key at the worker", () => received("worker").includes("STOP KEY"));
    // Resume is offered once the agent has ended, never while it runs.
    assert(!offeredWorking.includes("Resume"), "no resume while the agent runs");
    const agents = JSON.parse(execFileSync("hc", ["ls", "--all"], { env, encoding: "utf8" })) as {
      terminals: { address: string; name?: string }[];
    };
    const worker = agents.terminals.find((t) => t.name === "scratch-worker");
    assert(worker, "the scratch worker is listed");
    execFileSync("hc", ["kill", worker.address], { env, stdio: "ignore" });
    await page.goto(`${origin}/agents/space/${spaceId}`, { waitUntil: "domcontentloaded" });
    await until("resume offered", async () => {
      await openTask(fence);
      if ((await offered()).includes("Resume")) return true;
      await page.keyboard.press("Escape");
      return false;
    });
    await shot("07b-ended-controls");
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));
    const resumed = page.waitForResponse(
      (r) => r.url().endsWith("/change") && r.request().method() === "POST"
    );
    await press("resume");
    // Closing the task while the request runs must not break the page.
    await page.keyboard.press("Escape");
    await page.locator('[data-task-controls="true"]').waitFor({ state: "detached" });
    assert((await resumed).status() === 200, "resume is accepted");
    await until("the resume call", () => calls().includes("resume"));
    await page.waitForTimeout(1000);
    assert(errors.length === 0, `the page broke: ${errors.join("; ")}`);

    // Close.
    await openTask(shed);
    await press("close");
    await shot("08-close-asks-first");
    await control("confirm-close").click();
    await until("the task closed", () => /done/i.test(show(shed, "close")));

    // Stop from the agent chat.
    await page.goto(`${origin}/agents/space/${spaceId}`, { waitUntil: "domcontentloaded" });
    await control("open-coordinator-chat").click({ timeout: 30_000 });
    await page.locator('textarea[aria-label="Message the coordinator"]').fill("Tidy the list.");
    await page.keyboard.press("Enter");
    await control("agent-stop").waitFor({ timeout: 30_000 });
    await shot("09-chat-stop");
    await control("agent-stop").click();
    await until("the stop key at the coordinator", () =>
      received("coordinator").includes("STOP KEY")
    );

    await page.setViewportSize({ width: 390, height: 844 });
    await openTask(seeds);
    await shot("10-phone-controls");
    await more.click();
    await shot("10b-phone-more");
    const list = await page.getByRole("menu").boundingBox();
    assert(list && list.x >= 0 && list.x + list.width <= 390, "the menu fits the phone");

    assert.deepEqual(dialogs, [], "no browser prompts");
    assert(!offeredToDo.includes("Comment"), "no comment on a To do task");
    assert(offeredReady.includes("Comment"), "comment on a Ready task");
    assert(!offeredReady.includes("Move to top"), "no reorder on a Ready task");

    // The server's own refusals.
    const post = (who: typeof admin, path: string, data: unknown) =>
      who.post(path, { headers, data }).then((r) => r.status());
    const change = (ref: string) => `/api/agents/tasks/${ref}/change`;
    const autopilotPath = `/api/agents/spaces/${spaceId}/autopilot`;
    const statuses = {
      otherChange: await post(other, change(seeds), { kind: "close" }),
      otherStop: await post(other, "/api/agents/chats/anything/stop", {}),
      otherAutopilot: (await other.put(autopilotPath, { headers, data: { on: false } })).status(),
      reorderReady: await post(admin, change(watering), { kind: "move", to: "first" }),
      commentToDo: await post(admin, change(seeds), { kind: "comment", text: "hello" }),
      deleteKind: await post(admin, change(seeds), { kind: "delete" })
    };
    assert.deepEqual(statuses, {
      otherChange: 403,
      otherStop: 403,
      otherAutopilot: 403,
      reorderReady: 409,
      commentToDo: 409,
      deleteKind: 400
    });
    writeFileSync(
      join(base, "result.json"),
      JSON.stringify(
        { offeredToDo, offeredReady, offeredWorking, statuses, standInCalls: calls() },
        null,
        2
      )
    );
    writeFileSync(join(base, "read-back.txt"), readBack.join("\n"));
  } finally {
    await browser.close();
    await admin.dispose();
    await other.dispose();
  }
} finally {
  mossProc?.kill("SIGTERM");
  shepherdrProc?.kill("SIGTERM");
  await delay(500);
  try {
    execFileSync("hc", ["server", "stop"], { env, stdio: "ignore" });
  } catch {
    // Already stopped.
  }
  if (rootConnected) await root.end();
  for (const port of [mossPort, herdrPort]) {
    if (port) execFileSync("devports", ["release", port], { stdio: "ignore" });
  }
  if (!process.env.CTL_KEEP_SCRATCH) rmSync(out, { recursive: true, force: true });
  rmSync(scratchRuntime, { recursive: true, force: true });
}
