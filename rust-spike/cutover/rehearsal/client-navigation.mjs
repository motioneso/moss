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
  const created = context.waitForEvent("page", { timeout: 45_000 });
  await cdp.send("PWA.launch", { manifestId: `${origin}/` });
  const page = await created;
  await settleAppPage(page, origin);
  return page;
}
