/**
 * Live walk-through for model routing on agent tasks, on a scratch Moss instance (real built
 * Leptos WASM shell) and an isolated scratch Herdr service with a scratch home.
 *
 * The installed Herdr service takes no model choice. Phase one uses it as it is. Phase two uses a
 * throwaway copy, patched to pass the choice to `herdr-task add` and to report that it does.
 * Herdr's accept and send-back need its live window, so a stand-in moves the task instead.
 * The two provider routes are written into the scratch database with no usable credential.
 *
 * Run only through scripts/run-gate.sh (`JARVIS_GATE_RUN=1`):
 *   CTL_SERVER=<moss-server> CTL_WEB=<web dir> CTL_OUT=<scratch dir> \
 *     scripts/run-gate.sh start --gate test:rust-model-router-p2b-live
 */
import assert from "node:assert/strict";
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import {
  chmodSync,
  closeSync,
  cpSync,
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

import { randomUUID } from "node:crypto";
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
const scratchRuntime = mkdtempSync("/tmp/p2b-rt-");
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

if verb in ("hold", "unhold", "resume", "comment", "accept", "reject"):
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
            elif verb == "accept":
                t["state"] = "done"
                t["done_at"] = now
            elif verb == "reject":
                t["state"] = "running"
                t.pop("ready_at", None)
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

/** A throwaway copy of the Herdr service that takes the model choice. */
function patchedService(): string {
  const copy = join(out, "shepherdr-app");
  cpSync(join(realHome, ".local", "share", "shepherdr"), copy, { recursive: true });
  const edit = (file: string, from: string, to: string) => {
    const path = join(copy, "service", file);
    const text = readFileSync(path, "utf8");
    assert(text.includes(from), `${file} no longer has the text to patch`);
    writeFileSync(path, text.replace(from, to));
  };
  edit(
    "main.ts",
    "return json({ ok: true, version: VERSION,",
    "return json({ ok: true, taskRouting: true, version: VERSION,"
  );
  edit(
    "actions.ts",
    'const out = await change(["add", "--here",',
    `const pick = [["agent", "--agent"], ["model", "--model"], ["effort", "--effort"], ["reviewer", "--reviewer"], ["reviewerModel", "--reviewer-model"], ["reviewerEffort", "--reviewer-effort"]].flatMap(([k, flag]) => b[k] ? [flag + "=" + str(b[k], 200)] : []);
      if (b.agent) pick.push("--override-reason=Chosen by Moss for this space");
      const out = await change(["add", "--here", ...pick,`
  );
  return join(copy, "service", "main.ts");
}

try {
  mossPort = execFileSync("devports", ["claim", "js-820-moss"], { encoding: "utf8" }).trim();
  herdrPort = execFileSync("devports", ["claim", "js-820-herdr"], { encoding: "utf8" }).trim();
  env.SHEPHERDR_PORT = herdrPort;
  const origin = `https://localhost:${mossPort}`;
  const admin = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
  const other = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });

  execFileSync("hc", ["server", "start"], { env, stdio: "ignore" });
  const herdr = `http://127.0.0.1:${herdrPort}`;
  const tokenFile = join(scratchShepherdrData, "token");
  const startService = async (entry: string) => {
    const shepLog = openSync(join(out, "shepherdr.log"), "a", 0o600);
    shepherdrProc = spawn("bun", [entry], { env, stdio: ["ignore", shepLog, shepLog] });
    closeSync(shepLog);
    return until("shepherdr", async () => {
      if (!existsSync(tokenFile)) return "";
      const value = readFileSync(tokenFile, "utf8").trim();
      const health = await fetch(`${herdr}/api/health`, {
        headers: { Authorization: `Bearer ${value}` }
      }).catch(() => null);
      return health?.ok ? value : "";
    });
  };
  const token = await startService(shepherdrEntry);
  const spaceReply = await fetch(`${herdr}/api/spaces`, {
    method: "POST",
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    body: JSON.stringify({ path: scratchSpaceDir })
  });
  assert.equal(spaceReply.status, 200, "scratch space creation");
  const spaceId = ((await spaceReply.json()) as { place: string }).place;
  const task = (...args: string[]) =>
    execFileSync("herdr-task", [...args, "--folder", scratchSpaceDir], { env, encoding: "utf8" });
  task("add", "Label the shed shelves");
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
    auth_secret: "disposable-routing-live-signing-secret",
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
  const password = "temporary-routing-live-password-123";
  const ownerEmail = "routing-owner@example.test";
  const otherEmail = "routing-other@example.test";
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

  const ownerId = (
    await root.query<{ id: string }>("SELECT id FROM app.users WHERE email = $1", [ownerEmail])
  ).rows[0]!.id;
  for (const [kind, agent, model] of [
    ["anthropic", "claude-acp", "claude-sonnet-5-6"],
    ["openai-compatible", "codex-acp", "gpt-6.1-sol"]
  ] as const) {
    const route = randomUUID();
    await root.query(
      `INSERT INTO app.ai_logical_models (id, family, supported_efforts, score_anchor_effort, benchmarks)
       VALUES ($1, $1, ARRAY['low','medium','high'], 'medium', '{"coding": 60.0}'::jsonb)
       ON CONFLICT (id) DO NOTHING`,
      [model]
    );
    await root.query(
      `INSERT INTO app.ai_provider_configs (id, owner_user_id, provider_kind, display_name,
         encrypted_credential, auth_method, acp_agent_id, purpose, status)
       VALUES ($1, $2, $3::text::app.ai_provider_kind, $4, '{}'::jsonb, 'cli', $4, 'assistant', 'active')`,
      [route, ownerId, kind, agent]
    );
    await root.query(
      `INSERT INTO app.ai_configured_models (id, provider_config_id, owner_user_id,
         provider_model_id, logical_model_id, display_name, capabilities, status, tier)
       VALUES ($1, $2, $3, $4, $4, $4, ARRAY['chat'], 'active', 'interactive')`,
      [randomUUID(), route, ownerId, model]
    );
  }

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
    await page.goto(`${origin}/sign-in`, { waitUntil: "domcontentloaded" });
    const api = (path: string, method: string, data?: unknown) =>
      page.evaluate(
        async ({ path, method, data }) => {
          const reply = await fetch(path, {
            method,
            headers: { "Content-Type": "application/json" },
            body: data === undefined ? undefined : JSON.stringify(data)
          });
          return { status: reply.status, body: await reply.json().catch(() => null) };
        },
        { path, method, data }
      );
    assert.equal(
      (await api("/api/auth/sign-in/email", "POST", { email: ownerEmail, password })).status,
      200
    );
    const devReq = await api("/api/me/devices/request", "POST");
    assert.equal(devReq.status, 200, "device approval request");
    const devBody = devReq.body as { id?: string; code?: string; state?: string } | null;
    if (devBody?.state === "pending") {
      const approved = await admin.post(`/api/me/devices/${devBody.id}/approve`, {
        headers,
        data: { code: devBody.code }
      });
      assert.equal(approved.status(), 200, "approve browser device");
    }
    await page.goto(`${origin}/agents`, { waitUntil: "domcontentloaded" });
    await page.locator('button[data-action="start-link"]').click({ timeout: 30_000 });
    await page.locator(`[data-space-id="${spaceId}"] a.agents-space-row__title`).click();
    await page.waitForSelector('[data-task-board="true"]', { timeout: 30_000 });
    await page.getByText("Label the shed shelves").first().waitFor();

    const results: string[] = [];
    const note = (line: string) => {
      console.log(line);
      results.push(line);
      writeFileSync(join(base, "result.txt"), results.join("\n") + "\n");
    };
    const shot = (name: string) => page.screenshot({ path: join(shots, `${name}.png`) });
    const control = (action: string) => page.locator(`button[data-action="${action}"]`).first();
    const tasksDir = join(scratchHome, ".herdr", "tasks");
    const listFile = join(
      tasksDir,
      readdirSync(tasksDir).find(
        (f) =>
          f.endsWith(".json") &&
          Array.isArray(JSON.parse(readFileSync(join(tasksDir, f), "utf8")).tasks)
      )!
    );
    type Stored = { id: number; title: string; [key: string]: unknown };
    const stored = () =>
      JSON.parse(readFileSync(listFile, "utf8")) as { prefix: string; tasks: Stored[] };
    const find = (title: string) => stored().tasks.find((t) => t.title === title);
    const refOf = (title: string) => `${stored().prefix}-${find(title)!.id}`;
    const space = () =>
      page.goto(`${origin}/agents/space/${spaceId}`, { waitUntil: "domcontentloaded" });
    const rules = async (data: unknown) => {
      const reply = await api(`/api/agents/spaces/${spaceId}`, "PUT", data);
      assert.equal(reply.status, 200, JSON.stringify(reply.body));
      note(`rules now: ${JSON.stringify(reply.body.space.routing)}`);
    };
    const newTask = async (title: string) => {
      await space();
      await control("open-new-task").click({ timeout: 30_000 });
      await page.locator('[data-input="new-task-title"]').fill(title);
      await control("submit-new-task").click();
    };
    const refused = async (title: string, words: string, name: string) => {
      await newTask(title);
      await page.getByRole("alert").filter({ hasText: words }).waitFor({ timeout: 30_000 });
      assert.equal(find(title), undefined, `${title} must not be added`);
      await shot(name);
      note(`PASS refused on screen, nothing added: ${words}`);
    };
    const added = async (title: string) => {
      await newTask(title);
      await until(`${title} in the list`, () => find(title));
      await page.getByRole("dialog").waitFor({ state: "detached", timeout: 30_000 });
      const t = find(title)!;
      const pick = Object.fromEntries(
        ["agent", "model", "effort", "reviewer", "reviewer_model", "reviewer_effort"].map((k) => [
          k,
          t[k] ?? null
        ])
      );
      note(`added "${title}": ${JSON.stringify(pick)}`);
      return t;
    };
    const links = async () =>
      (await root.query("SELECT task_ref FROM app.ai_task_routes")).rows.map(
        (r) => r.task_ref as string
      );
    const outcomes = async (title: string) =>
      (
        await root.query(
          `SELECT o.outcome, o.review_rounds, o.tokens FROM app.ai_task_outcomes o
           JOIN app.ai_task_routes r ON r.decision_id = o.decision_id WHERE r.task_ref = $1`,
          [refOf(title)]
        )
      ).rows;
    const makeReady = (title: string) => {
      const list = stored();
      Object.assign(list.tasks.find((t) => t.title === title)!, {
        state: "ready",
        ready_at: Date.now()
      });
      writeFileSync(listFile, JSON.stringify(list, null, 2));
    };
    const openReady = async (title: string) => {
      makeReady(title);
      const ref = refOf(title);
      await until("Accept offered", async () => {
        await space();
        await page
          .locator(`button[data-action="open-task-detail"][data-task-ref="${ref}"]`)
          .click({ timeout: 30_000 });
        return control("detail-accept-task")
          .waitFor({ timeout: 4000 })
          .then(
            () => true,
            () => false
          );
      });
    };

    // Phase one: the installed Herdr service, which takes no model choice.
    note("== Herdr as installed");
    await added("Plain task");
    assert.deepEqual(await links(), []);
    note("PASS task added with no pick recorded");
    await rules({ max_privacy: "local_only" });
    await refused("Secret task", "only allows private AI", "01-private-refused");
    await rules({ max_privacy: null, pin_provider: "anthropic" });
    await refused("Pinned task", "Herdr can't follow that yet", "02-pinned-refused");

    // Phase two: the throwaway copy that takes the choice.
    note("== Throwaway Herdr copy that takes a model choice");
    shepherdrProc!.kill("SIGTERM");
    await new Promise((done) => shepherdrProc!.once("exit", done));
    await startService(patchedService());
    await until("Moss to see Herdr again", async () => {
      const reply = await api("/api/agents/overview", "GET");
      return reply.body?.health?.state === "up";
    });

    const pinned = await added("Pinned task");
    assert.equal(pinned.agent, "claude");
    assert.equal(pinned.reviewer, "claude");
    note("PASS pinned space: task and review both on the pinned provider");
    await rules({ pin_provider: null });

    const open = await added("Water the beds");
    assert.notEqual(open.reviewer, open.agent);
    note("PASS open space: review picked from the other provider");
    await openReady("Water the beds");
    assert.deepEqual(await outcomes("Water the beds"), [], "Ready writes nothing");
    await shot("03-ready-before-accept");
    await control("detail-accept-task").click();
    await until("an accepted outcome", async () => (await outcomes("Water the beds")).length === 1);
    note(`PASS Accept recorded: ${JSON.stringify(await outcomes("Water the beds"))}`);

    await added("Paint the fence");
    await openReady("Paint the fence");
    await control("detail-open-send-back").click();
    await page.locator('[data-input="send-back-comment"]').first().fill("Second coat, please.");
    await control("confirm-send-back").click();
    await until(
      "the send back",
      async () =>
        (
          await root.query("SELECT send_backs FROM app.ai_task_routes WHERE task_ref = $1", [
            refOf("Paint the fence")
          ])
        ).rows[0]?.send_backs === 1
    );
    await openReady("Paint the fence");
    await control("detail-accept-task").click();
    await until("a second outcome", async () => (await outcomes("Paint the fence")).length === 1);
    note(`PASS send back then Accept: ${JSON.stringify(await outcomes("Paint the fence"))}`);

    await added("Sort the seeds");
    await space();
    await page
      .locator(`button[data-action="open-task-detail"][data-task-ref="${refOf("Sort the seeds")}"]`)
      .click({ timeout: 30_000 });
    await page.locator('[data-task-controls="true"]').waitFor({ timeout: 30_000 });
    if (!(await control("task-close").isVisible())) await control("task-more").click();
    await control("task-close").click();
    await control("confirm-close").click();
    await until(
      "an abandoned outcome",
      async () => (await outcomes("Sort the seeds")).length === 1
    );
    note(`PASS Close recorded: ${JSON.stringify(await outcomes("Sort the seeds"))}`);
    await space();
    await page.waitForSelector('[data-task-board="true"]');
    await shot("04-board-after");
  } catch (error) {
    await browser
      .contexts()[0]
      ?.pages()[0]
      ?.screenshot({ path: join(shots, "99-failed.png") });
    throw error;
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
