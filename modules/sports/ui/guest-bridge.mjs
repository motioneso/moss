/** Theme and mode names only; the parent never supplies markup or style text. */
const THEME_NAME = /^[a-z][a-z-]{0,30}$/;
function applyTheme(guestWindow, theme, colorMode) {
  const root = guestWindow.document?.documentElement;
  if (!root) return;
  if (THEME_NAME.test(theme ?? "")) root.setAttribute("data-theme", theme);
  if (colorMode === "light" || colorMode === "dark")
    root.setAttribute("data-color-mode", colorMode);
}

/** Each reply uses a transferred MessagePort, which remains bound to this document after
 * navigation. An opaque frame cannot safely receive private replies with targetOrigin '*'. */
export function moduleClient({ guestWindow = globalThis.window, timeoutMs = 30000 } = {}) {
  const transport = new MessageChannel();
  const fragment = new URLSearchParams(guestWindow.location?.hash?.slice(1) ?? "");
  const documentKey = fragment.get("moss-frame");
  const bootstrapToken = fragment.get("moss-bootstrap");
  // The address carries the first theme so a screen is never drawn in the wrong colours.
  applyTheme(guestWindow, fragment.get("moss-theme"), fragment.get("moss-mode"));
  transport.port1.onmessage = ({ data }) => {
    if (data?.channel === "moss.module.v1" && data.type === "theme")
      applyTheme(guestWindow, data.theme, data.colorMode);
  };
  guestWindow.parent.postMessage(
    {
      channel: "moss.module.v1",
      type: "connect",
      ...(documentKey ? { documentKey } : {}),
      ...(bootstrapToken ? { bootstrapToken } : {})
    },
    "*",
    [transport.port2]
  );
  const pending = new Map();
  let nextId = 0;
  let live = true;
  let modalOpener;
  const call = (type, data = {}) =>
    new Promise((resolve, reject) => {
      if (!live || pending.size >= 32) {
        reject(new Error("Module closed or busy"));
        return;
      }
      const id = String(++nextId);
      const channel = new MessageChannel();
      const done = () => {
        pending.delete(id);
        clearTimeout(timer);
        channel.port1.close();
      };
      const timer = setTimeout(() => {
        done();
        reject(new Error("Moss did not reply"));
      }, timeoutMs);
      pending.set(id, {
        close: () => {
          done();
          reject(new Error("Module closed"));
        }
      });
      channel.port1.onmessage = (event) => {
        const reply = event.data;
        if (!reply || reply.channel !== "moss.module.v1" || reply.id !== id) return;
        done();
        if (reply.ok === true) resolve(reply.result);
        else {
          const failure = new Error("Moss could not finish this request");
          if (Number.isInteger(reply.status)) failure.status = reply.status;
          if ("body" in reply) failure.body = reply.body;
          reject(failure);
        }
      };
      transport.port1.postMessage({ ...data, channel: "moss.module.v1", id, type }, [
        channel.port2
      ]);
    });
  return {
    request: (method, path, body) => call("request", { method, path, body }),
    theme: () => call("theme"),
    navigate: (path) => call("navigate", { path }),
    chat: (text = "") => call("chat", { text }),
    open: (url) => call("open", { url }),
    async present(modal) {
      if (modal && !modalOpener) modalOpener = guestWindow.document?.activeElement;
      const result = await call("present", { modal });
      if (!modal) {
        const opener = modalOpener;
        modalOpener = undefined;
        guestWindow.requestAnimationFrame?.(() => {
          if (live && opener?.isConnected) opener.focus({ preventScroll: true });
        });
      }
      return result;
    },
    resize: (height) => call("resize", { height }),
    save: (file) => call("save", file),
    dispose() {
      live = false;
      transport.port1.close();
      for (const p of pending.values()) p.close();
      pending.clear();
    }
  };
}
