// Run only through phase8-worker-gate.sh and verify-gate: all data is disposable.
//
// Proof (c). A phone-sized browser installs the REAL old service worker (the file the old app
// ships) from a stand-in old front on one https address. The old front stops, the real Rust
// server takes the same address, and the browser must end up with the worker replaced, Rust
// content on the address, and the old-format draft still in the browser's storage.
//
// PHASE8_SERVER names the Rust server binary. PHASE8_CONTROL=1 expects the swap to FAIL (the
// binary has the worker route cut) and exits 0 only when it fails for the named reason.
import assert from "node:assert/strict";
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import {
  closeSync,
  mkdtempSync,
  mkdirSync,
  openSync,
  readFileSync,
  rmSync,
  writeFileSync
} from "node:fs";
import https from "node:https";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { once } from "node:events";
import { randomBytes } from "node:crypto";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "@playwright/test";
import { getMossDatabaseUrls } from "../../../packages/db/src/urls.js";

assert.equal(process.env.JARVIS_GATE_RUN, "1", "Use verify-gate");
const control = process.env.PHASE8_CONTROL === "1";
const serverBinary = process.env.PHASE8_SERVER!;
const networkBinary = join(process.env.CARGO_TARGET_DIR!, "debug/moss-network");
assert(serverBinary && process.env.CARGO_TARGET_DIR, "PHASE8_SERVER and a task-owned target");
const urls = getMossDatabaseUrls();
const scratch = mkdtempSync(join(tmpdir(), "phase8-worker-"));
const port = execFileSync("devports", ["claim", `js475-worker-${process.pid}`], {
  encoding: "utf8"
}).trim();
const origin = `https://localhost:${port}`;
const web = join(scratch, "web");
const profile = join(scratch, "profile");
const oldWorker = readFileSync(join(process.cwd(), "apps/web/public/service-worker.js"));
const OLD_ICON = "<svg><!-- OLD APP ICON --></svg>";
const RUST_ICON = "<svg><!-- RUST SERVER ICON --></svg>";
const draftRecord = JSON.stringify({
  ownerId: "owner-before-the-move",
  drafts: { "thread-7": "unsent words typed before the move" }
});
const oldPage = `<!doctype html><title>Old app</title><p id=who>old app</p><script>
navigator.serviceWorker.register("/service-worker.js");
</script>`;

let oldFront: https.Server | undefined;
let rust: ChildProcess | undefined;
async function stopRust() {
  if (rust && rust.exitCode === null) {
    const exited = once(rust, "exit");
    rust.kill("SIGTERM");
    await Promise.race([exited, delay(5000)]);
    if (rust.exitCode === null) rust.kill("SIGKILL");
  }
}
try {
  mkdirSync(web);
  mkdirSync(join(web, "icons"));
  writeFileSync(
    join(web, "index.html"),
    "<!doctype html><title>Rust Moss</title><p id=who>rust moss</p>"
  );
  writeFileSync(join(web, "icons/icon.svg"), RUST_ICON);
  execFileSync(networkBinary, ["local-certificate", join(scratch, "tls"), origin], {
    stdio: "ignore"
  });
  const key = readFileSync(join(scratch, "tls/key.pem"));
  const cert = readFileSync(join(scratch, "tls/certificate.pem"));
  const credentials = join(scratch, "credentials.json");
  const config = join(scratch, "network.json");
  writeFileSync(
    credentials,
    JSON.stringify({
      app_url: urls.app,
      auth_url: urls.auth,
      auth_secret: randomBytes(48).toString("hex"),
      connector_key: randomBytes(32).toString("hex")
    }),
    { mode: 0o600 }
  );
  writeFileSync(
    config,
    JSON.stringify({
      listen: `127.0.0.1:${port}`,
      origins: [origin],
      sharing: false,
      certificate: join(scratch, "tls/certificate.pem"),
      private_key: join(scratch, "tls/key.pem"),
      credentials
    }),
    { mode: 0o600 }
  );

  // The old app's front: the real shipped worker plus the files that worker caches at install.
  oldFront = https.createServer({ key, cert }, (req, res) => {
    const path = (req.url ?? "/").split("?")[0];
    const send = (type: string, body: string | Buffer) => {
      res.writeHead(200, { "content-type": type, "cache-control": "no-cache" }).end(body);
    };
    if (path === "/service-worker.js") send("text/javascript", oldWorker);
    else if (path === "/icons/icon.svg") send("image/svg+xml", OLD_ICON);
    else if (path === "/offline.html") send("text/html", "offline");
    else if (path === "/offline-name.js") send("text/javascript", "");
    else if (path === "/manifest.webmanifest") send("application/manifest+json", "{}");
    else send("text/html", oldPage);
  });
  await new Promise<void>((ok) => oldFront!.listen(Number(port), "127.0.0.1", ok));

  // The launch flag is needed because the browser refuses to register a worker over an
  // untrusted certificate even when page loads are allowed.
  const context = await chromium.launchPersistentContext(profile, {
    ignoreHTTPSErrors: true,
    args: ["--ignore-certificate-errors"],
    viewport: { width: 390, height: 844 },
    isMobile: true,
    hasTouch: true
  });
  const page = await context.newPage();
  await page.goto(`${origin}/`);
  for (let attempt = 0; ; attempt++) {
    assert(attempt < 100, "the old worker never activated");
    const state = await page.evaluate(
      async () => (await navigator.serviceWorker.getRegistration())?.active?.state
    );
    if (state === "activated") break;
    await delay(100);
  }
  await page.evaluate((record) => localStorage.setItem("moss.chatDrafts", record), draftRecord);
  const before = await page.evaluate(async () => ({
    caches: await caches.keys(),
    icon: await (await fetch("/icons/icon.svg")).text()
  }));
  assert.deepEqual(before.caches, ["jarv1s-shell-v3"], "the old worker did not fill its cache");
  assert(before.icon.includes("OLD APP ICON"));
  console.log("ok: the real old worker is active and holds its cache");

  // The move: the old app stops and the Rust server takes the same address.
  await new Promise<void>((ok) => oldFront!.close(() => ok()));
  oldFront = undefined;
  const fd = openSync(join(scratch, "server.log"), "a", 0o600);
  rust = spawn(serverBinary, ["serve", "--network", config, "--web", web], {
    stdio: ["ignore", fd, fd],
    env: { PATH: process.env.PATH }
  });
  closeSync(fd);
  for (let attempt = 0; ; attempt++) {
    assert(attempt < 100 && rust.exitCode === null, "Rust server did not start");
    try {
      const r = await context.request.get(`${origin}/api/hello`);
      if (r.status() === 200) break;
    } catch {
      /* starting */
    }
    await delay(100);
  }

  // The next visit finds the Rust server. Give the browser a bounded time to swap workers.
  await page.goto(`${origin}/`);
  let after:
    | { who: string; caches: string[]; icon: string; draft: string | null; worker: boolean }
    | undefined;
  for (let attempt = 0; attempt < 30; attempt++) {
    await page.goto(`${origin}/`);
    await page.evaluate(() =>
      navigator.serviceWorker.getRegistration().then((r) => r?.update().catch(() => {}))
    );
    await delay(500);
    after = await page.evaluate(async () => ({
      who: document.getElementById("who")?.textContent ?? "",
      caches: await caches.keys(),
      icon: await (await fetch("/icons/icon.svg")).text(),
      draft: localStorage.getItem("moss.chatDrafts"),
      worker: Boolean(await navigator.serviceWorker.getRegistration())
    }));
    if (after.icon.includes("RUST SERVER ICON") && after.caches.length === 0) break;
  }
  const result = after!;
  if (process.env.PHASE8_DEBUG) {
    const w = await context.request.get(`${origin}/service-worker.js`);
    const h = await context.request.get(`${origin}/`);
    console.log(
      "DEBUG worker",
      w.status(),
      w.headers()["content-type"],
      (await w.text()).slice(0, 80)
    );
    console.log("DEBUG root", h.status(), (await h.text()).slice(0, 200));
  }
  const swapped = () => {
    assert(result.who === "rust moss", `the Rust page did not load: ${JSON.stringify(result)}`);
    assert(
      result.icon.includes("RUST SERVER ICON") && result.caches.length === 0,
      "the old worker is still serving its cache"
    );
  };
  if (control) {
    assert.throws(swapped, /the old worker is still serving its cache/);
    console.log("ok: control - with the worker route cut, the old worker keeps serving its cache");
    console.log("phase8_worker control: PASS (failed for the named reason)");
  } else {
    swapped();
    assert(result.worker, "the replacement worker is not registered");
    assert.equal(result.draft, draftRecord, "the old-format draft changed or went missing");
    console.log(
      "ok: Rust pages load, old cache is gone, the worker stays registered, the draft is intact"
    );
    console.log("phase8_worker (c): PASS");
  }
  await context.close();
} finally {
  await stopRust();
  oldFront?.close();
  execFileSync("devports", ["release", port], { stdio: "ignore" });
  rmSync(scratch, { recursive: true, force: true });
}
