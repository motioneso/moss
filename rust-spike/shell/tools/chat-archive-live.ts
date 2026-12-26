/**
 * Live proof that a saved drawer reply queues chat.archive-day and that the job writes the day's
 * chat into the owner's linked notes folder. Real moss-server, real sign-in, real database, job
 * queue and Notes module, and a stand-in agent behind the real runner. No request interception.
 *
 * Three accounts. A has archiving on and writes a plain day file. B has archiving on and already
 * holds a file of the same name that a person wrote. C has archiving off.
 * CHAT_ARCHIVE_CONTROL=setting-on turns C's setting on and expects the "no job for C" row to fail.
 * CHAT_ARCHIVE_CONTROL=detector runs the word check against B's own file to show it can see words.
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
  readdirSync,
  rmSync,
  writeFileSync
} from "node:fs";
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
const control = process.env.CHAT_ARCHIVE_CONTROL ?? "";
const tag = control || "real";
const server = process.env.CHAT_SAVED_SERVER ?? join(dist, "moss-server");
mkdirSync(out, { recursive: true });
const root = join(out, `archive-${tag}`);
const runnerDir = mkdtempSync(
  join(process.env.CHAT_SAVED_RUNNER_BASE ?? "/mnt/unity-nvme2/work", "jr-")
);
rmSync(root, { recursive: true, force: true });
mkdirSync(root, { recursive: true, mode: 0o700 });
const urls = getMossDatabaseUrls();
const password = "temporary-chat-archive-password-not-a-real-secret-1";
const aiKey = "cd".repeat(32);
const results = join(out, `results-archive-${tag}.txt`);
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
const port = claim("chat-archive");
const origin = `https://localhost:${port}`;
let current: ChildProcess | undefined;
let runner: ChildProcess | undefined;

const MARK = "<!-- moss-chat-archive:v1 -->";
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
    args.push("--runner", runnerDir);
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
  runner = spawn(join(target, "debug/moss-runner"), [join(root, "runner.json")], {
    stdio: ["ignore", "ignore", log("runner.log")]
  });
  for (let i = 0; i < 100 && !existsSync(join(runnerDir, "runner.sock")); i++) await delay(200);
  assert(existsSync(join(runnerDir, "runner.sock")), "runner socket");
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
  const ask = async (p: Page, text: string, reply: RegExp) => {
    await p.getByRole("textbox", { name: /^Message/ }).fill(text);
    await p.getByRole("button", { name: "Send", exact: true }).click();
    await expect(p.getByText(reply).last()).toBeVisible();
    await expect(p.getByRole("button", { name: "Send", exact: true })).toBeDisabled();
  };
  const jobs = async (who: "A" | "B" | "C") =>
    (
      await db.query(
        "SELECT id, state, payload FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue='chat.archive-day' ORDER BY run_at, id",
        [id[who]]
      )
    ).rows as { id: string; state: string; payload: { params: Record<string, unknown> } }[];
  const waitFor = async (what: string, ok: () => boolean, ms = 90_000) => {
    const until = Date.now() + ms;
    while (!ok()) {
      assert(Date.now() < until, `timed out waiting for ${what}`);
      await delay(500);
    }
  };
  const fileOf = (who: "A" | "B" | "C", name: string) => join(folder(who), name);
  const read = (path: string) => readFileSync(path, "utf8");
  const failing = (label: string, check: () => void) => {
    let failed = false;
    try {
      check();
    } catch {
      failed = true;
    }
    assert(failed, `control: ${label} should have failed`);
    note(`CONTROL OBSERVED FAILING: ${label}`);
  };

  // Account A: the plain day file, then a rewrite after a second turn.
  const pageA = await pageFor("A");
  await ask(pageA, "ARCHIVE-A-ONE where should we eat", /Stand-in reply 1\b/);
  await waitFor("A's day file", () => existsSync(fileOf("A", `${day}.md`)));
  await waitFor("A's first turn in the file", () =>
    read(fileOf("A", `${day}.md`)).includes("Stand-in reply 1")
  );
  const first = read(fileOf("A", `${day}.md`));
  assert(first.startsWith(MARK), "the file starts with the chat-archive marker");
  assert(first.includes("ARCHIVE-A-ONE") && first.includes("Stand-in reply 1"), "both turns");
  assert(/\b\d{1,2}:\d{2} (AM|PM)\b/.test(first), "time label in the owner's 12-hour clock");
  const jobsA1 = await jobs("A");
  assert.equal(jobsA1.length, 1, `one archive job after one turn, saw ${jobsA1.length}`);
  assert.deepEqual(Object.keys(jobsA1[0].payload.params), ["localDate"]);
  assert(!JSON.stringify(jobsA1[0].payload).includes("ARCHIVE-A-ONE"), "payload holds no text");
  note(
    `PASS one saved turn queued one archive job and wrote ${day}.md with the marker and both turns`
  );

  await ask(pageA, "ARCHIVE-A-TWO and then dessert", /Stand-in reply 2\b/);
  await waitFor("A's rewrite", () => read(fileOf("A", `${day}.md`)).includes("ARCHIVE-A-TWO"));
  const second = read(fileOf("A", `${day}.md`));
  assert(
    second !== first && second.includes("ARCHIVE-A-ONE"),
    "the file was rewritten, not appended"
  );
  assert.equal((second.match(/<!-- moss-chat-archive:v1 -->/g) ?? []).length, 1, "one marker");
  note("PASS a second turn rewrote the same file with both exchanges");
  const statusA = await db.query(
    "SELECT value_json FROM app.preferences WHERE owner_user_id=$1 AND key='chat-archive.status'",
    [id.A]
  );
  assert(statusA.rowCount === 0 || statusA.rows[0].value_json === null, "no failure status for A");

  // Account B: a person's file of the same name stays, and the (moss) file appears.
  const pageB = await pageFor("B");
  await ask(pageB, "ARCHIVE-B-ONE a private plan", /Stand-in reply \d+/);
  const fallback = fileOf("B", `${day} (moss).md`);
  await waitFor(
    "B's (moss) file",
    () => existsSync(fallback) && read(fallback).includes("ARCHIVE-B-ONE")
  );
  assert.equal(read(fileOf("B", `${day}.md`)), personText, "the person's own file is untouched");
  assert(read(fallback).startsWith(MARK), "the (moss) file carries the marker");
  note(
    `PASS the person's ${day}.md stayed byte-for-byte; the ${day} (moss).md file holds the chat`
  );

  // Account isolation: neither file holds the other account's words.
  const aText = read(fileOf("A", `${day}.md`));
  const bText = read(fallback);
  assert(!aText.includes("ARCHIVE-B-ONE"), "A's file lacks B's words");
  assert(
    !bText.includes("ARCHIVE-A-ONE") && !bText.includes("ARCHIVE-A-TWO"),
    "B's file lacks A's"
  );
  if (control === "detector") {
    failing("the word check run on B's own file for B's words says 'absent'", () =>
      assert(!bText.includes("ARCHIVE-B-ONE"), "B's words absent from B's file")
    );
  } else {
    note("PASS A's file holds none of B's words and B's file none of A's");
  }

  // Account C: the setting is off, so no job and no file.
  const pageC = await pageFor("C");
  await ask(pageC, "ARCHIVE-C-ONE should not be saved", /Stand-in reply \d+/);
  await delay(8000);
  const cJobs = await jobs("C");
  const cFiles = existsSync(folder("C")) ? readdirSync(folder("C")) : [];
  if (control === "setting-on") {
    failing("with C's setting on, the 'no job and no file for C' row", () => {
      assert.equal(cJobs.length, 0, "no archive job for C");
      assert.equal(cFiles.length, 0, "no file for C");
    });
  } else {
    assert.equal(cJobs.length, 0, "no archive job while the setting is off");
    assert.equal(cFiles.length, 0, "no file while the setting is off");
    note("PASS with the setting off a saved turn queued no job and wrote no file");
  }
  note(`DONE ${tag}`);
  await browser.close();
  await db.end();
} finally {
  current?.kill("SIGTERM");
  runner?.kill("SIGTERM");
  rmSync(runnerDir, { recursive: true, force: true });
  spawnSync("devports", ["release", port]);
}
