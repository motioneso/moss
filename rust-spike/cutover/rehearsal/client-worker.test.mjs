// Host lifecycle regression with real worker sources and an existing Chromium.
import assert from "node:assert/strict";
import fs from "node:fs";
import http from "node:http";
import { test } from "node:test";
import { chromium } from "playwright-core";
import { closeAppWindows, waitForReplacementWorker } from "./client-navigation.mjs";

test("old windows release replacement activation before installed relaunch", async (t) => {
  assert.ok(process.env.CLIENT_TEST_PORT, "claim a host test port through devports");
  const old = fs.readFileSync(
    new URL("../../../apps/web/public/service-worker.js", import.meta.url)
  );
  const replacement = fs.readFileSync(
    new URL("../../shell/app/assets/service-worker.js", import.meta.url)
  );
  let moved = false;
  const server = http.createServer((request, response) => {
    response.setHeader("Cache-Control", "no-store");
    if (request.url === "/service-worker.js") {
      response.setHeader("Content-Type", "application/javascript");
      response.end(moved ? replacement : old);
    } else if (request.url === "/manifest.webmanifest") {
      response.setHeader("Content-Type", "application/manifest+json");
      response.end("{}");
    } else {
      response.setHeader("Content-Type", "text/html");
      response.end(`<title>${moved ? "Rust sign-in" : "Old app"}</title>`);
    }
  });
  await new Promise((resolve) =>
    server.listen(Number(process.env.CLIENT_TEST_PORT), "127.0.0.1", resolve)
  );
  let browser;
  try {
    browser = await chromium.launch({
      headless: true,
      ...(process.env.CLIENT_TEST_CHROMIUM
        ? { executablePath: process.env.CLIENT_TEST_CHROMIUM }
        : {}),
      args: ["--no-sandbox"]
    });
    const context = await browser.newContext();
    const observer = await context.newPage();
    const cdp = await context.newCDPSession(observer);
    const versions = new Map();
    const events = [];
    const started = performance.now();
    cdp.on("ServiceWorker.workerVersionUpdated", ({ versions: changes }) => {
      for (const version of changes) {
        versions.set(version.versionId, version);
        events.push({
          ms: Math.round(performance.now() - started),
          id: version.versionId,
          status: version.status
        });
      }
    });
    await cdp.send("ServiceWorker.enable");
    const origin = `http://localhost:${process.env.CLIENT_TEST_PORT}`;
    const page = await context.newPage();
    await page.goto(origin);
    await page.evaluate(async () => {
      await globalThis.navigator.serviceWorker.register("/service-worker.js");
      await globalThis.navigator.serviceWorker.ready;
      if (!globalThis.navigator.serviceWorker.controller) {
        await new Promise((resolve) =>
          globalThis.navigator.serviceWorker.addEventListener("controllerchange", resolve, {
            once: true
          })
        );
      }
    });
    const activationDeadline = performance.now() + 5_000;
    while (![...versions.values()].some((v) => v.status === "activated")) {
      assert.ok(performance.now() < activationDeadline, "old worker never activated");
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
    const oldVersion = [...versions.values()].find((v) => v.status === "activated")?.versionId;
    assert.ok(oldVersion);
    moved = true;
    const script = `${origin}/service-worker.js`;
    // Same real repro: the F28 ordering fails with the old window left open.
    await assert.rejects(
      waitForReplacementWorker(cdp, versions, script, oldVersion, 10_000),
      /activation timed out/
    );
    assert.ok(
      [...versions.values()].some((v) => v.versionId !== oldVersion && v.status === "activating")
    );
    const version = await waitForReplacementWorker(cdp, versions, script, oldVersion, 10_000, () =>
      closeAppWindows(context, origin)
    );
    assert.equal(versions.get(version).status, "activated");
    assert.equal(page.isClosed(), true);
    assert.equal(observer.isClosed(), false);
    const relaunched = await context.newPage();
    await relaunched.goto(origin);
    assert.equal(await relaunched.title(), "Rust sign-in");
    t.diagnostic(
      JSON.stringify({
        baseline: "activation timed out",
        fixed: "activated after closing old windows",
        events
      })
    );
  } finally {
    await browser?.close();
    server.closeAllConnections();
    await new Promise((resolve) => server.close(resolve));
  }
});
