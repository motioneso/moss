// Driver regression with actual sign-in assets and an HTTP routing fixture.
// This is not a Rust server, installed PWA or VM crossing proof.
import assert from "node:assert/strict";
import fs from "node:fs";
import http from "node:http";
import { test } from "node:test";
import { chromium } from "playwright-core";
import { signInAndEnterApp } from "./client-navigation.mjs";

test("API sign-in plus reload stays on sign-in; entering the app loads its script", async (t) => {
  assert.ok(process.env.CLIENT_TEST_PORT, "claim a host test port through devports");
  const html = fs.readFileSync(new URL("../../network/assets/sign-in.html", import.meta.url));
  const access = fs.readFileSync(new URL("../../network/assets/access.js", import.meta.url));
  const server = http.createServer(async (request, response) => {
    response.setHeader("Cache-Control", "no-store");
    const authenticated = request.headers.cookie?.includes("fixture_session=present");
    if (request.url === "/api/auth/sign-in/email") {
      for await (const chunk of request) void chunk;
      response.setHeader("Set-Cookie", "fixture_session=present; HttpOnly; SameSite=Lax; Path=/");
      response.setHeader("Content-Type", "application/json");
      response.end("{}");
    } else if (request.url === "/api/me") {
      response.statusCode = authenticated ? 200 : 401;
      response.end("{}");
    } else if (request.url === "/api/setup/status") {
      response.setHeader("Content-Type", "application/json");
      response.end('{"complete":true}');
    } else if (request.url === "/access.js") {
      response.setHeader("Content-Type", "application/javascript");
      response.end(access);
    } else if (request.url === "/sign-in") {
      response.setHeader("Content-Type", "text/html");
      response.end(html);
    } else if (request.url === "/moss-start.js") {
      response.setHeader("Content-Type", "application/javascript");
      response.end("");
    } else if (!authenticated) {
      response.writeHead(302, { Location: "/sign-in" });
      response.end();
    } else {
      response.setHeader("Content-Type", "text/html");
      response.end('<title>Authenticated fixture</title><script src="/moss-start.js"></script>');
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
    const page = await browser.newPage();
    const origin = `http://127.0.0.1:${process.env.CLIENT_TEST_PORT}`;
    const account = { email: "owner@fixture.invalid", password: "synthetic" };
    await page.goto(origin);
    assert.equal(new URL(page.url()).pathname, "/sign-in");
    assert.equal(await page.evaluate(async () => (await globalThis.fetch("/api/me")).status), 401);
    // The F30 sequence leaves the real sign-in document despite a valid cookie.
    assert.equal(
      await page.evaluate(
        async (credentials) =>
          (
            await globalThis.fetch("/api/auth/sign-in/email", {
              method: "POST",
              headers: { "content-type": "application/json" },
              body: JSON.stringify(credentials)
            })
          ).status,
        account
      ),
      200
    );
    await page.reload();
    assert.equal(await page.title(), "Sign in · Moss");
    assert.equal(await page.evaluate(async () => (await globalThis.fetch("/api/me")).status), 200);
    assert.equal(await page.locator('script[src="/moss-start.js"]').count(), 0);
    // The corrected helper must fail this test if goto is mutated back to reload.
    assert.equal(await signInAndEnterApp(page, origin, account), 200);
    assert.equal(new URL(page.url()).pathname, "/");
    assert.equal(await page.locator('script[src="/moss-start.js"]').count(), 1);
    assert.equal(await page.evaluate(async () => (await globalThis.fetch("/api/me")).status), 200);
    // The member form already performs its own app navigation in the real access.js.
    await page.goto(`${origin}/sign-in`);
    await page.getByLabel("Email", { exact: true }).fill(account.email);
    await page.getByLabel("Password", { exact: true }).fill(account.password);
    await Promise.all([
      page.waitForURL(`${origin}/today`),
      page.getByRole("button", { name: "Sign in", exact: true }).click()
    ]);
    t.diagnostic(
      "original: sign200/read200/sign-in/no app script; corrected: root/app script; form: today"
    );
  } finally {
    await browser?.close();
    server.closeAllConnections();
    await new Promise((resolve) => server.close(resolve));
  }
});
