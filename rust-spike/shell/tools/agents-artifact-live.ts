/**
 * Live proof for the Agents artifact and proof viewer, on a scratch Moss instance (real built
 * Leptos WASM shell) and an isolated scratch herdr service.
 *
 * Proves:
 * - The board's Proof button opens the task's proof with its pictures
 * - A reply from the proof reaches the agent that published it
 * - Accept beside the proof marks the task done in herdr's own list
 * - Script tags draw as text, a javascript: link does not open, an SVG renamed to .png and a file
 *   name holding ../ are refused, and another account is refused
 *
 * Run only through scripts/run-gate.sh (`JARVIS_GATE_RUN=1`):
 *   ART_SERVER=<built moss-server> ART_WEB=<built web dir> ART_OUT=<scratch dir> \
 *     scripts/run-gate.sh start --gate test:rust-agents-artifact-live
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
import { chromium, request, type Page } from "@playwright/test";
import pg from "pg";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use scripts/run-gate.sh");

const realHome = process.env.HOME!;
assert(realHome, "HOME must be set");
const serverBinary = process.env.ART_SERVER!;
assert(serverBinary && existsSync(serverBinary), "ART_SERVER must point to built moss-server");
const webDir = process.env.ART_WEB!;
assert(webDir && existsSync(join(webDir, "index.html")), "ART_WEB must point to the web dir");
const base = process.env.ART_OUT!;
assert(base, "ART_OUT must point to a scratch folder");
const shepherdrEntry = join(realHome, ".local", "share", "shepherdr", "service", "main.ts");
assert(existsSync(shepherdrEntry), `shepherdr service entry not found at ${shepherdrEntry}`);

mkdirSync(base, { recursive: true });
const out = mkdtempSync(join(base, "run-"));
const shots = join(base, "shots");
mkdirSync(shots, { recursive: true });

const scratchHome = join(out, "home");
// Unix socket paths must stay short.
const scratchRuntime = mkdtempSync("/tmp/art-rt-");
const scratchConfig = join(scratchHome, ".config");
const scratchShepherdrData = join(out, "shepherdr");
const scratchBin = join(scratchHome, "bin");
const scratchLocalBin = join(scratchHome, ".local", "bin");
const scratchSpaceDir = join(scratchHome, "scratch-space");
const mossData = join(out, "moss-data");
const proofDir = join(out, "proof");
const hostileDir = join(out, "hostile");
const publishFile = join(scratchHome, "publish.json");
const publishedFile = join(scratchHome, "published.json");
const receivedFile = join(scratchHome, "received.log");

for (const dir of [
  scratchHome,
  join(out, "state"),
  join(out, "tmux"),
  scratchShepherdrData,
  scratchBin,
  scratchLocalBin,
  scratchSpaceDir,
  mossData,
  proofDir,
  hostileDir,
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

// The real herdr-task refuses `hc` calls under a scratch HOME, so Accept edits the scratch store
// and the proof lookup reads it with `--snapshot`, which asks no agents.
writeFileSync(
  join(scratchLocalBin, "herdr-task"),
  `#!/usr/bin/env python3
import glob, json, os, sys, time

args = sys.argv[1:]
if args and args[0] == "accept":
    ref = next((a for a in args[1:] if not a.startswith("-")), None)
    for path in glob.glob(os.path.join(os.environ["HOME"], ".herdr", "tasks", "*.json")):
        with open(path, encoding="utf-8") as f:
            data = json.load(f)
        prefix = data.get("prefix", "")
        for t in data.get("tasks", []):
            tid = f"{prefix}-{t.get('id')}" if prefix else str(t.get("id"))
            if tid == ref and t.get("state") == "ready":
                t["state"] = "done"
                t["accepted_at"] = t["done_at"] = int(time.time() * 1000)
                with open(path + ".tmp", "w", encoding="utf-8") as f:
                    json.dump(data, f, indent=2)
                os.replace(path + ".tmp", path)
                print(json.dumps({"ok": True, "ref": ref, "state": "done"}))
                sys.exit(0)
    print(json.dumps({"error": f"task {ref} is not ready"}))
    sys.exit(1)

if "show" in args and "--evidence" in args:
    args.append("--snapshot")

os.execv("${realHome}/.local/bin/herdr-task", ["herdr-task"] + args)
`,
  { mode: 0o755 }
);

// A stand-in coordinator. It publishes the two proofs from its own pane, so herdr records it as
// their maker, and logs every line herdr sends it.
const scratchClaudePath = join(scratchBin, "claude");
writeFileSync(
  scratchClaudePath,
  `#!/usr/bin/env python3
import ctypes, datetime, json, os, re, subprocess, sys, threading, time, uuid

try:
    ctypes.CDLL("libc.so.6").prctl(15, b"claude\\x00", 0, 0, 0)
except Exception:
    pass

home = os.environ["HOME"]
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

def publisher():
    while not os.path.exists(${JSON.stringify(publishFile)}):
        time.sleep(0.2)
    with open(${JSON.stringify(publishFile)}) as f:
        jobs = json.load(f)
    done = {}
    for job in jobs:
        r = subprocess.run(["herdr-artifact", "publish", job["dir"], "--title", job["title"], "--json"],
                           capture_output=True, text=True, cwd=${JSON.stringify(scratchSpaceDir)})
        done[job["name"]] = {"code": r.returncode, "out": r.stdout, "err": r.stderr}
    with open(${JSON.stringify(publishedFile)} + ".tmp", "w") as f:
        json.dump(done, f)
    os.replace(${JSON.stringify(publishedFile)} + ".tmp", ${JSON.stringify(publishedFile)})

turn("user", "Look after this space.")
turn("assistant", "Ready.")
print("Ready.", flush=True)
threading.Thread(target=publisher, daemon=True).start()
ansi = re.compile(r"\\x1b\\[[0-9;?]*[a-zA-Z~]")
while True:
    raw = sys.stdin.readline()
    if not raw:
        break
    line = ansi.sub("", raw).strip()
    if not line:
        continue
    with open(${JSON.stringify(receivedFile)}, "a") as f:
        f.write(line + "\\n")
    turn("user", line)
    turn("assistant", "Got it.")
    print("Got it.", flush=True)
`,
  { mode: 0o755 }
);

writeFileSync(
  join(scratchConfig, "herdr-core", "templates", "assistant.md"),
  `---
name: assistant
description: Scratch coordinator for the artifact proof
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

const picturesDrawn = (page: Page) =>
  page.waitForFunction(() => {
    const images = [...document.querySelectorAll<HTMLImageElement>("[data-artifact-view] img")];
    return images.length > 0 && images.every((i) => i.complete && i.naturalWidth > 0);
  });

try {
  mossPort = execFileSync("devports", ["claim", "js-807-moss"], { encoding: "utf8" }).trim();
  herdrPort = execFileSync("devports", ["claim", "js-807-herdr"], { encoding: "utf8" }).trim();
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
  const added = execFileSync(
    "herdr-task",
    ["add", "Show the proof viewer", "--folder", scratchSpaceDir],
    { env, encoding: "utf8" }
  ).trim();
  const taskRef = added.split(/\s+/)[0]!.replace(/:$/, "");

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
    auth_secret: "disposable-artifact-live-signing-secret",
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
  const password = "temporary-artifact-live-password-123";
  const ownerEmail = "artifact-owner@example.test";
  const otherEmail = "artifact-other@example.test";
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
    await page.getByText("Show the proof viewer").first().waitFor();

    // 4. Real screenshots of this board become the proof's pictures.
    await page.screenshot({ path: join(proofDir, "board.png") });
    await page.setViewportSize({ width: 390, height: 844 });
    await page.screenshot({ path: join(proofDir, "board-phone.png") });
    await page.setViewportSize({ width: 1280, height: 800 });

    const recipe = (dir: string, blocks: unknown[]) =>
      writeFileSync(join(dir, "recipe.json"), JSON.stringify({ recipe: 1, blocks }, null, 2));
    recipe(proofDir, [
      { type: "text", md: "The board's **Proof** button opens this page inside Moss." },
      { type: "image", src: "board.png", caption: "The scratch space's board before this proof" },
      {
        type: "stats",
        items: [
          { label: "Tasks", value: "1", note: "scratch" },
          { label: "Pictures", value: "2" }
        ]
      },
      {
        type: "table",
        columns: ["Screen", { label: "Width", align: "right" }],
        rows: [
          ["Window", "1280"],
          ["Phone", "390"]
        ]
      },
      {
        type: "chart",
        kind: "bar",
        labels: ["Window", "Phone"],
        series: [{ name: "Width", values: [1280, 390] }]
      },
      {
        type: "pair",
        before: { src: "board.png", caption: "Window" },
        after: { src: "board-phone.png", caption: "Phone" }
      },
      { type: "code", text: "cargo test\n  result: ok", lang: "text" },
      { type: "callout", tone: "good", title: "Scratch data", md: "No real space is used here." },
      {
        type: "tabs",
        tabs: [
          { label: "First", blocks: [{ type: "text", md: "The first tab." }] },
          { label: "Second", blocks: [{ type: "text", md: "The second tab." }] }
        ]
      },
      {
        type: "details",
        summary: "More detail",
        blocks: [{ type: "list", items: ["One", "Two"] }]
      },
      {
        type: "choice",
        question: "Does this proof look right?",
        options: [{ label: "Looks right", description: "Send that back" }, { label: "Not yet" }]
      }
    ]);
    writeFileSync(
      join(hostileDir, "renamed.png"),
      '<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>'
    );
    const tag = "<script>alert(1)</script>";
    recipe(hostileDir, [
      { type: "heading", text: tag, level: 2 },
      { type: "text", md: `${tag} [run this](javascript:alert(2)) [safe](https://example.com)` },
      { type: "list", items: [tag] },
      { type: "image", src: "renamed.png", caption: "An SVG file renamed to .png" }
    ]);
    const proofTitle = `${taskRef}: Show the proof viewer · Proof`;
    writeFileSync(
      publishFile,
      JSON.stringify([
        { name: "hostile", dir: hostileDir, title: "Hostile recipe check" },
        { name: "proof", dir: proofDir, title: proofTitle }
      ])
    );
    await until("publish", () => existsSync(publishedFile), 240);
    const published = JSON.parse(readFileSync(publishedFile, "utf8")) as Record<
      string,
      { code: number; out: string; err: string }
    >;
    const artifactId = (name: string) => {
      const job = published[name]!;
      assert.equal(job.code, 0, `publish ${name}: ${job.err || job.out}`);
      return (JSON.parse(job.out.trim().split("\n").pop()!) as { id: string }).id;
    };
    const proofId = artifactId("proof");
    const hostileId = artifactId("hostile");

    // 5. The task becomes Ready with that proof, as `herdr-task ready` records it.
    const tasksDir = join(scratchHome, ".herdr", "tasks");
    for (const file of readdirSync(tasksDir).filter((f) => f.endsWith(".json"))) {
      const full = join(tasksDir, file);
      const store = JSON.parse(readFileSync(full, "utf8")) as {
        prefix?: string;
        tasks?: Array<Record<string, unknown>>;
      };
      for (const t of store.tasks ?? []) {
        if ((store.prefix ? `${store.prefix}-${t.id}` : String(t.id)) !== taskRef) continue;
        t.state = "ready";
        t.summary = "The proof viewer is ready to look at";
        t.ready_at = Date.now();
        t.proof = { id: proofId, title: proofTitle };
        writeFileSync(full, JSON.stringify(store, null, 2));
      }
    }
    const taskState = () =>
      readdirSync(tasksDir)
        .filter((f) => f.endsWith(".json"))
        .flatMap((file) => {
          const store = JSON.parse(readFileSync(join(tasksDir, file), "utf8")) as {
            prefix?: string;
            tasks?: Array<{ id: number | string; state?: string }>;
          };
          return (store.tasks ?? []).map((t) => ({
            ref: store.prefix ? `${store.prefix}-${t.id}` : String(t.id),
            state: t.state
          }));
        })
        .find((t) => t.ref === taskRef)?.state ?? "";

    // 6. Proof button -> the proof, with its pictures.
    const proofButton = page.locator(
      `button[data-action="open-proof"][data-task-ref="${taskRef}"]`
    );
    await proofButton.waitFor({ timeout: 30_000 });
    // The artifact list trails a publish by a few seconds.
    await page.locator('button[data-tab="artifacts"] .jds-tabs__count', { hasText: "2" }).waitFor();
    await page.screenshot({ path: join(shots, "1-board-proof-button.png") });
    await proofButton.click();
    await page
      .waitForSelector(`[data-artifact-view="${proofId}"]`, { timeout: 30_000 })
      .catch(async (error: unknown) => {
        await page.screenshot({ path: join(shots, "failed.png"), fullPage: true });
        console.error("at", page.url(), await page.locator("body").innerText());
        const found = await admin.get(`/api/agents/tasks/${taskRef}/evidence`);
        console.error("evidence", found.status(), await found.text());
        throw error;
      });
    await picturesDrawn(page);
    const proofUrl = new URL(page.url());
    assert.equal(proofUrl.pathname, `/agents/space/${spaceId}/artifacts/${proofId}`);
    assert.equal(proofUrl.searchParams.get("task"), taskRef);
    const accept = page.locator(`button[data-action="accept-task"]`);
    await accept.waitFor();
    await page.screenshot({ path: join(shots, "2-proof-window.png") });
    await page.screenshot({ path: join(shots, "3-proof-window-full.png"), fullPage: true });
    await page.setViewportSize({ width: 390, height: 844 });
    await page.screenshot({ path: join(shots, "4-proof-phone.png"), fullPage: true });
    await page.setViewportSize({ width: 1280, height: 800 });

    // 7. A reply reaches the agent that published the proof.
    await page.locator('button[data-action="recipe-choice"]').first().click();
    const received = await until("the reply in the agent's pane", () => {
      const text = existsSync(receivedFile) ? readFileSync(receivedFile, "utf8") : "";
      return text.includes("Looks right") ? text : "";
    });
    await page.getByText("Sent", { exact: false }).first().waitFor();
    await page
      .locator('[data-recipe-choice="true"]')
      .screenshot({ path: join(shots, "5-reply-sent.png") });

    // 8. The hostile recipe, opened from the Artifacts tab.
    await page.goto(`${origin}/agents/space/${spaceId}`, { waitUntil: "domcontentloaded" });
    await page.locator('button[data-tab="artifacts"]').click({ timeout: 30_000 });
    await page.getByText("Hostile recipe check").first().click();
    await page.waitForSelector(`[data-artifact-view="${hostileId}"] h2`, { timeout: 30_000 });
    await delay(1000);
    const hostile = await page.locator(`[data-artifact-view="${hostileId}"]`).evaluate((view) => ({
      scripts: view.querySelectorAll("script").length,
      links: [...view.querySelectorAll("a[href]")].map((a) => a.getAttribute("href")),
      shownAsText: view.textContent?.includes("<script>alert(1)</script>") ?? false,
      drawnPictures: [...view.querySelectorAll("img")].filter((i) => i.naturalWidth > 0).length
    }));
    assert.equal(hostile.scripts, 0, "no script element");
    assert.equal(hostile.shownAsText, true, "script tags drawn as text");
    assert(!hostile.links.some((h) => h?.startsWith("javascript:")), "no javascript link");
    assert.equal(hostile.drawnPictures, 0, "renamed SVG is not drawn");
    assert.deepEqual(dialogs, [], "nothing ran");
    await page.screenshot({ path: join(shots, "6-hostile-recipe.png"), fullPage: true });

    // 9. The same refusals asked of the server directly, through the real herdr service.
    const files = (id: string, name: string) =>
      `/api/agents/artifacts/${id}/versions/1/files/${name}`;
    const statuses = {
      renamedSvg: (await admin.get(files(hostileId, "renamed.png"))).status(),
      dotDot: (await admin.get(files(proofId, "..%2Frecipe.json"))).status(),
      encodedDotDot: (await admin.get(files(proofId, "%2E%2E%2Fboard.png"))).status(),
      realPicture: (await admin.get(files(proofId, "board.png"))).status(),
      otherAccountRecipe: (await other.get(`/api/agents/artifacts/${proofId}/versions/1`)).status(),
      otherAccountPicture: (await other.get(files(proofId, "board.png"))).status()
    };
    assert.deepEqual(statuses, {
      renamedSvg: 415,
      dotDot: 400,
      encodedDotDot: 400,
      realPicture: 200,
      otherAccountRecipe: 403,
      otherAccountPicture: 403
    });

    // 10. Back through the board's Proof button, then Accept beside the proof.
    await page.goto(`${origin}/agents/space/${spaceId}`, { waitUntil: "domcontentloaded" });
    await proofButton.click({ timeout: 30_000 });
    await page.waitForSelector(`[data-artifact-view="${proofId}"]`, { timeout: 30_000 });
    assert.equal(taskState(), "ready");
    await accept.click();
    await until("the task store to show done", () => taskState() === "done");
    await accept.waitFor({ state: "detached" });
    await page.screenshot({ path: join(shots, "7-proof-after-accept.png") });

    // The server log holds none of the reply, the recipe or the task's words.
    const log = readFileSync(serverLog, "utf8");
    for (const private_ of ["Looks right", "Does this proof look right", "alert(1)"]) {
      assert(!log.includes(private_), `server log holds private text: ${private_}`);
    }

    console.log(
      JSON.stringify(
        {
          proof: "JS-807 artifact and proof viewer",
          taskRef,
          proofPath: proofUrl.pathname + proofUrl.search,
          agentReceived: received.trim().split("\n"),
          hostile,
          statuses,
          taskStateAfterAccept: taskState()
        },
        null,
        2
      )
    );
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
  if (!process.env.ART_KEEP_SCRATCH) rmSync(out, { recursive: true, force: true });
  rmSync(scratchRuntime, { recursive: true, force: true });
}
