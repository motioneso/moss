// Part 8 rehearsal, client crossing. One phone-sized browser profile visits the old app before the
// move and the moved server after it, at the same address, as an installed app would.
//   before: sign in as the declared test account, let the old app's real service worker activate,
//           and leave an unsent chat draft in the old app's draft record.
//   after:  open the same address, then check where the browser ends up, that Rust pages load,
//           that a worker is registered and that the chat drawer shows the old draft.
// Input on stdin: {mode, origin, profile, email, password, draft}. Output is one JSON line of
// booleans, schemes and status codes. No screenshots, no traces, no page text.
import { chromium } from "@playwright/test";
import { setTimeout as delay } from "node:timers/promises";

let input = "";
for await (const chunk of process.stdin) input += chunk;
const config = JSON.parse(input);
const result = { mode: config.mode, ok: false };
const context = await chromium.launchPersistentContext(config.profile, {
  ignoreHTTPSErrors: true,
  args: ["--ignore-certificate-errors", "--no-sandbox"],
  viewport: { width: 390, height: 844 },
  isMobile: true,
  hasTouch: true
});
try {
  const page = await context.newPage();
  page.setDefaultTimeout(60_000);
  const response = await page.goto(`${config.origin}/`);
  result.status = response?.status() ?? 0;
  const landed = new URL(page.url());
  result.scheme = landed.protocol.replace(":", "");
  result.samePort = landed.port === new URL(config.origin).port;

  if (config.mode === "before") {
    result.signIn = await page.evaluate(
      async ({ email, password }) =>
        (
          await fetch("/api/auth/sign-in/email", {
            method: "POST",
            headers: { "content-type": "application/json" },
            body: JSON.stringify({ email, password })
          })
        ).status,
      { email: config.email, password: config.password }
    );
    await page.goto(`${config.origin}/`);
    for (let attempt = 0; attempt < 150; attempt++) {
      const state = await page.evaluate(
        async () => (await navigator.serviceWorker.getRegistration())?.active?.state ?? null
      );
      result.worker = state;
      if (state === "activated") break;
      await delay(200);
    }
    // The old app's own record shape (apps/web/src/chat/chat-draft-storage.ts): the owner and
    // one draft filed under the main conversation.
    result.draftSaved = await page.evaluate(async (text) => {
      const me = await (await fetch("/api/me")).json();
      const ownerId = (me.user ?? me).id;
      const record = { ownerId, drafts: { [crypto.randomUUID()]: text } };
      localStorage.setItem("moss.chatDrafts", JSON.stringify(record));
      return Boolean(ownerId) && localStorage.getItem("moss.chatDrafts") === JSON.stringify(record);
    }, config.draft);
    result.ok = result.signIn === 200 && result.worker === "activated" && result.draftSaved;
  } else if (config.mode === "reads") {
    // One read per module: each module's own screen, as the shell frames it, and the module API
    // calls that screen makes. Signed in as the test account on the moved server.
    result.signIn = await page.evaluate(
      async ({ email, password }) =>
        (
          await fetch("/api/auth/sign-in/email", {
            method: "POST",
            headers: { "content-type": "application/json" },
            body: JSON.stringify({ email, password })
          })
        ).status,
      { email: config.email, password: config.password }
    );
    result.at = "navigation";
    result.navStatus = await page.evaluate(
      async () => (await fetch("/api/modules/navigation")).status
    );
    const nav = await page.evaluate(async () => (await fetch("/api/modules/navigation")).json());
    result.at = "modules";
    const links = [...new Map((nav.links ?? []).map((l) => [l.module, l])).values()];
    result.modules = {};
    for (const link of links) {
      const calls = { ok: 0, failed: 0 };
      const listener = (r) => {
        if (new URL(r.url()).pathname.startsWith(`/api/m/`)) {
          if (r.status() < 400) calls.ok++;
          else calls.failed++;
        }
      };
      page.on("response", listener);
      const frame = await page.goto(
        `${config.origin}/module-frame?module=${encodeURIComponent(link.module)}&path=${encodeURIComponent(link.path)}`
      );
      await page.waitForLoadState("networkidle").catch(() => null);
      page.off("response", listener);
      result.modules[link.module] = { frame: frame?.status() ?? 0, ...calls };
    }
    const values = Object.values(result.modules);
    result.ok =
      result.signIn === 200 &&
      values.length > 0 &&
      values.every((m) => m.frame === 200 && m.ok > 0 && m.failed === 0);
  } else {
    for (let attempt = 0; attempt < 20; attempt++) {
      await page.evaluate(() =>
        navigator.serviceWorker.getRegistration().then((r) => r?.update().catch(() => null))
      );
      await delay(500);
      await page.goto(`${config.origin}/`);
      if ((await page.title()).includes("Moss")) break;
    }
    const landedAfter = new URL(page.url());
    result.scheme = landedAfter.protocol.replace(":", "");
    result.samePort = landedAfter.port === new URL(config.origin).port;
    result.rustPage = (await page.title()).includes("Moss");
    result.worker = await page.evaluate(async () =>
      Boolean(await navigator.serviceWorker.getRegistration())
    );
    result.draftRecord = await page.evaluate(
      () => localStorage.getItem("moss.chatDrafts") !== null
    );
    const signedIn = await page.evaluate(async () => (await fetch("/api/me")).status);
    result.me = signedIn;
    result.drawerDraft = false;
    if (signedIn === 200) {
      await page.locator(".chat-unread-button").first().click();
      const box = page.locator('textarea[aria-label^="Message "]').first();
      await box.waitFor();
      result.drawerDraft = (await box.inputValue()) === config.draft;
    }
    result.ok = result.rustPage && result.worker && result.drawerDraft;
  }
} catch (error) {
  // Only the error's kind: locator errors can quote page text.
  result.error = error?.name ?? "Error";
  result.errorCode =
    String(error?.message ?? "").match(/net::ERR_[A-Z_]+|Timeout \d+ms|Unexpected token/)?.[0] ??
    null;
} finally {
  await context.close();
}
console.log(JSON.stringify(result));
process.exit(result.ok ? 0 : 1);
