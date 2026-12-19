/**
 * Moss harness stage 1 P4 live proof on a scratch Moss instance and an isolated scratch herdr
 * service (scratch HOME, XDG_RUNTIME_DIR, XDG_STATE_HOME, XDG_CONFIG_HOME, TMUX_TMPDIR,
 * SHEPHERDR_DATA, claimed devports, SHEPHERDR_WEB=off). Never connects to the live herdr service,
 * real spaces, live dev DB, or prod.
 *
 * Run only through scripts/run-gate.sh (`JARVIS_GATE_RUN=1`):
 *   P4_SERVER=<built moss-server> P4_OUT=<scratch dir> scripts/run-gate.sh start --gate test:rust-agents-p4-live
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
import { request } from "@playwright/test";
import pg from "pg";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use scripts/run-gate.sh");

const realHome = process.env.HOME!;
assert(realHome, "HOME must be set");
const serverBinary = process.env.P4_SERVER!;
assert(serverBinary && existsSync(serverBinary), "P4_SERVER must point to built moss-server");
const base = process.env.P4_OUT!;
assert(base, "P4_OUT must point to a scratch folder");
const shepherdrEntry =
  process.env.SHEPHERDR_SERVICE ||
  join(realHome, ".local", "share", "shepherdr", "service", "main.ts");
assert(existsSync(shepherdrEntry), `shepherdr service entry not found at ${shepherdrEntry}`);

mkdirSync(base, { recursive: true });
const out = mkdtempSync(join(base, "p4-live-"));

let mossPort = "";
let herdrPort = "";
const scratchHome = join(out, "home");
const scratchRuntime = join(out, "runtime");
const scratchState = join(out, "state");
const scratchConfig = join(scratchHome, ".config");
const scratchTmux = join(out, "tmux");
const scratchShepherdrData = join(out, "shepherdr");
const scratchBin = join(out, "bin");
const scratchLocalBin = join(scratchHome, ".local", "bin");
const scratchSpaceDir = join(scratchHome, "scratch-space");
const scratchWeb = join(out, "web");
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
  scratchWeb,
  mossData,
  join(scratchConfig, "herdr-core", "templates")
]) {
  mkdirSync(dir, { recursive: true });
}
chmodSync(scratchRuntime, 0o700);
chmodSync(scratchShepherdrData, 0o700);
writeFileSync(join(scratchWeb, "index.html"), "<!doctype html><title>Moss P4</title>");

// Pass-through herdr-deafen inside scratch HOME so coordinatorCommand execs our scratch agent.
writeFileSync(
  join(scratchLocalBin, "herdr-deafen"),
  '#!/bin/sh\nif [ "$1" = "run" ] && [ "$2" = "--" ]; then shift 2; fi\nexec "$@"\n',
  { mode: 0o755 }
);

// Scratch coordinator agent named "claude" so herdr's ChatReader locates its session log
// under the scratch HOME without calling any external model API.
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

append_turn("assistant", "Scratch coordinator ready.")
sys.stdout.write("Scratch coordinator ready.\\n")
sys.stdout.flush()

ansi = re.compile(r"\\x1b\\[[0-9;?]*[a-zA-Z~]")
while True:
    line = sys.stdin.readline()
    if not line:
        break
    text = ansi.sub("", line).strip()
    if not text:
        continue
    append_turn("user", text)
    append_turn("assistant", f"Received: {text}")
    sys.stdout.write(f"Received: {text}\\n")
    sys.stdout.flush()
`,
  { mode: 0o755 }
);

const templateBody = `---
name: assistant
description: Scratch coordinator for P4 live proof
command: exec ${scratchClaudePath}
---
`;
writeFileSync(join(scratchConfig, "herdr-core", "templates", "assistant.md"), templateBody);

// Fully isolated env for scratch herdr-core & scratch shepherdr: no shared sockets, tmux, or state.
const isolatedHerdrEnv: NodeJS.ProcessEnv = {
  PATH: `${scratchBin}:${process.env.PATH ?? ""}`,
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
let anonymous: Awaited<ReturnType<typeof request.newContext>> | undefined;

try {
  mossPort = execFileSync("devports", ["claim", "js-f158-moss"], { encoding: "utf8" }).trim();
  herdrPort = execFileSync("devports", ["claim", "js-f158-herdr"], { encoding: "utf8" }).trim();
  isolatedHerdrEnv.SHEPHERDR_PORT = herdrPort;
  const origin = `https://localhost:${mossPort}`;
  admin = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
  anonymous = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
  // 1. Start isolated scratch herdr-core daemon.
  execFileSync("hc", ["server", "start"], { env: isolatedHerdrEnv, stdio: "ignore" });

  // 2. Start isolated scratch shepherdr service (real service code, web off, claimed port).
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
          // retry until ready
        }
      }
    }
    await delay(250);
  }
  assert(token, "scratch shepherdr did not become ready");

  // 3. Create ONE scratch space (which starts its scratch coordinator in isolated herdr-core).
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
  const createdSpace = JSON.parse(spText) as { place: string };
  const spaceId = createdSpace.place;
  assert(spaceId, "expected scratch space id");

  // Wait for scratch coordinator terminal to appear in isolated hc ls.
  let coordTermId = "";
  for (let i = 0; i < 40; i++) {
    const lsRaw = execFileSync("hc", ["ls", "--json"], {
      env: isolatedHerdrEnv,
      encoding: "utf8"
    });
    type TermEntry = { id?: string; address?: string; state?: string };
    const parsed = JSON.parse(lsRaw) as { terminals?: TermEntry[] } | TermEntry[];
    const list = Array.isArray(parsed) ? parsed : (parsed.terminals ?? []);
    for (const term of list) {
      const addr = term.address ?? term.id ?? "";
      if (!addr || term.state !== "live") continue;
      const detail = JSON.parse(
        execFileSync("hc", ["get", addr, "--json"], {
          env: isolatedHerdrEnv,
          encoding: "utf8"
        })
      ) as { labels?: Record<string, string> };
      if (detail.labels?.["herdr.coordinator.space"] === spaceId) {
        coordTermId = addr;
        break;
      }
    }
    if (coordTermId) break;
    await delay(250);
  }
  assert(coordTermId, "scratch coordinator terminal did not appear");

  // 4. Write small hand-made export file inside the scratch space folder.
  mkdirSync(join(scratchSpaceDir, ".moss"), { recursive: true });
  const exportLines = [
    JSON.stringify({
      type: "header",
      format: "moss-coordinator-export",
      version: 1,
      space: spaceId,
      coordinator: "scratch-coord",
      written_at: "2026-12-18T12:00:00Z"
    }),
    JSON.stringify({
      type: "chat",
      id: "hist-coord-1",
      title: "Earlier scratch coordinator session",
      started_at: "2026-12-10T08:00:00Z"
    }),
    JSON.stringify({
      type: "chat",
      id: "hist-task-1",
      title: "Earlier scratch task session",
      started_at: "2026-12-11T08:00:00Z",
      task: "SC-1"
    }),
    JSON.stringify({
      type: "turn",
      chat: "hist-coord-1",
      id: "t1",
      at: "2026-12-10T08:01:00Z",
      who: "you",
      text: "Scratch export turn one"
    }),
    JSON.stringify({
      type: "turn",
      chat: "hist-coord-1",
      id: "t2",
      at: "2026-12-10T08:02:00Z",
      who: "agent",
      text: "Scratch export turn two"
    }),
    JSON.stringify({
      type: "turn",
      chat: "hist-task-1",
      id: "t3",
      at: "2026-12-11T08:05:00Z",
      who: "agent",
      text: "Scratch task export turn"
    }),
    JSON.stringify({
      type: "note",
      id: "keep-existing",
      title: "Existing note",
      written_at: "2026-12-11T09:00:00Z",
      body: "Must not overwrite"
    }),
    JSON.stringify({
      type: "note",
      id: "imported-note",
      title: "Scratch Decision",
      written_at: "2026-12-11T09:10:00Z",
      body: "Imported cleanly from scratch export."
    }),
    JSON.stringify({ type: "future_unknown_type", note: "skip me" })
  ].join("\n");
  writeFileSync(join(scratchSpaceDir, ".moss", "coordinator-export.jsonl"), exportLines);

  // 5. Configure and start real scratch moss-server pointed at the throwaway gate DB & scratch shepherdr.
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
      auth_secret: "disposable-p4-live-signing-secret",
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

  // Ensure moss_queue schema exists on the fresh throwaway DB (matching host-jobs tests).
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
    ["serve", "--instance", out, "--web", scratchWeb, "--modules", modulesFile],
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
      // retry until ready
    }
    await delay(250);
  }

  const headers = { origin };
  const signup = await admin.post("/api/auth/sign-up/email", {
    headers,
    data: {
      email: "p4-live-admin@example.test",
      name: "P4 Live Admin",
      password: "temporary-p4-live-password-123"
    }
  });
  assert.equal(signup.status(), 200, "admin sign-up");
  const adminId = ((await signup.json()) as { user: { id: string } }).user.id;

  // Link Moss to the isolated scratch shepherdr.
  const linkResp = await admin.post("/api/agents/link", { headers });
  assert.equal(linkResp.status(), 200, `POST /api/agents/link failed: ${await linkResp.text()}`);
  const linkJson = (await linkResp.json()) as { linked: boolean };
  assert.equal(linkJson.linked, true);

  // Confirm overview shows ONLY our 1 scratch space.
  const ovResp = await admin.get("/api/agents/overview", { headers });
  assert.equal(ovResp.status(), 200);
  const ovJson = (await ovResp.json()) as {
    reachable: boolean;
    spaces: Array<{ id: string; name: string; coordinator: string | null }>;
  };
  assert.equal(ovJson.reachable, true);
  assert.equal(
    ovJson.spaces.length,
    1,
    `expected exactly 1 scratch space, got ${ovJson.spaces.length}`
  );
  assert.equal(ovJson.spaces[0]!.id, spaceId);

  // Give the background chat keeper a brief moment to register its initial watch.
  await delay(1000);

  // 6. Proof A: write a line to the scratch coordinator through isolated scratch shepherdr
  //    (the same /api/action send path herdr's window uses), and confirm it lands in
  //    GET /api/agents/threads/{id}/messages within 10 seconds.
  const marker = `scratch-p4-line-${randomUUID().slice(0, 8)}`;
  const coordChatKey = ovJson.spaces[0]!.coordinator!;
  assert(coordChatKey, "expected coordinator chat key on scratch space");
  const sendResp = await fetch(`http://127.0.0.1:${herdrPort}/api/action`, {
    method: "POST",
    headers: {
      Authorization: `Bearer ${token}`,
      "Content-Type": "application/json"
    },
    body: JSON.stringify({ type: "send", chat: coordChatKey, text: marker })
  });
  const sendBody = await sendResp.text();
  assert.equal(sendResp.status, 200, `scratch shepherdr send failed: ${sendBody}`);
  const sentAt = Date.now();

  let keepElapsedMs = -1;
  let keptMessageCount = 0;
  let coordThreadId = "";
  while (Date.now() - sentAt < 10_000) {
    const tRow = await root.query<{ thread_id: string }>(
      `SELECT thread_id FROM app.agent_threads
       WHERE owner_user_id = $1 AND space_id = $2 AND kind = 'coordinator'`,
      [adminId, spaceId]
    );
    if (tRow.rows.length > 0) {
      coordThreadId = tRow.rows[0]!.thread_id;
      const msgResp = await admin.get(`/api/agents/threads/${coordThreadId}/messages`, { headers });
      if (msgResp.status() === 200) {
        const msgJson = (await msgResp.json()) as {
          messages: Array<{ body: string; sender: string }>;
        };
        if (msgJson.messages.some((m) => m.body.includes(marker))) {
          keepElapsedMs = Date.now() - sentAt;
          keptMessageCount = msgJson.messages.length;
          break;
        }
      }
    }
    await delay(250);
  }
  if (!(keepElapsedMs >= 0 && keepElapsedMs < 10_000)) {
    const jobs = await root.query("SELECT queue, state, failure_code FROM moss_queue.jobs");
    const threads = await root.query("SELECT thread_id, chat_key, kind FROM app.agent_threads");
    const msgs = await root.query("SELECT id, body FROM app.chat_messages");
    const termDetail = execFileSync("hc", ["get", coordTermId, "--json"], {
      env: isolatedHerdrEnv,
      encoding: "utf8"
    });
    console.error("DIAG jobs:", JSON.stringify(jobs.rows));
    console.error("DIAG threads:", JSON.stringify(threads.rows));
    console.error("DIAG msgs:", msgs.rows.length);
    console.error("DIAG term:", termDetail);
  }
  assert(
    keepElapsedMs >= 0 && keepElapsedMs < 10_000,
    `scratch coordinator line did not appear in GET /api/agents/threads/{id}/messages within 10s`
  );

  // 7. Proof B: pre-seed an existing note in the scratch owner's private vault, then run
  //    POST /api/agents/import ({ import_notes: true }) and verify counts + non-overwrite.
  const existingNoteDir = join(mossData, "vault", "private", adminId, "Agents", spaceId);
  mkdirSync(existingNoteDir, { recursive: true, mode: 0o700 });
  const existingNotePath = join(existingNoteDir, "keep-existing.md");
  writeFileSync(existingNotePath, "Original user edit preserved\n", { mode: 0o600 });

  const startImport = await admin.post("/api/agents/import", {
    headers,
    data: { import_notes: true }
  });
  assert.equal(
    startImport.status(),
    202,
    `POST /api/agents/import failed: ${await startImport.text()}`
  );

  let finalRun: { state: string; counts: Record<string, unknown> } | null = null;
  for (let i = 0; i < 80; i++) {
    const stResp = await admin.get("/api/agents/import", { headers });
    assert.equal(stResp.status(), 200);
    const stJson = (await stResp.json()) as {
      run: { state: string; counts: Record<string, unknown> } | null;
    };
    if (stJson.run && (stJson.run.state === "done" || stJson.run.state === "failed")) {
      finalRun = stJson.run;
      break;
    }
    await delay(250);
  }
  assert(finalRun, "import run did not finish");
  assert.equal(finalRun.state, "done", `expected import done, got ${JSON.stringify(finalRun)}`);
  assert.equal(finalRun.counts.spaces_seen, 1);
  assert.equal(finalRun.counts.export_chats, 2);
  assert.equal(finalRun.counts.export_turns_imported, 3);
  assert.equal(finalRun.counts.notes_imported, 1);
  assert.equal(finalRun.counts.notes_skipped_existing, 1);
  assert.equal(finalRun.counts.skipped_unknown_type, 1);

  // Verify existing note untouched and fresh note written.
  assert.equal(readFileSync(existingNotePath, "utf8"), "Original user edit preserved\n");
  const importedNotePath = join(existingNoteDir, "imported-note.md");
  assert(existsSync(importedNotePath), "imported note file must exist in vault");

  console.log(
    JSON.stringify(
      {
        proof: "p4-live-scratch-herdr",
        isolation:
          "scratch herdr-core + scratch shepherdr (web=off, claimed devport) + throwaway gate DB",
        keep_chat_pass: true,
        keep_chat_elapsed_ms: keepElapsedMs,
        keep_chat_messages_stored: keptMessageCount,
        import_pass: true,
        import_state: finalRun.state,
        import_counts: {
          spaces_seen: finalRun.counts.spaces_seen,
          chats_queued: finalRun.counts.chats_queued,
          export_chats: finalRun.counts.export_chats,
          export_turns_imported: finalRun.counts.export_turns_imported,
          notes_imported: finalRun.counts.notes_imported,
          notes_skipped_existing: finalRun.counts.notes_skipped_existing,
          skipped_unknown_type: finalRun.counts.skipped_unknown_type
        },
        existing_note_preserved: true,
        new_note_written: true
      },
      null,
      2
    )
  );
} finally {
  if (mossProc && mossProc.exitCode === null) {
    mossProc.kill("SIGTERM");
    await delay(300);
    if (mossProc.exitCode === null) mossProc.kill("SIGKILL");
  }
  if (shepherdrProc && shepherdrProc.exitCode === null) {
    shepherdrProc.kill("SIGTERM");
    await delay(300);
    if (shepherdrProc.exitCode === null) shepherdrProc.kill("SIGKILL");
  }
  try {
    execFileSync("hc", ["server", "stop"], { env: isolatedHerdrEnv, stdio: "ignore" });
  } catch {
    // ignore cleanup error
  }
  if (rootConnected) {
    await root.end().catch(() => {});
  }
  await admin?.dispose().catch(() => {});
  await anonymous?.dispose().catch(() => {});
  for (const p of [mossPort, herdrPort].filter(Boolean)) {
    try {
      execFileSync("devports", ["release", p], { stdio: "ignore" });
    } catch {
      // ignore cleanup error
    }
  }
  rmSync(out, { recursive: true, force: true });
}
