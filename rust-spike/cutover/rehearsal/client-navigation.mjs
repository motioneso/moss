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
