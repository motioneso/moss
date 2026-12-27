// PWA.launch creates a page before its first navigation commits. Waiting only for
// DOMContentLoaded can resolve on about:blank and race the app's navigation.
export async function settleAppPage(page, origin) {
  const expected = new URL(origin).origin;
  await page.waitForURL((url) => url.origin === expected, {
    waitUntil: "load",
    timeout: 45_000
  });
  await page.waitForFunction(
    (url) => globalThis.location.origin === url && globalThis.document.readyState === "complete",
    expected,
    { timeout: 45_000 }
  );
}

export async function launchInstalledApp(context, cdp, origin) {
  const [page] = await Promise.all([
    context.waitForEvent("page", { timeout: 45_000 }),
    cdp.send("PWA.launch", { manifestId: `${origin}/` })
  ]);
  page.setDefaultTimeout(45_000);
  await settleAppPage(page, origin);
  return page;
}

// API sign-in sets the cookie but does not perform the member form's navigation.
// Reloading the public /sign-in document leaves even an authenticated window there.
export async function signInAndEnterApp(page, origin, account) {
  const status = await page.evaluate(
    async (credentials) =>
      (
        await globalThis.fetch("/api/auth/sign-in/email", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify(credentials)
        })
      ).status,
    account
  );
  if (status !== 200) throw Error(`Moved account sign-in returned HTTP ${status}`);
  await page.goto(new URL("/", origin).href);
  await settleAppPage(page, origin);
  return status;
}

export function failedAttachment(page, fileName) {
  return page
    .locator('[aria-label="Pending attachments"] .chatd-attach__chip.is-error')
    .filter({ has: page.getByText(fileName, { exact: true }) })
    .filter({ has: page.getByText("failed", { exact: true }) })
    .first();
}

async function bounded(promise, timeoutMs, stage) {
  let timer;
  try {
    return await Promise.race([
      promise,
      new Promise((_, reject) => {
        timer = setTimeout(() => reject(Error(`${stage} timed out`)), timeoutMs);
      })
    ]);
  } finally {
    clearTimeout(timer);
  }
}

// Activation waits for client.navigate(). A stalled old window can therefore
// hold the worker at activating until it closes. Keep the CDP observer on a
// separate about:blank page so closing every app window does not lose events.
export async function waitForReplacementWorker(
  cdp,
  versions,
  scriptURL,
  oldVersion,
  timeoutMs = 60_000,
  releaseClients
) {
  if (!oldVersion || !scriptURL) throw Error("Missing original activated worker identity");
  const deadline = Date.now() + timeoutMs;
  await bounded(
    cdp.send("ServiceWorker.updateRegistration", { scopeURL: new URL("/", scriptURL).href }),
    timeoutMs,
    "Service worker update request"
  );
  let released = false;
  for (;;) {
    const replacement = [...versions.values()].findLast(
      (v) =>
        v.scriptURL === scriptURL &&
        v.versionId !== oldVersion &&
        ["activating", "activated"].includes(v.status)
    );
    if (replacement && releaseClients && !released) {
      await bounded(releaseClients(), Math.max(1, deadline - Date.now()), "Close old app windows");
      released = true;
    }
    const active = [...versions.values()].findLast(
      (v) => v.scriptURL === scriptURL && v.status === "activated" && v.versionId !== oldVersion
    );
    if (active) return active.versionId;
    const remaining = deadline - Date.now();
    if (remaining <= 0) throw Error("Replacement worker activation timed out");
    await new Promise((resolve) => setTimeout(resolve, Math.min(100, remaining)));
  }
}

export async function closeAppWindows(context, origin) {
  const expected = new URL(origin).origin;
  await bounded(
    Promise.all(
      context
        .pages()
        .filter((page) => new URL(page.url()).origin === expected)
        .map((page) => page.close())
    ),
    15_000,
    "Close old app windows"
  );
}

export async function relaunchUpdatedApp(context, cdp, oldPage, origin) {
  await bounded(oldPage.close(), 15_000, "Close old installed window");
  return launchInstalledApp(context, cdp, origin);
}

// The old shell removes an empty composer when its route recheck finds no model.
// A fast fill can beat that answer, so check the real route before touching the box.
export async function fillSavedDraft(page, origin, text) {
  const route = await page.evaluate(async () => {
    const response = await globalThis.fetch("/api/ai/capability-route/chat");
    if (!response.ok) throw Error(`Chat route returned HTTP ${response.status}`);
    return (await response.json()).route;
  });
  if (route?.available !== true) {
    throw Error(
      `Chat fixture has no available model (${route?.reason ?? "missing route"}); configure it before typing`
    );
  }
  const box = page.locator('textarea[aria-label^="Message "]').first();
  for (let attempt = 0; attempt < 2; attempt++) {
    if (!(await box.isVisible())) {
      await page.getByRole("button", { name: "Chat with Moss", exact: true }).click();
    }
    try {
      await box.fill(text, { timeout: 5_000 });
      await page.waitForFunction(
        (expected) => {
          const input = globalThis.document.querySelector('textarea[aria-label^="Message "]');
          const saved = JSON.parse(globalThis.localStorage.getItem("moss.chatDrafts") ?? "{}");
          return input?.value === expected && Object.values(saved.drafts ?? {}).includes(expected);
        },
        text,
        { timeout: 5_000 }
      );
      return box;
    } catch (error) {
      if (attempt === 1) throw error;
      await settleAppPage(page, origin);
    }
  }
}
