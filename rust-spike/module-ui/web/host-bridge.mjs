/* global document */
/** The theme a page is showing now, read from its root element. */
export function pageTheme(root) {
  return {
    theme: root.getAttribute("data-theme") || "light",
    colorMode: root.getAttribute("data-color-mode") === "dark" ? "dark" : "light",
    clock: root.getAttribute("data-clock") === "12" ? "12" : "24"
  };
}

/** Supply the verified screenUrl to bind and open the initial document. Commands use its
 * document's transferred port; later frame loads revoke the connection.
 * `request` runs the signed-in own-module route;
 * `themeRoot` is the element carrying the page theme, and the screen follows it as it changes;
 * theme/navigation/chat/open/save callbacks belong to the host. Account session credentials stay there. */
export function connectModuleFrame(
  frame,
  moduleId,
  {
    request,
    theme,
    navigate,
    present,
    shade,
    chat,
    open,
    save,
    screenUrl,
    hostWindow = globalThis.window,
    minimumHeight = 160,
    fixedHeight = false,
    shown = () => {},
    failed = () => {},
    resized,
    themeRoot = null,
    bootstrapToken = null
  }
) {
  if (!/^[a-z][a-z0-9-]*(\.[a-z][a-z0-9-]*)*$/.test(moduleId)) throw new Error("Invalid module");
  if (
    screenUrl !== undefined &&
    (typeof screenUrl !== "string" ||
      !screenUrl.startsWith(`/module-ui/${moduleId}/`) ||
      /[\\?#\s]/.test(screenUrl) ||
      new URL(screenUrl, "https://moss.invalid").pathname !== screenUrl)
  )
    throw new Error("Invalid screen URL");
  if (bootstrapToken !== null && !/^[a-f0-9]{32}$/.test(bootstrapToken))
    throw new Error("Invalid bootstrap token");
  if (screenUrl !== undefined && bootstrapToken !== null)
    throw new Error("Choose one verified screen opener");
  const documentKey =
    screenUrl === undefined
      ? null
      : Array.from(globalThis.crypto.getRandomValues(new Uint8Array(32)), (byte) =>
          byte.toString(16).padStart(2, "0")
        ).join("");
  if (![0, 160].includes(minimumHeight)) throw new Error("Invalid frame minimum");
  let live = true;
  let commandPort;
  let themeWatch;
  let loaded = false;
  const pending = new Set();
  const hasControl = (value) => [...value].some((c) => c.charCodeAt(0) < 32);
  const listener = async (event) => {
    if (!live) return;
    const message = event.data;
    if (message?.channel === "moss.module.v1" && message.type === "painted") {
      reveal();
      return;
    }
    if (
      !message ||
      message.channel !== "moss.module.v1" ||
      typeof message.id !== "string" ||
      message.id.length > 100 ||
      !message.id ||
      pending.has(message.id) ||
      pending.size >= 32
    )
      return;
    const replyPort = event.ports?.[0];
    if (!replyPort || typeof replyPort.postMessage !== "function") return;
    pending.add(message.id);
    const reply = (body) => {
      if (live) replyPort.postMessage({ channel: "moss.module.v1", id: message.id, ...body });
    };
    try {
      let result;
      switch (message.type) {
        case "request": {
          const { method, path, body = null } = message;
          if (
            !["GET", "POST", "PUT", "PATCH", "DELETE"].includes(method) ||
            typeof path !== "string" ||
            !path.startsWith("/") ||
            path.startsWith("//") ||
            /[\\#]/.test(path) ||
            hasControl(path) ||
            path.length > 16384
          )
            throw new Error();
          const url = new URL(`/api/m/${moduleId}${path}`, "https://moss.invalid");
          if (
            !url.pathname.startsWith(`/api/m/${moduleId}/`) ||
            url.origin !== "https://moss.invalid"
          )
            throw new Error();
          if (JSON.stringify(body).length > 1024 * 1024) throw new Error();
          // Today opens several panels at once against the host's bounded dispatch slots.
          // Retry busy reads here so both embedded sections and full screens can recover.
          // Writes are never replayed, and navigating away revokes any waiting retry.
          for (let attempt = 0; ; attempt++) {
            try {
              result = await request(method, url.pathname + url.search, body);
              break;
            } catch (error) {
              if (!live) return;
              if (method !== "GET" || error?.status !== 429 || attempt >= 20) throw error;
              await new Promise((resolve) => setTimeout(resolve, 500));
              if (!live) return;
            }
          }
          break;
        }
        case "theme":
          result = await theme();
          break;
        case "navigate": {
          if (
            typeof message.path !== "string" ||
            !/^\/(?!\/)/.test(message.path) ||
            /[\\]/.test(message.path) ||
            hasControl(message.path)
          )
            throw new Error();
          result = await navigate(message.path);
          break;
        }
        case "open": {
          // Only plain web addresses leave the app, and only through the host's own callback.
          let target;
          try {
            target = new URL(message.url);
          } catch {
            throw new Error();
          }
          if (
            typeof message.url !== "string" ||
            message.url.length > 4096 ||
            hasControl(message.url) ||
            !["http:", "https:"].includes(target.protocol) ||
            typeof open !== "function"
          )
            throw new Error();
          result = await open(target.href);
          break;
        }
        case "chat": {
          if (typeof message.text !== "string" || message.text.length > 16384) throw new Error();
          result = await chat(message.text);
          break;
        }
        case "save": {
          // A frame may not download for itself, so the host saves one small page it checks.
          const { filename, contentType, text } = message;
          if (
            typeof save !== "function" ||
            typeof filename !== "string" ||
            !/^[A-Za-z0-9][A-Za-z0-9_-]{0,100}(\.[A-Za-z0-9_-]{1,40})*\.html$/.test(filename) ||
            contentType !== "text/html; charset=utf-8" ||
            typeof text !== "string" ||
            new TextEncoder().encode(text).length > 8 * 1024 * 1024
          )
            throw new Error();
          result = await save({ filename, contentType, text });
          break;
        }
        case "present": {
          if (typeof message.modal !== "boolean" || typeof present !== "function")
            throw new Error();
          result = await present(message.modal);
          break;
        }
        case "shade": {
          if (typeof message.on !== "boolean" || typeof shade !== "function") throw new Error();
          result = await shade(message.on);
          break;
        }
        case "resize": {
          if (!Number.isFinite(message.height)) throw new Error();
          const height = Math.min(10000, Math.max(minimumHeight, Math.ceil(message.height)));
          if (!fixedHeight) frame.style.height = `${height}px`;
          if (resized) resized(height);
          result = null;
          break;
        }
        default:
          throw new Error();
      }
      reply({ ok: true, result });
    } catch (error) {
      const status = Number.isInteger(error?.status) && error.status >= 400 && error.status < 600;
      const detail = status && JSON.stringify(error.body ?? null).length <= 4096;
      reply({
        ok: false,
        error: "Moss could not finish this request",
        ...(status ? { status: error.status } : {}),
        ...(detail ? { body: error.body ?? null } : {})
      });
    } finally {
      pending.delete(message.id);
      replyPort.close();
    }
  };
  // The screen reports its first themed frame. The timer covers one that never does.
  let revealTimer;
  let giveUpTimer;
  let plainTimer;
  const reveal = () => {
    clearTimeout(revealTimer);
    if (frame.style) frame.style.visibility = "";
    shown();
  };
  const revealSoon = () => {
    revealTimer ??= setTimeout(reveal, 400);
  };
  const connect = (event) => {
    if (
      !live ||
      commandPort ||
      event.source !== frame.contentWindow ||
      event.origin !== "null" ||
      event.data?.channel !== "moss.module.v1" ||
      event.data?.type !== "connect" ||
      (documentKey !== null && event.data?.documentKey !== documentKey) ||
      (bootstrapToken !== null && event.data?.bootstrapToken !== bootstrapToken)
    )
      return;
    const port = event.ports?.[0];
    if (!port || typeof port.postMessage !== "function") return;
    commandPort = port;
    clearTimeout(giveUpTimer);
    clearTimeout(plainTimer);
    port.onmessage = listener;
    port.start();
    if (themeRoot) {
      const tell = () =>
        port.postMessage({ channel: "moss.module.v1", type: "theme", ...pageTheme(themeRoot) });
      themeWatch = new hostWindow.MutationObserver(tell);
      themeWatch.observe(themeRoot, {
        attributes: true,
        attributeFilter: ["data-theme", "data-color-mode", "data-clock"]
      });
      tell();
    }
    revealSoon();
    hostWindow.removeEventListener("message", connect);
  };
  const onLoad = () => {
    // postMessage queues a task: the initial document's load may be delivered
    // before its connect message. Either initial ordering is valid; a subsequent
    // load always revokes the one-shot bridge, even if it never connected.
    // Legacy callers without a keyed URL retain the original fail-closed timing.
    if (loaded || (!commandPort && documentKey === null && bootstrapToken === null)) dispose();
    loaded = true;
    if (!live || commandPort) return;
    // A screen whose files never arrived loads but never connects. It stays hidden, then fails.
    giveUpTimer = setTimeout(() => {
      dispose();
      failed();
    }, 15_000);
    // A screen with a script normally connects before this, and then nothing is read twice.
    plainTimer = setTimeout(showPlainPage, 500);
  };
  // A page without a script has nothing to connect, so it shows as it is.
  const showPlainPage = async () => {
    try {
      const page = await hostWindow.fetch(frame.src.split("#")[0]);
      const html = /^text\/html\b/i.test(page.headers.get("content-type") ?? "");
      if (!page.ok || page.redirected || !html) return;
      if (/<script/i.test(await page.text()) || !live || commandPort) return;
      clearTimeout(giveUpTimer);
      reveal();
    } catch {
      // The timer above reports the failure.
    }
  };
  hostWindow.addEventListener("message", connect);
  const dispose = () => {
    live = false;
    clearTimeout(giveUpTimer);
    clearTimeout(plainTimer);
    reveal();
    themeWatch?.disconnect();
    pending.clear();
    hostWindow.removeEventListener("message", connect);
    commandPort?.close();
    frame.removeEventListener("load", onLoad);
  };
  frame.addEventListener("load", onLoad);
  if (documentKey !== null) frame.src = `${screenUrl}#moss-frame=${documentKey}`;
  return dispose;
}

/** Open only the installer's verified same-origin screen. A fresh fragment token pins
 * the initial document even when its queued postMessage arrives after the first load.
 * No token is sent to a replacement document; every later load still revokes the bridge.
 * Signed initial package code is trusted to hold its token, like its private reply ports.
 */
// Reads where a module's screen lives, waiting while the server is busy or still starting modules.
export async function readScreen(moduleId, path, options = {}) {
  const { read = fetch, tries = 20, pause = 500, ...init } = options;
  const address = `/api/modules/${encodeURIComponent(moduleId)}/screen?path=${encodeURIComponent(path)}`;
  for (let left = tries; ; left -= 1) {
    const response = await read(address, { credentials: "same-origin", ...init });
    if (![429, 503].includes(response.status) || left <= 0) return response;
    await new Promise((done) => setTimeout(done, pause));
  }
}

// One failure line inside a section, with "Try again" at its end.
export function failureLine(message, retry) {
  const line = document.createElement("p");
  line.className = "jds-hint jds-hint--error";
  line.setAttribute("role", "alert");
  const button = document.createElement("button");
  button.type = "button";
  button.className = "jds-btn jds-btn--link";
  button.textContent = "Try again";
  button.onclick = retry;
  line.append(`${message} `, button);
  return line;
}

// The heading of a section that did not load. It keeps the section's place on the page.
export function sectionTitle(text) {
  const head = document.createElement("div");
  head.className = "jds-section-head jds-section-head--rule";
  const title = document.createElement("h2");
  title.className = "jds-section-head__title";
  title.textContent = text;
  head.append(title);
  return head;
}

export function openModuleFrame(frame, moduleId, verifiedSrc, callbacks) {
  const hostWindow = callbacks.hostWindow ?? globalThis.window;
  const url = new URL(verifiedSrc, hostWindow.location.href);
  if (
    url.origin !== hostWindow.location.origin ||
    !url.pathname.startsWith(`/module-ui/${moduleId}/`)
  )
    throw new Error("Use the verified module screen URL");
  const bootstrapToken = Array.from(hostWindow.crypto.getRandomValues(new Uint8Array(16)), (byte) =>
    byte.toString(16).padStart(2, "0")
  ).join("");
  const shown = callbacks.themeRoot ? pageTheme(callbacks.themeRoot) : null;
  url.hash = new URLSearchParams({
    "moss-bootstrap": bootstrapToken,
    ...(shown
      ? {
          "moss-theme": shown.theme,
          "moss-mode": shown.colorMode,
          "moss-clock": shown.clock
        }
      : {})
  }).toString();
  const dispose = connectModuleFrame(frame, moduleId, { ...callbacks, bootstrapToken });
  // Dark mode would flash light while the screen loads, so it shows once it has painted the theme.
  if (frame.style) frame.style.visibility = "hidden";
  frame.src = url.href;
  return dispose;
}
