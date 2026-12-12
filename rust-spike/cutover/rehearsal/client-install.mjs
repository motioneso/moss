// Install the published old app inside a synthetic guest; fixture account arrives on stdin.
import fs from "node:fs";
import crypto from "node:crypto";
import { chromium } from "playwright-core";
import { settleAppPage } from "./client-navigation.mjs";
(async () => {
  let input = "";
  for await (const c of process.stdin) input += c;
  const cfg = { ...JSON.parse(input), profileNonce: crypto.randomUUID() };
  const w = process.env.CROSSING_WORK;
  if (!w) throw Error("CROSSING_WORK must name a private fixture directory");
  fs.writeFileSync(w + "/config.json", JSON.stringify(cfg), { mode: 0o600 });
  const origin = cfg.origin;
  const ctx = await chromium.launchPersistentContext(w + "/trusted-profile", {
    headless: false,
    executablePath: w + "/chrome/chrome",
    ignoreHTTPSErrors: false,
    args: cfg.browserArgs,
    viewport: { width: 1000, height: 800 }
  });
  try {
    const p = await ctx.newPage();
    p.on("requestfailed", (r) =>
      console.log("network-failure", new URL(r.url()).pathname, r.failure()?.errorText)
    );
    p.setDefaultTimeout(45000);
    await p.goto(origin);
    await settleAppPage(p, origin);
    console.log("old-page-loaded");
    const code = await p.evaluate(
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
    console.log("old-sign-in", code);
    await p.goto(origin);
    await settleAppPage(p, origin);
    await p.waitForTimeout(2500);
    const cdp = await ctx.newCDPSession(p);
    const manifest = await cdp.send("Page.getAppManifest");
    console.log(
      "manifest",
      JSON.stringify({ errors: manifest.errors, manifest: manifest.manifest })
    );
    await p.evaluate(() => globalThis.fetch("/api/onboarding/skip", { method: "POST" }));
    // This generated account must have a real configured chat route. Otherwise the
    // old shell intentionally swaps its empty textarea for provider setup. No turn
    // is sent: the sealed fixture's provider has only a synthetic unused credential.
    await p.evaluate(async () => {
      const call = async (path, body) => {
        const response = await globalThis.fetch(path, {
          method: body ? "POST" : "GET",
          headers: { "content-type": "application/json" },
          ...(body ? { body: JSON.stringify(body) } : {})
        });
        if (!response.ok) throw Error(`Chat fixture setup returned HTTP ${response.status}`);
        return response.json();
      };
      if ((await call("/api/ai/capability-route/chat")).route?.available === true) return;
      const { provider } = await call("/api/ai/providers", {
        providerKind: "openai-compatible",
        displayName: "Synthetic draft provider",
        authMethod: "api_key",
        status: "active",
        baseUrl: "http://fixture.invalid",
        credentialPayload: { apiKey: "synthetic-unused" }
      });
      await call("/api/ai/models", {
        providerConfigId: provider.id,
        providerModelId: "synthetic-draft-only",
        displayName: "Synthetic draft only",
        capabilities: ["chat"],
        status: "active"
      });
      if ((await call("/api/ai/capability-route/chat")).route?.available !== true) {
        throw Error("Chat fixture setup did not make a model available");
      }
    });
    await p.goto(origin);
    await settleAppPage(p, origin);
    await p.waitForTimeout(8000);
    console.log("installability", JSON.stringify(await cdp.send("Page.getInstallabilityErrors")));
    console.log(
      "worker",
      await p.evaluate(
        async () => (await globalThis.navigator.serviceWorker.getRegistration())?.active?.state
      )
    );
    console.log(
      "controls",
      JSON.stringify(
        await p.locator("button,input,textarea").evaluateAll((es) =>
          es.map((e) => ({
            tag: e.tagName,
            label: e.getAttribute("aria-label"),
            type: e.type,
            text: e.textContent.slice(0, 50)
          }))
        )
      )
    );
    await p.evaluate(
      (nonce) => globalThis.localStorage.setItem("rehearsal.profile", nonce),
      cfg.profileNonce
    );
    await p.screenshot({ path: w + "/old-page.png" });

    await cdp.send("PWA.install", {
      manifestId: origin + "/",
      installUrlOrBundleUrl: origin + "/"
    });
    console.log("pwa-installed");
    console.log(
      "pwa-launched",
      JSON.stringify(await cdp.send("PWA.launch", { manifestId: origin + "/" }))
    );
  } finally {
    await ctx.close();
  }
})().catch((e) => {
  console.error(e.message);
  process.exit(1);
});
