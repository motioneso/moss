/** Theme and mode names only; the parent never supplies markup or style text. */
const THEME_NAME = /^[a-z][a-z-]{0,30}$/;
function applyTheme(guestWindow, theme, colorMode, clock) {
  const root = guestWindow.document?.documentElement;
  if (!root) return;
  if (THEME_NAME.test(theme ?? "")) root.setAttribute("data-theme", theme);
  if (colorMode === "light" || colorMode === "dark")
    root.setAttribute("data-color-mode", colorMode);
  if (clock === "12" || clock === "24") root.setAttribute("data-clock", clock);
}

const twelveHour = () =>
  globalThis.document?.documentElement?.getAttribute?.("data-clock") === "12";

/** Date format options for a time of day on the clock the person chose in Profile. */
export function clockOptions() {
  return twelveHour()
    ? { hour: "numeric", minute: "2-digit", hourCycle: "h12" }
    : { hour: "2-digit", minute: "2-digit", hourCycle: "h23" };
}

/** A stored "HH:MM" on the chosen clock. Text that is not a time comes back empty. */
export function clockText(stored) {
  const parts = /^(\d{1,2}):(\d{2})/.exec(stored ?? "");
  if (!parts || Number(parts[1]) > 23 || Number(parts[2]) > 59) return "";
  const hour = Number(parts[1]);
  if (!twelveHour()) return `${String(hour).padStart(2, "0")}:${parts[2]}`;
  return `${hour % 12 || 12}:${parts[2]} ${hour < 12 ? "AM" : "PM"}`;
}

/** "Today 14:05", "Yesterday 09:30" or "Mon, Dec 21, 09:30", with the year in place of the
 * weekday outside this one. A stamp that is not a date comes back empty. */
export function momentText(stamp, { now = new Date(), timeZone } = {}) {
  const date = new Date(stamp ?? NaN);
  if (Number.isNaN(date.getTime())) return "";
  const day = (d) => d.toLocaleDateString("en-CA", { timeZone });
  const time = date.toLocaleTimeString(undefined, { ...clockOptions(), timeZone });
  if (day(date) === day(now)) return `Today ${time}`;
  if (day(date) === day(new Date(now.getTime() - 86_400_000))) return `Yesterday ${time}`;
  const third =
    day(date).slice(0, 4) === day(now).slice(0, 4) ? { weekday: "short" } : { year: "numeric" };
  return `${date.toLocaleDateString(undefined, { month: "short", day: "numeric", ...third, timeZone })}, ${time}`;
}

/** Tells the page around the frame when a dialog opens or closes, so the whole window dims. */
function watchDialogs(guestWindow, tell) {
  const root = guestWindow.document?.documentElement;
  if (!root || typeof guestWindow.MutationObserver !== "function") return;
  let shown = false;
  const look = () => {
    const open = [...root.querySelectorAll(".jds-dialog-scrim, dialog:modal")].some(
      (node) => node.getClientRects().length > 0
    );
    if (open === shown) return;
    shown = open;
    tell(open);
  };
  new guestWindow.MutationObserver(look).observe(root, {
    subtree: true,
    childList: true,
    attributes: true,
    attributeFilter: ["hidden", "open"]
  });
}

/** Each reply uses a transferred MessagePort, which remains bound to this document after
 * navigation. An opaque frame cannot safely receive private replies with targetOrigin '*'. */
export function moduleClient({ guestWindow = globalThis.window, timeoutMs = 30000 } = {}) {
  const transport = new MessageChannel();
  const fragment = new URLSearchParams(guestWindow.location?.hash?.slice(1) ?? "");
  const documentKey = fragment.get("moss-frame");
  const bootstrapToken = fragment.get("moss-bootstrap");
  // The address carries the first theme and clock so a screen is never drawn with the wrong ones.
  applyTheme(
    guestWindow,
    fragment.get("moss-theme"),
    fragment.get("moss-mode"),
    fragment.get("moss-clock")
  );
  transport.port1.onmessage = ({ data }) => {
    if (data?.channel === "moss.module.v1" && data.type === "theme")
      applyTheme(guestWindow, data.theme, data.colorMode, data.clock);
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
  // The second frame starts after the first themed one is drawn.
  const nextFrame = guestWindow.requestAnimationFrame?.bind(guestWindow);
  nextFrame?.(() =>
    nextFrame(() => transport.port1.postMessage({ channel: "moss.module.v1", type: "painted" }))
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
  watchDialogs(guestWindow, (on) => call("shade", { on }).catch(() => {}));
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
