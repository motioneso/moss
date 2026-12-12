// Synthetic guests only. Uses one existing installed profile across the real move.
import fs from "node:fs";
import crypto from "node:crypto";
import { chromium } from "playwright-core";
import {
  launchInstalledApp,
  settleAppPage,
  fillSavedDraft,
  failedAttachment,
  waitForReplacementWorker,
  closeAppWindows,
  relaunchUpdatedApp
} from "./client-navigation.mjs";
const w = process.env.CROSSING_WORK;
if (!w) throw Error("CROSSING_WORK must name a private fixture directory");
const cfg = JSON.parse(fs.readFileSync(w + "/config.json"));
const origin = cfg.origin;
const draft = "F24 synthetic unsent draft";
const observations = { run_id: Date.now(), installed: {}, draft: {}, upload: {} };
function save() {
  fs.writeFileSync(w + "/observations.json", JSON.stringify(observations, null, 2));
}
async function workerHash(page, scriptURL) {
  const network = await page.context().newCDPSession(page);
  await network.send("Network.enable");
  await network.send("Network.setBypassServiceWorker", { bypass: true });
  try {
    const source = await page.evaluate(async (url) => {
      const response = await globalThis.fetch(url, { cache: "no-store" });
      if (!response.ok) throw Error(`Worker fetch returned HTTP ${response.status}`);
      return response.text();
    }, scriptURL);
    return crypto.createHash("sha256").update(source).digest("hex");
  } finally {
    await network.send("Network.setBypassServiceWorker", { bypass: false });
    await network.detach();
  }
}
async function waitFile(name) {
  for (let i = 0; i < 1800; i++) {
    if (fs.existsSync(w + "/" + name)) return;
    await new Promise((r) => setTimeout(r, 1000));
  }
  throw Error("stage timed out: " + name);
}
(async () => {
  const ctx = await chromium.launchPersistentContext(w + "/trusted-profile", {
    headless: false,
    executablePath: w + "/chrome/chrome",
    ignoreHTTPSErrors: false,
    args: cfg.browserArgs,
    viewport: { width: 1000, height: 800 }
  });
  try {
    let p = await ctx.newPage();
    p.setDefaultTimeout(45000);
    await p.goto(origin);
    const observer = await ctx.newPage();
    const cdp = await ctx.newCDPSession(observer);
    const versions = new Map();
    const workerEvents = [];
    const started = performance.now();
    cdp.on("ServiceWorker.workerVersionUpdated", (event) => {
      for (const version of event.versions) versions.set(version.versionId, version);
    });
    for (const name of [
      "workerVersionUpdated",
      "workerRegistrationUpdated",
      "workerErrorReported"
    ]) {
      cdp.on(`ServiceWorker.${name}`, (event) => {
        workerEvents.push({ at_ms: Math.round(performance.now() - started), name, event });
        fs.writeFileSync(w + "/worker-events.json", JSON.stringify(workerEvents, null, 2));
      });
    }
    await cdp.send("ServiceWorker.enable");
    const activeVersion = (url) =>
      [...versions.values()].findLast((v) => v.scriptURL === url && v.status === "activated")
        ?.versionId;
    await cdp.send("PWA.getOsAppState", { manifestId: origin + "/" });

    await cdp.send("PWA.changeAppUserSettings", {
      manifestId: origin + "/",
      displayMode: "standalone"
    });
    p = await launchInstalledApp(ctx, cdp, origin);
    observations.installed.launched_before = new URL(p.url()).origin === origin;
    observations.installed.standalone_before = await p.evaluate(
      () => globalThis.matchMedia("(display-mode: standalone)").matches
    );
    observations.installed.installed_before =
      observations.installed.launched_before && observations.installed.standalone_before;
    const profileBefore = await p.evaluate(() =>
      globalThis.localStorage.getItem("rehearsal.profile")
    );
    const oldWorker = await p.evaluate(
      async () => (await globalThis.navigator.serviceWorker.getRegistration())?.active?.scriptURL
    );
    const oldVersion = activeVersion(oldWorker);
    observations.installed.old_worker_version = oldVersion;
    const oldHash = await workerHash(p, oldWorker);
    observations.installed.old_worker_hash = oldHash;
    const box = await fillSavedDraft(p, origin, draft);
    observations.draft.typed_before = (await box.inputValue()) === draft;
    observations.draft.saved_before = await p.evaluate(
      (t) =>
        Object.values(
          JSON.parse(globalThis.localStorage.getItem("moss.chatDrafts") ?? "{}").drafts ?? {}
        ).includes(t),
      draft
    );
    observations.draft.same_profile = profileBefore === cfg.profileNonce;
    observations.installed.same_profile = profileBefore === cfg.profileNonce;
    await p.waitForTimeout(600);
    await p.screenshot({ path: w + "/old-installed-draft.png" });
    console.log("old-installed-draft", JSON.stringify(observations));
    save();
    // A separate plain-http profile starts with a real typed draft at the same host and port.
    const plain = await chromium.launchPersistentContext(w + "/plain-profile", {
      headless: true,
      executablePath: w + "/chrome/chrome",
      ignoreHTTPSErrors: false,
      args: cfg.browserArgs,
      viewport: { width: 1000, height: 800 }
    });
    const hp = await plain.newPage();
    hp.setDefaultTimeout(10000);
    observations.plain = { typed_before: false, saved_before: false };
    hp.on("pageerror", (e) => {
      observations.plain.error = e.message;
      save();
    });
    try {
      await hp.goto(origin.replace("https:", "http:"));
      await hp.evaluate(
        async (a) =>
          (
            await globalThis.fetch("/api/auth/sign-in/email", {
              method: "POST",
              headers: { "content-type": "application/json" },
              body: JSON.stringify(a)
            })
          ).status,
        cfg.account
      );
      await hp.reload();
      console.log("plain-page", JSON.stringify(await hp.locator("button").allTextContents()));
      await hp.screenshot({ path: w + "/plain-before-debug.png" });
      await hp.getByRole("button", { name: "Chat with Moss", exact: true }).click();
      await hp.locator('textarea[aria-label^="Message "]').first().fill("F24 plain-http draft");
      await hp.waitForTimeout(600);
      observations.plain = {
        ...observations.plain,
        typed_before: true,
        saved_before: await hp.evaluate(
          () => globalThis.localStorage.getItem("moss.chatDrafts") !== null
        )
      };
      await hp.screenshot({ path: w + "/plain-before.png" });
    } catch (error) {
      observations.plain.driver_error = error.name;
    }
    await plain.close();
    save();
    // Offline control: a retained old installed shell must not satisfy the Rust DOM/read check.
    observations.upload.old_route_status = await p.evaluate(async () => {
      const r = await globalThis.fetch("/api/chat/attachments", {
        method: "POST",
        headers: {
          "content-type": "application/octet-stream",
          "x-jarvis-mime-type": "text/plain",
          "x-jarvis-file-name": "f24-baseline.txt"
        },
        body: new Uint8Array(1024)
      });
      return r.status;
    });
    save();
    const pc = await ctx.newCDPSession(p);
    await pc.send("Network.enable");
    await pc.send("Network.emulateNetworkConditions", {
      offline: true,
      latency: 0,
      downloadThroughput: -1,
      uploadThroughput: -1
    });
    observations.installed.control = {
      rust_dom: (await p.locator('script[src="/moss-start.js"]').count()) > 0,
      authenticated_read: await p.evaluate(async () => {
        try {
          return (await globalThis.fetch("/api/me")).ok;
        } catch {
          return false;
        }
      })
    };
    await pc.send("Network.emulateNetworkConditions", {
      offline: false,
      latency: 0,
      downloadThroughput: -1,
      uploadThroughput: 32768
    });
    const bytes = Buffer.alloc(2 * 1024 * 1024, 97);
    observations.upload.total_bytes = bytes.length;
    observations.upload.expected_digest = crypto.createHash("sha256").update(bytes).digest("hex");
    p.on("requestfailed", (r) => {
      if (new URL(r.url()).pathname === "/api/chat/attachments") {
        observations.upload.request_error = r.failure()?.errorText;
        observations.upload.interrupted = true;
        save();
      }
    });
    await p
      .locator("input[type=file]")
      .first()
      .setInputFiles({ name: "f24-synthetic.txt", mimeType: "text/plain", buffer: bytes });
    fs.writeFileSync(w + "/client-before-ready", "");
    console.log("upload started; waiting for real move");
    save();
    await waitFile("after-ready");
    await pc.send("Network.emulateNetworkConditions", {
      offline: false,
      latency: 0,
      downloadThroughput: -1,
      uploadThroughput: -1
    });
    await p.waitForTimeout(3000);
    const failed = failedAttachment(p, "f24-synthetic.txt");
    await failed.waitFor({ state: "visible", timeout: 10_000 });
    observations.upload.failure_visible = await failed.isVisible();
    await p.screenshot({ path: w + "/interrupted-upload.png" });
    save();
    observations.upload.bytes_in_flight = JSON.parse(
      fs.readFileSync(w + "/upload-bytes.json")
    ).bytes_in_flight;
    observations.installed.return_stage = "worker-activation";
    save();
    await waitForReplacementWorker(cdp, versions, oldWorker, oldVersion, 60_000, async () => {
      observations.installed.return_stage = "close-old-windows";
      save();
      await closeAppWindows(ctx, origin);
      observations.installed.return_stage = "finish-worker-activation";
      save();
    });
    observations.installed.return_stage = "installed-relaunch";
    save();
    p = await relaunchUpdatedApp(ctx, cdp, p, origin);
    observations.installed.same_origin = new URL(p.url()).origin === origin;
    observations.draft.same_origin = observations.installed.same_origin;
    const sign = await p.evaluate(
      async (a) =>
        (
          await globalThis.fetch("/api/auth/sign-in/email", {
            method: "POST",
            headers: { "content-type": "application/json" },
            body: JSON.stringify(a)
          })
        ).status,
      cfg.account
    );
    observations.installed.sign_in_after = sign;
    save();
    if (sign !== 200) throw Error(`Moved account sign-in returned HTTP ${sign}`);
    await p.reload();
    await settleAppPage(p, origin);
    await p.waitForTimeout(2000);
    observations.installed.rust_dom = (await p.locator('script[src="/moss-start.js"]').count()) > 0;
    observations.installed.authenticated_read = await p.evaluate(
      async () => (await globalThis.fetch("/api/me")).status === 200
    );
    observations.installed.new_worker_active = await p.evaluate(
      async () =>
        (await globalThis.navigator.serviceWorker.getRegistration())?.active?.state === "activated"
    );
    observations.installed.standalone_after = await p.evaluate(
      () => globalThis.matchMedia("(display-mode: standalone)").matches
    );
    observations.installed.launched_after =
      observations.installed.standalone_after &&
      observations.installed.same_origin &&
      observations.installed.rust_dom;
    const profileAfter = await p.evaluate(() =>
      globalThis.localStorage.getItem("rehearsal.profile")
    );
    observations.installed.same_profile =
      profileBefore === cfg.profileNonce && profileAfter === profileBefore;
    observations.draft.same_profile = observations.installed.same_profile;
    const newWorker = await p.evaluate(
      async () => (await globalThis.navigator.serviceWorker.getRegistration())?.active?.scriptURL
    );
    const newVersion = activeVersion(newWorker);
    observations.installed.new_worker_version = newVersion;
    const newHash = await workerHash(p, newWorker);
    observations.installed.new_worker_hash = newHash;
    observations.installed.worker_replaced =
      Boolean(oldVersion && newVersion) &&
      newVersion !== oldVersion &&
      observations.installed.new_worker_active &&
      newHash !== oldHash;
    observations.installed.return_stage = "authenticated-rust";
    save();
    await p.getByRole("button", { name: "Chat with Moss", exact: true }).click();
    const movedBox = p.locator('textarea[aria-label^="Message "]').first();
    await movedBox.waitFor();
    observations.draft.visible_after = (await movedBox.inputValue()) === draft;
    observations.upload.retry_disabled = await p
      .getByRole("button", { name: "Attach files", exact: true })
      .isDisabled();
    if (observations.upload.retry_disabled) {
      // A route probe records the unavailable feature; it cannot satisfy UI retry.
      observations.upload.retry_status = await p.evaluate(
        async () =>
          (
            await globalThis.fetch("/api/chat/attachments", {
              method: "POST",
              headers: {
                "content-type": "application/octet-stream",
                "x-jarvis-mime-type": "text/plain",
                "x-jarvis-file-name": "f24-probe.txt"
              },
              body: new Uint8Array(1024)
            })
          ).status
      );
      observations.upload.retry_success = false;
      observations.upload.retry_ui = false;
    } else {
      const network = await ctx.newCDPSession(p);
      await network.send("Network.enable");
      await network.send("Network.emulateNetworkConditions", {
        offline: true,
        latency: 0,
        downloadThroughput: -1,
        uploadThroughput: -1
      });
      await p
        .locator("input[type=file]")
        .first()
        .setInputFiles({ name: "f24-control.txt", mimeType: "text/plain", buffer: bytes });
      await failedAttachment(p, "f24-control.txt").waitFor({ state: "visible", timeout: 10_000 });
      observations.upload.control_failed = true;
      await network.send("Network.emulateNetworkConditions", {
        offline: false,
        latency: 0,
        downloadThroughput: -1,
        uploadThroughput: -1
      });
      const response = p.waitForResponse(
        (r) =>
          new URL(r.url()).pathname === "/api/chat/attachments" && r.request().method() === "POST"
      );
      await p
        .locator("input[type=file]")
        .first()
        .setInputFiles({ name: "f24-synthetic.txt", mimeType: "text/plain", buffer: bytes });
      const uploaded = await response;
      observations.upload.retry_status = uploaded.status();
      observations.upload.retry_ui = true;
      observations.upload.retry_success = uploaded.ok();
      if (uploaded.ok()) {
        const meta = await uploaded.json();
        await p.getByText("f24-synthetic.txt", { exact: true }).first().waitFor();
        fs.writeFileSync(w + "/retry-uploaded.json", JSON.stringify({ id: meta.attachment.id }));
        await waitFile("stored-upload.json");
        observations.upload.stored_digest = JSON.parse(
          fs.readFileSync(w + "/stored-upload.json")
        ).digest;
      }
    }
    await p.screenshot({ path: w + "/moved-draft.png" });
    save();
    // Lost-storage control against the same real UI; then restore the original draft.
    const record = await p.evaluate(() => globalThis.localStorage.getItem("moss.chatDrafts"));
    await p.evaluate(() => globalThis.localStorage.removeItem("moss.chatDrafts"));
    await p.reload();
    await settleAppPage(p, origin);
    await p.getByRole("button", { name: "Chat with Moss", exact: true }).click();
    observations.draft.control_visible =
      (await p.locator('textarea[aria-label^="Message "]').first().inputValue()) === draft;
    await p.screenshot({ path: w + "/draft-loss-control.png" });
    await p.evaluate((r) => globalThis.localStorage.setItem("moss.chatDrafts", r), record);
    await p.reload();
    await settleAppPage(p, origin);
    await p.getByRole("button", { name: "Chat with Moss", exact: true }).click();
    observations.draft.restored_visible =
      (await p.locator('textarea[aria-label^="Message "]').first().inputValue()) === draft;
    const pp = await chromium.launchPersistentContext(w + "/plain-profile", {
      headless: true,
      executablePath: w + "/chrome/chrome",
      ignoreHTTPSErrors: false,
      args: cfg.browserArgs
    });
    try {
      const q = await pp.newPage();
      await q.goto(origin.replace("https:", "http:"));
      observations.plain.scheme_after = new URL(q.url()).protocol;
      observations.plain.record_after = await q.evaluate(
        () => globalThis.localStorage.getItem("moss.chatDrafts") !== null
      );
      await q.screenshot({ path: w + "/plain-after.png" });
    } finally {
      await pp.close();
    }
    save();
    fs.writeFileSync(w + "/client-finished", "");
    console.log("crossing-complete", JSON.stringify(observations));
  } finally {
    await ctx.close();
  }
})().catch((e) => {
  console.error(e.name, e.message);
  save();
  process.exit(1);
});
