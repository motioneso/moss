/**
 * Live proof that a queued voice request makes the owner's drawer runner answer in their Main
 * thread. Real moss-server, real sign-in, real database and job queue, the real runner and a
 * stand-in agent. The request row and its job are written the way the Meetings hand-off writes
 * them. No request interception.
 *
 * CHAT_VOICE_CONTROL=no-runner starts the server without a chat runner, so the row must fail.
 * CHAT_VOICE_CONTROL=double-reply and detector make a check run against the wrong thing, so it
 * must be seen failing.
 */
import assert from "node:assert/strict";
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import {
  appendFileSync,
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  readFileSync,
  rmSync,
  writeFileSync
} from "node:fs";
import { createHash } from "node:crypto";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import pg from "pg";
import { chromium, expect as pwExpect, request, type Page } from "@playwright/test";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

const expect = pwExpect.configure({ timeout: 45_000 });
assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use verify-gate");
const target = process.env.CARGO_TARGET_DIR!;
const dist = process.env.CHAT_SAVED_DIST!;
const out = process.env.CHAT_SAVED_OUT!;
const control = process.env.CHAT_VOICE_CONTROL ?? "";
const tag = control || "real";
const server = process.env.CHAT_SAVED_SERVER ?? join(dist, "moss-server");
mkdirSync(out, { recursive: true });
const root = join(out, `voice-${tag}`);
const runnerDir = mkdtempSync(
  join(process.env.CHAT_SAVED_RUNNER_BASE ?? "/mnt/unity-nvme2/work", "jr-")
);
rmSync(root, { recursive: true, force: true });
mkdirSync(root, { recursive: true, mode: 0o700 });
const urls = getMossDatabaseUrls();
const password = "temporary-chat-voice-password-not-a-real-secret-1";
const aiKey = "cd".repeat(32);
const results = join(out, `results-voice-${tag}.txt`);
writeFileSync(results, "");
const note = (line: string) => {
  console.log(line);
  appendFileSync(results, `${line}\n`);
};

function claim(what: string): string {
  const r = spawnSync("devports", ["claim", `${what}-${process.pid}`], { encoding: "utf8" });
  assert.equal(r.status, 0, "devports claim");
  return r.stdout.trim();
}
const port = claim("chat-voice");
const origin = `https://localhost:${port}`;
let current: ChildProcess | undefined;
let runner: ChildProcess | undefined;

const zone = "America/New_York";
const notesBase = join(root, "notes");

try {
  const cert = spawnSync(
    join(target, "debug/moss-network"),
    ["local-certificate", join(root, "tls"), origin],
    { stdio: "ignore" }
  );
  assert.equal(cert.status, 0, "certificate");
  writeFileSync(
    join(root, "credentials.json"),
    JSON.stringify({
      app_url: urls.app,
      auth_url: urls.auth,
      auth_secret: "temporary-disposable-chat-archive-signing-secret-1",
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
  const api = await request.newContext({ ignoreHTTPSErrors: true });
  const log = (name: string) => openSync(join(root, name), "a") as number;
  async function start(withModules: boolean) {
    const args = ["--network", join(root, "network.json"), "--web", join(dist, "web")];
    if (control !== "no-runner") args.push("--runner", runnerDir);
    if (withModules) args.push("--modules", join(root, "modules.json"));
    // The module installer asks the database program for its install address. This disposable
    // database has no such program, so a stand-in prints the gate database's address.
    const dbProgram = join(root, "moss-db-stand-in.sh");
    writeFileSync(
      dbProgram,
      `#!/bin/sh\necho '${JSON.stringify({ install_url: urls.bootstrap })}'\n`,
      { mode: 0o700 }
    );
    current = spawn(server, args, {
      stdio: ["ignore", "ignore", log("server.log")],
      env: { ...process.env, MOSS_DB_PROGRAM: dbProgram }
    });
    const until = Date.now() + 60_000;
    for (;;) {
      assert(current.exitCode === null, "server exited at start");
      const r = await api.get(`${origin}/api/hello`).catch(() => null);
      if (r?.ok()) break;
      assert(Date.now() < until, "server start deadline");
      await delay(200);
    }
    if (withModules) {
      const ready = Date.now() + 300_000;
      while (!readFileSync(join(root, "server.log"), "utf8").includes("module host is running")) {
        assert(Date.now() < ready, "module host never came up");
        await delay(1000);
      }
    }
  }
  async function stop() {
    const proc = current!;
    const done = new Promise((r) => proc.once("exit", r));
    proc.kill("SIGTERM");
    await Promise.race([done, delay(15_000)]);
    assert(proc.exitCode !== null || proc.signalCode !== null, "server stopped");
  }
  const db = new pg.Client({ connectionString: urls.bootstrap });
  await db.connect();

  // Three accounts. A is made through the real sign-up; B and C copy A's password hash.
  await start(false);
  const emails = {
    A: `owner-${process.pid}@example.test`,
    B: `second-${process.pid}@example.test`,
    C: `quiet-${process.pid}@example.test`
  };
  const up = await api.post(`${origin}/api/auth/sign-up/email`, {
    headers: { origin },
    data: { name: "Proof owner", email: emails.A, password }
  });
  assert.equal(up.status(), 200, "first account created through the real sign-up");
  const id: Record<"A" | "B" | "C", string> = {
    A: (await db.query("SELECT id FROM app.users WHERE email=$1", [emails.A])).rows[0].id,
    B: (await db.query("SELECT gen_random_uuid() AS id")).rows[0].id,
    C: (await db.query("SELECT gen_random_uuid() AS id")).rows[0].id
  };
  for (const who of ["B", "C"] as const) {
    await db.query(
      "INSERT INTO app.users (id, name, email, email_verified, created_at, updated_at, is_instance_admin, status) VALUES ($1,$3,$2,false,now(),now(),false,'active')",
      [id[who], emails[who], `Proof ${who}`]
    );
    await db.query(
      "INSERT INTO app.auth_accounts (id, account_id, provider_id, user_id, password, created_at, updated_at) SELECT gen_random_uuid(), $1::uuid::text, 'credential', $1::uuid, password, now(), now() FROM app.auth_accounts WHERE user_id=$2::uuid AND provider_id='credential'",
      [id[who], id.A]
    );
  }
  await stop();

  // The job queue tables, and the account settings: archiving on or off, the zone and the
  // linked notes folder inside the account's allowed root.
  await db.query(
    readFileSync(join(process.cwd(), "rust-spike/platform/jobs/sql/0001_queue.sql"), "utf8")
  );
  const vault = (who: "A" | "B" | "C") => join(notesBase, id[who], "vault");
  const setPref = (who: "A" | "B" | "C", key: string, value: unknown) =>
    db.query("INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES($1,$2,$3::jsonb)", [
      id[who],
      key,
      JSON.stringify(value)
    ]);
  for (const who of ["A", "B", "C"] as const) {
    mkdirSync(vault(who), { recursive: true, mode: 0o700 });
    await setPref(who, "notes-source-path", vault(who));
    await setPref(who, "locale", { timezone: zone, region: "en-US", dateFormat: "12" });
    const on = who !== "C" || control === "setting-on";
    if (on) await setPref(who, "chat-archive.enabled", true);
  }
  mkdirSync(join(root, "data"), { recursive: true, mode: 0o700 });
  writeFileSync(
    join(root, "modules.json"),
    JSON.stringify({
      data: join(root, "data"),
      admin_user_id: id.A,
      migrations_url: urls.bootstrap,
      producer_url: urls.app,
      worker_url: urls.worker,
      connector_key: "ab".repeat(32),
      ai_key: aiKey,
      notes_base: notesBase
    }),
    { mode: 0o600 }
  );

  // The day's file name, in the owner's zone, and B's pre-existing person-written file.
  const today = () =>
    new Intl.DateTimeFormat("en-CA", { timeZone: zone, dateStyle: "short" }).format(new Date());
  const day = today();
  const folder = (who: "A" | "B" | "C") => join(vault(who), "Moss", "Chats");
  const personText = "PERSON-OWN-NOTE-B: written by a person, not by Moss.\n";
  mkdirSync(folder("B"), { recursive: true });
  writeFileSync(join(folder("B"), `${day}.md`), personText);

  // The runner, with the stand-in agent program for all three accounts.
  const stand = join(process.cwd(), "rust-spike/shell/tools/chat_saved_stand_in_agent.py");
  chmodSync(stand, 0o755);
  mkdirSync(runnerDir, { recursive: true, mode: 0o700 });
  const account = (who: "A" | "B" | "C") => {
    mkdirSync(join(root, `signin-${who}`), { recursive: true, mode: 0o700 });
    return {
      kind: "claude",
      program: stand,
      sign_in_home: join(root, `signin-${who}`),
      person_home: false,
      model: null
    };
  };
  writeFileSync(
    join(root, "runner.json"),
    JSON.stringify({
      root: runnerDir,
      gateway_bin: join(target, "debug/moss-tool-gateway"),
      confine_bin: null,
      accounts: { [id.A]: account("A"), [id.B]: account("B"), [id.C]: account("C") }
    }),
    { mode: 0o600 }
  );
  if (control !== "no-runner")
    runner = spawn(join(target, "debug/moss-runner"), [join(root, "runner.json")], {
      stdio: ["ignore", "ignore", log("runner.log")]
    });
  if (control !== "no-runner") {
    for (let i = 0; i < 100 && !existsSync(join(runnerDir, "runner.sock")); i++) await delay(200);
    assert(existsSync(join(runnerDir, "runner.sock")), "runner socket");
  }
  await start(true);

  const browser = await chromium.launch({
    headless: true,
    args: ["--no-sandbox", "--force-prefers-reduced-motion"]
  });
  const pageFor = async (who: "A" | "B" | "C"): Promise<Page> => {
    const context = await browser.newContext({
      ignoreHTTPSErrors: true,
      viewport: { width: 1200, height: 800 },
      reducedMotion: "reduce"
    });
    const r = await context.request.post(`${origin}/api/auth/sign-in/email`, {
      headers: { origin },
      data: { email: emails[who], password }
    });
    assert.equal(r.status(), 200, `real sign-in for ${who}`);
    const p = await context.newPage();
    p.on("pageerror", (e) => console.log(`BROWSER ERROR ${who}: ${String(e).slice(0, 300)}`));
    await p.goto(`${origin}/`);
    if (
      !(await p
        .getByRole("button", { name: "Open conversations" })
        .isVisible()
        .catch(() => false))
    ) {
      await p.getByRole("button", { name: /^Chat with/ }).click();
    }
    await expect(p.getByRole("button", { name: "Open conversations" })).toBeVisible();
    return p;
  };
  const waitFor = async (what: string, ok: () => Promise<boolean>, ms = 90_000) => {
    const until = Date.now() + ms;
    while (!(await ok())) {
      assert(Date.now() < until, `timed out waiting for ${what}`);
      await delay(500);
    }
  };

  // The real hand-off is a Meetings call. Here the request row and its queued job are written
  // the way the hand-off writes them, so the proof covers the job, the runner and the saved reply.
  const mainOf = async (who: "A" | "B") => {
    const found = await db.query(
      "SELECT id FROM app.chat_threads WHERE owner_user_id=$1 AND is_main",
      [id[who]]
    );
    if (found.rows[0]) return found.rows[0].id as string;
    // Without a runner the drawer never opens, so Main is created the way the store creates it.
    return (
      await db.query(
        "INSERT INTO app.chat_threads (id, owner_user_id, title, incognito, surface, is_main, last_active_at) VALUES (gen_random_uuid(), $1, 'Main', false, 'drawer', true, to_timestamp(0)) RETURNING id",
        [id[who]]
      )
    ).rows[0].id as string;
  };
  const plant = async (who: "A" | "B", recording: string, transcript: string) => {
    const thread = await mainOf(who);
    const rid = (await db.query("SELECT gen_random_uuid() AS g")).rows[0].g as string;
    await db.query(
      `INSERT INTO app.chat_voice_requests (id, owner_user_id, thread_id, source_device_id, recording_id, fingerprint, transcript_revision,
         transcript, captured_at, automatic, turn_id, user_message_id, assistant_message_id, state)
       VALUES ($1,$2,$3,'ring-proof',$4,$5,1,$6,now(),true,gen_random_uuid(),gen_random_uuid(),gen_random_uuid(),'queued')`,
      [rid, id[who], thread, recording, "ab".repeat(32), transcript]
    );
    return { rid, thread };
  };
  const manifest = "sha256:" + createHash("sha256").update("moss-host-jobs").digest("hex");
  const queueJob = (who: "A" | "B", rid: string) =>
    db.query(
      `INSERT INTO moss_queue.jobs (id, actor_user_id, queue, idempotency_key, payload, state, run_at, attempts, retry_limit,
         retry_delay_seconds, retry_backoff, lease_seconds)
       VALUES (gen_random_uuid(), $1, 'chat.voice-request', gen_random_uuid(), $2::jsonb, 'pending', now(), 0, 100, 60, false, 960)`,
      [
        id[who],
        JSON.stringify({
          actorUserId: id[who],
          moduleId: "chat",
          jobKind: "chat.voice-request",
          manifestHash: manifest,
          params: { resourceId: rid, waited: 0 }
        })
      ]
    );
  const stateOf = async (rid: string) =>
    (await db.query("SELECT state FROM app.chat_voice_requests WHERE id=$1", [rid])).rows[0].state;
  const messages = async (thread: string) =>
    (
      await db.query(
        "SELECT id, role, body FROM app.chat_messages WHERE thread_id=$1 ORDER BY created_at, id",
        [thread]
      )
    ).rows as { id: string; role: string; body: string }[];
  const failingAfter = async (label: string, check: () => Promise<void>) => {
    let failed = false;
    try {
      await check();
    } catch {
      failed = true;
    }
    assert(failed, `control: ${label} should have failed`);
    note(`CONTROL OBSERVED FAILING: ${label}`);
  };

  const pageA = await pageFor("A");
  const pageB = await pageFor("B");
  void pageB;

  // One recording becomes one reply in the owner's Main thread, on the reserved messages.
  const one = await plant("A", "rec-one", "VOICE-A-ONE remind me about the dentist");
  const reserved = (
    await db.query(
      "SELECT user_message_id AS u, assistant_message_id AS a FROM app.chat_voice_requests WHERE id=$1",
      [one.rid]
    )
  ).rows[0] as { u: string; a: string };
  await queueJob("A", one.rid);
  const reply = async () => {
    await waitFor(
      "A's request to be replied",
      async () => (await stateOf(one.rid)) === "replied",
      60_000
    );
  };
  if (control === "no-runner") {
    await failingAfter("with no chat runner connected, the request reaches replied", reply);
    const rows = await messages(one.thread);
    assert.equal(rows.length, 0, "no reply was invented");
    note(`DONE ${tag}`);
  } else {
    await reply();
    const rows = await messages(one.thread);
    assert.equal(rows.length, 2, `one question and one reply, saw ${rows.length}`);
    assert.equal(rows[0].id, reserved.u, "question saved on the reserved message");
    assert.equal(rows[1].id, reserved.a, "reply saved on the reserved message");
    assert(
      rows[0].body.includes("VOICE-A-ONE") && rows[1].body.startsWith("Stand-in reply"),
      "words"
    );
    const payloads = JSON.stringify(
      (await db.query("SELECT payload FROM moss_queue.jobs WHERE queue='chat.voice-request'")).rows
    );
    assert(!payloads.includes("VOICE-A-ONE"), "the job payload holds no transcript text");
    note(
      "PASS one voice recording made one reply in the owner's Main thread, on the reserved messages"
    );
    await pageA.reload();
    if (
      !(await pageA
        .getByRole("button", { name: "Open conversations" })
        .isVisible()
        .catch(() => false))
    ) {
      await pageA.getByRole("button", { name: /^Chat with/ }).click();
    }
    await expect(pageA.getByText(/Stand-in reply/).last()).toBeVisible();

    // A retry while the first is still being handled makes no second reply.
    const two = await plant("A", "rec-two", "VOICE-A-TWO what is on today");
    await queueJob("A", two.rid);
    await queueJob("A", two.rid);
    await queueJob("A", two.rid);
    await waitFor(
      "A's second request to be replied",
      async () => (await stateOf(two.rid)) === "replied",
      60_000
    );
    await delay(8000);
    const after = (await messages(two.thread)).filter((m) => m.role === "assistant");
    assert.equal(after.length, 2, `two replies in all (one per recording), saw ${after.length}`);
    note("PASS three jobs for one recording made one reply");
    if (control === "double-reply") {
      await failingAfter("the 'three jobs, one reply' row against a count of three", async () =>
        assert.equal(after.length, 3, "three replies")
      );
    }

    // The other account's Main stays empty.
    const bRows = await messages(await mainOf("B"));
    if (control === "detector") {
      await failingAfter("the 'second account empty' row run on the owner's thread", async () =>
        assert.equal((await messages(one.thread)).length, 0, "empty")
      );
    } else {
      assert.equal(bRows.length, 0, "the second account's Main has no messages");
      note("PASS the second account's Main thread stayed empty");
    }
    note(`DONE ${tag}`);
  }
  await browser.close();
  await db.end();
} finally {
  current?.kill("SIGTERM");
  runner?.kill("SIGTERM");
  rmSync(runnerDir, { recursive: true, force: true });
  spawnSync("devports", ["release", port]);
}
