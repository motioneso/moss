/** Real Rust HTTPS reader parity and recipient-only negative controls. Use verify-gate. */
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { closeSync, existsSync, mkdirSync, mkdtempSync, openSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { once } from "node:events";
import { setTimeout as delay } from "node:timers/promises";
import { request, type APIRequestContext } from "@playwright/test";
import pg from "pg";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";
import { dueWellnessNotice, installWellness } from "./notifications-wellness.js";

assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use scripts/run-gate.sh");
const target = process.env.CARGO_TARGET_DIR!;
assert(target, "Set task-owned CARGO_TARGET_DIR for the notifications server gate");
mkdirSync(target, { recursive: true });
const out = process.env.NOTIFICATIONS_OUT ?? mkdtempSync(join(target, "notifications-"));
const serverBinary = process.env.NOTIFICATIONS_SERVER ?? join(target, "debug/moss-server");
assert(
  existsSync(serverBinary),
  "Build moss-server in CARGO_TARGET_DIR or set NOTIFICATIONS_SERVER to a built server"
);
mkdirSync(out, { recursive: true });
const urls = getMossDatabaseUrls();
const port = execFileSync("devports", ["claim", `js605-notifications-${process.pid}`], {
  encoding: "utf8"
}).trim();
const origin = `https://localhost:${port}`;
const password = "temporary-notification-fixture-605-password";
const root = new pg.Client({ connectionString: urls.bootstrap });
const owner = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
const other = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
const anonymous = await request.newContext({ baseURL: origin, ignoreHTTPSErrors: true });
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
    auth_secret: "disposable-notifications-signing-fixture-605",
    connector_key: "ab".repeat(32)
  }),
  { mode: 0o600 }
);
writeFileSync(
  join(out, "network.json"),
  JSON.stringify({
    listen: `127.0.0.1:${port}`,
    origins: [origin],
    sharing: false,
    certificate: join(out, "certificate.pem"),
    private_key: join(out, "key.pem"),
    credentials: join(out, "credentials.json")
  }),
  { mode: 0o600 }
);
const web = process.env.NOTIFICATIONS_WEB ?? join(out, "web");
mkdirSync(web, { recursive: true });
if (!existsSync(join(web, "index.html")))
  writeFileSync(join(web, "index.html"), "<!doctype html><title>Moss fixture</title>");
const log = openSync(join(out, "server.log"), "a", 0o600);
let server = spawn(serverBinary, ["serve", "--instance", out, "--web", web], {
  stdio: ["ignore", log, log],
  env: { PATH: process.env.PATH }
});
closeSync(log);
let connected = false;
const headers = { origin };
const api = async (person: APIRequestContext, method: "get" | "patch", path: string) =>
  person[method](path, { headers });
try {
  await root.connect();
  connected = true;
  for (let attempt = 0; ; attempt++) {
    assert(attempt < 120 && server.exitCode === null, "Rust server startup");
    try {
      if ((await anonymous.get("/api/hello")).status() === 200) break;
    } catch (error) {
      if (attempt === 119) throw error;
    }
    await delay(250);
  }
  const signup = async (person: APIRequestContext, email: string, name: string) => {
    const r = await person.post("/api/auth/sign-up/email", {
      headers,
      data: { email, name, password }
    });
    assert.equal(r.status(), 200, "synthetic sign-up");
    return (await r.json()).user.id as string;
  };
  const a = await signup(owner, "notification-owner@example.test", "Notice Owner");
  // Setup closes after the first owner. Copy the disposable hash inside PostgreSQL;
  // no credential value is returned to this process or its logs.
  const b = randomUUID();
  await root.query(
    "INSERT INTO app.users(id,name,email,email_verified,created_at,updated_at,is_instance_admin,status) VALUES($1,'Other Admin','notification-other@example.test',false,now(),now(),true,'active')",
    [b]
  );
  await root.query(
    "INSERT INTO app.auth_accounts(id,account_id,provider_id,user_id,password,created_at,updated_at) SELECT $1::uuid,$2::uuid::text,'credential',$2::uuid,password,now(),now() FROM app.auth_accounts WHERE user_id=$3 AND provider_id='credential'",
    [randomUUID(), b, a]
  );
  assert.equal(
    (
      await other.post("/api/auth/sign-in/email", {
        headers,
        data: { email: "notification-other@example.test", password }
      })
    ).status(),
    200
  );
  const ids = Array.from({ length: 5 }, () => randomUUID());
  const insert = async (id: string, user: string, title: string, deferred = false) =>
    root.query(
      "INSERT INTO app.notifications(id,actor_user_id,recipient_user_id,title,body,module_id,href,deferred_until) VALUES($1,$2,$2,$3,'A synthetic notice body',NULL,'/wellness',CASE WHEN $4 THEN now()+interval '1 day' ELSE NULL END)",
      [id, user, title, deferred]
    );
  await insert(ids[0]!, a, "Owner notice");
  await insert(ids[1]!, a, "Already read");
  await root.query("UPDATE app.notifications SET metadata=$2 WHERE id=$1", [
    ids[1],
    { kind: "upgrade_available" }
  ]);
  await insert(ids[2]!, a, "Deferred notice", true);
  await insert(ids[3]!, b, "Other private notice");
  await root.query("INSERT INTO app.notification_reads(notification_id,user_id) VALUES($1,$2)", [
    ids[1],
    a
  ]);
  await root.query(
    "INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES($1,'locale',$2)",
    [a, { timezone: "Europe/Paris", region: "fr-FR", dateFormat: "12" }]
  );
  const listing = await api(owner, "get", "/api/notifications");
  if (process.env.NOTIFICATIONS_BASELINE_HOLD === "1") {
    writeFileSync(
      join(out, "ready.json"),
      JSON.stringify({ origin, owner: a, other: b, notice: ids[0] })
    );
    while (!existsSync(join(out, "stop"))) await delay(1000);
  }
  assert.equal(listing.status(), 200, "notification list route exists");
  assert.equal(listing.headers()["cache-control"], "no-store");
  const list = await listing.json();
  assert.equal(list.unreadCount, 1);
  assert.deepEqual(
    new Set(list.notifications.map((n: { id: string }) => n.id)),
    new Set(ids.slice(0, 2))
  );
  assert(
    list.notifications.find((n: { id: string; readAt: string | null }) => n.id === ids[1]).readAt
  );
  assert.equal(
    list.notifications.find((n: { id: string }) => n.id === ids[1]).metadata.kind,
    "upgrade_available"
  );
  assert.equal(
    (await owner.get("/settings/updates")).status(),
    200,
    "upgrade notice destination exists"
  );
  assert.equal(list.locale.timezone, "Europe/Paris");
  assert.equal(
    (await (await api(owner, "get", "/api/shell")).json()).account.unread_notifications,
    1
  );
  const otherList = async () => {
    const r = await api(other, "get", "/api/notifications");
    assert.equal(r.status(), 200);
    assert.deepEqual(
      (await r.json()).notifications.map((n: { id: string }) => n.id),
      [ids[3]],
      "admin list must contain only its own notice"
    );
  };
  const denyMark = async () =>
    assert.equal(
      (await api(other, "patch", `/api/notifications/${ids[0]}/read`)).status(),
      404,
      "admin cannot mark another account's notice"
    );
  await otherList();
  await denyMark();
  assert.equal((await api(anonymous, "get", "/api/notifications")).status(), 401);
  assert.equal((await api(anonymous, "patch", `/api/notifications/${ids[0]}/read`)).status(), 401);
  assert.equal(
    (await api(owner, "patch", `/api/notifications/${randomUUID()}/read`)).status(),
    404
  );
  assert.equal((await api(owner, "patch", "/api/notifications/not-a-uuid/read")).status(), 400);
  console.log(
    "PASS: owner list/read states, locale, real badge, anonymous denial, missing and foreign notices"
  );
  await root.query("ALTER TABLE app.notifications DISABLE ROW LEVEL SECURITY");
  try {
    await assert.rejects(otherList, /admin list must contain only/);
    await assert.rejects(denyMark, /admin cannot mark/);
    console.log("PASS: both isolation assertions FAIL with recipient row security removed");
  } finally {
    await root.query("ALTER TABLE app.notifications ENABLE ROW LEVEL SECURITY");
  }
  await root.query("DELETE FROM app.notification_reads WHERE user_id=$1 AND notification_id=$2", [
    b,
    ids[0]
  ]);
  const marked = await api(owner, "patch", `/api/notifications/${ids[0]}/read`);
  assert.equal(marked.status(), 200);
  assert((await marked.json()).notification.readAt);
  assert.equal(
    (await api(owner, "patch", `/api/notifications/${ids[0]}/read`)).status(),
    200,
    "repeat read"
  );
  await root.query("DELETE FROM app.notification_reads WHERE notification_id=$1", [ids[0]]);
  assert.equal((await api(owner, "patch", "/api/notifications/read-all")).status(), 200);
  assert.equal((await (await api(owner, "get", "/api/notifications")).json()).unreadCount, 0);
  assert.equal(
    (await (await api(owner, "get", "/api/shell")).json()).account.unread_notifications,
    0
  );
  assert.equal(
    (
      await root.query(
        "SELECT count(*)::int AS n FROM app.notification_reads WHERE notification_id=$1",
        [ids[2]]
      )
    ).rows[0].n,
    0,
    "bulk excludes deferred notices"
  );
  await otherList();
  await denyMark();
  console.log(
    "PASS: per-item and repeated reads, bulk read, cleared badge, deferred and foreign notices unchanged"
  );
  if (process.env.NOTIFICATIONS_HOLD === "1") {
    let browserNotice = ids[4]!;
    if (process.env.NOTIFICATIONS_WELLNESS_REGISTRY) {
      const settings = await installWellness(out, serverBinary, urls);
      const ended = once(server, "exit");
      server.kill("SIGTERM");
      await ended;
      const fd = openSync(join(out, "server.log"), "a", 0o600);
      server = spawn(
        serverBinary,
        ["serve", "--instance", out, "--web", web, "--modules", settings],
        { stdio: ["ignore", fd, fd], env: { PATH: process.env.PATH } }
      );
      closeSync(fd);
      await delay(1000);
      browserNotice = await dueWellnessNotice(owner, root, origin);
    } else {
      await insert(ids[4]!, a, "Browser fixture notice");
    }
    writeFileSync(
      join(out, "ready.json"),
      JSON.stringify({ origin, owner: a, other: b, notice: browserNotice })
    );
    console.log("READY: disposable browser fixture");
    while (!existsSync(join(out, "stop"))) await delay(1000);
  }
} finally {
  if (server.exitCode === null) {
    const ended = once(server, "exit");
    server.kill("SIGTERM");
    await ended;
  }
  if (connected) await root.end();
  await Promise.all([owner.dispose(), other.dispose(), anonymous.dispose()]);
  execFileSync("devports", ["release", port], { stdio: "ignore" });
}
