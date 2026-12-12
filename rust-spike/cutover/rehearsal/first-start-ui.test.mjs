// Runs the compiled Rust UI against controlled HTTP responses, not a VM or live database.
// Claim CLIENT_TEST_PORT and supply CLIENT_TEST_WEB (the packaged web directory).
import assert from "node:assert/strict";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { test } from "node:test";
import { chromium } from "playwright-core";

test("first-start module bootstrap leaves shell and chat usable and preserves the open draft", async (t) => {
  assert.ok(process.env.CLIENT_TEST_PORT, "claim a host test port through devports");
  assert.ok(process.env.CLIENT_TEST_WEB, "supply the compiled Rust web directory");
  const web = path.resolve(process.env.CLIENT_TEST_WEB);
  let ready = false;
  let navigationReads = 0;
  const shell = {
    assistant_name: "Moss",
    account: { display_name: "Fixture Owner", unread_notifications: 0, owner_id: "fixture" },
    nav: [{ label: null, links: [{ path: "/today", label: "Today", icon: "house", unread: 0 }] }],
    chat_unread: 0,
    sample_data: false
  };
  const server = http.createServer((request, response) => {
    response.setHeader("Cache-Control", "no-store");
    const route = new URL(request.url, "http://localhost").pathname;
    let json;
    if (route === "/api/shell") json = shell;
    else if (route === "/api/modules/navigation") {
      navigationReads++;
      json = ready
        ? { links: [{ module: "fixture", path: "/fixture", label: "F36 module", icon: "house" }] }
        : { links: [], bootstrapping: true };
    } else if (route === "/api/ai/providers") json = { chatReady: true };
    else if (route === "/api/chat/thread") {
      json = { status: "Ready", model_label: "Fixture", messages: [] };
    }
    if (json) {
      response.setHeader("Content-Type", "application/json");
      response.end(JSON.stringify(json));
      return;
    }
    if (route === "/moss-start.js") {
      response.setHeader("Content-Type", "text/javascript");
      response.end(
        "const app = await import('/app.js'); await app.default({module_or_path:'/app_bg.wasm'});"
      );
      return;
    }
    const file = path.resolve(
      web,
      route === "/" || route === "/today" ? "index.html" : `.${route}`
    );
    if (
      !file.startsWith(`${web}${path.sep}`) ||
      !fs.existsSync(file) ||
      !fs.statSync(file).isFile()
    ) {
      response.writeHead(404);
      response.end("{}");
      return;
    }
    response.setHeader(
      "Content-Type",
      {
        ".html": "text/html",
        ".js": "text/javascript",
        ".mjs": "text/javascript",
        ".wasm": "application/wasm",
        ".css": "text/css",
        ".woff2": "font/woff2"
      }[path.extname(file)] ?? "application/octet-stream"
    );
    response.end(fs.readFileSync(file));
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
      args: ["--no-sandbox", "--force-prefers-reduced-motion"]
    });
    const page = await browser.newPage({ viewport: { width: 1000, height: 800 } });
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(`http://127.0.0.1:${process.env.CLIENT_TEST_PORT}`);
    await page
      .getByRole("button", { name: "Chat with Moss", exact: true })
      .waitFor({ timeout: 5000 });
    assert.ok(navigationReads > 0, "module readiness was requested");
    assert.equal(await page.getByRole("link", { name: "F36 module", exact: true }).count(), 0);
    await page.getByRole("button", { name: "Chat with Moss", exact: true }).click();
    const composer = page.locator('textarea[aria-label^="Message "]');
    await composer.fill("F36 draft while modules start");
    const originalComposer = await composer.elementHandle();
    ready = true;
    await page.getByRole("link", { name: "F36 module", exact: true }).waitFor({ timeout: 5000 });
    assert.equal(await composer.inputValue(), "F36 draft while modules start");
    assert.equal(
      await composer.evaluate((node, original) => node === original, originalComposer),
      true
    );
    assert.equal(await composer.isVisible(), true);
    assert.deepEqual(errors, []);
    if (process.env.CLIENT_TEST_SCREENSHOT)
      await page.screenshot({ path: process.env.CLIENT_TEST_SCREENSHOT });
    t.diagnostic(
      `shell usable during bootstrap; ${navigationReads} navigation reads; links arrived without replacing composer or draft`
    );
  } finally {
    await browser?.close();
    server.closeAllConnections();
    await new Promise((resolve) => server.close(resolve));
  }
});
