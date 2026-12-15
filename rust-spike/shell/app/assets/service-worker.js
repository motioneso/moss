/* global self, caches */
// Replacement for the service worker the Docker-era app installed.
// It caches nothing and has no fetch handler, so every request goes to the server.
// It stays registered so existing push subscriptions keep working.

self.addEventListener("install", () => {
  self.skipWaiting();
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) => Promise.all(keys.map((key) => caches.delete(key))))
      .then(() => self.clients.claim())
      .then(() => self.clients.matchAll({ type: "window" }))
      .then((windows) =>
        Promise.all(windows.map((client) => client.navigate(client.url).catch(() => undefined)))
      )
  );
});

self.addEventListener("push", (event) => {
  if (!event.data) {
    return;
  }

  let payload;
  try {
    payload = event.data.json();
  } catch {
    return;
  }

  event.waitUntil(
    self.registration.showNotification(payload.title, {
      body: payload.body,
      icon: "/icons/icon.svg",
      // #743 security finding 8: the payload id is the tag, so if a retried delivery ever
      // reaches this device twice the second copy replaces the first instead of stacking.
      tag: typeof payload.id === "string" && payload.id.length > 0 ? payload.id : undefined,
      data: { href: payload.href ?? null }
    })
  );
});

// #743 security finding 4: a click only ever opens a page on this app's own origin. The
// server already refuses foreign links, but the payload crosses a third-party push service,
// so the browser side checks again: anything that parses to another origin (an absolute
// URL, "//host", "/\\host", or a value that does not parse) opens the app's home page.
function resolveClickTarget(href) {
  const home = new URL("/", self.location.origin).href;
  if (typeof href !== "string" || href.length === 0) {
    return home;
  }
  let target;
  try {
    target = new URL(href, self.location.origin);
  } catch {
    return home;
  }
  return target.origin === self.location.origin ? target.href : home;
}

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  const targetUrl = resolveClickTarget(event.notification.data?.href);

  event.waitUntil(
    self.clients.matchAll({ type: "window", includeUncontrolled: true }).then((clients) => {
      const existing = clients.find((client) => client.url === targetUrl);
      if (existing) {
        return existing.focus();
      }

      const anyWindow = clients[0];
      if (anyWindow) {
        return anyWindow.focus().then(() => anyWindow.navigate(targetUrl));
      }

      return self.clients.openWindow(targetUrl);
    })
  );
});
