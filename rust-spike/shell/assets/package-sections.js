/* global document, location, MutationObserver */
// The shell embeds verified package screens; the package owns its section's content and actions.
import { openModuleFrame, pageTheme } from "/module-shared/host-bridge.mjs";

const active = new Map();
async function mount(slot) {
  const moduleId = slot.dataset.moduleSection;
  let dispose = () => {};
  active.set(slot, () => dispose());
  async function load() {
    dispose();
    slot.replaceChildren();
    try {
      const response = await fetch(
        `/api/modules/${encodeURIComponent(moduleId)}/screen?path=${encodeURIComponent(slot.dataset.screenPath)}`
      );
      // Optional packages without this screen occupy no space.
      if (response.status === 404) return;
      if (!response.ok) throw new Error();
      const screen = await response.json();
      if (!slot.isConnected) return;
      const frame = document.createElement("iframe");
      frame.className = "package-section-frame";
      frame.title = screen.title;
      frame.setAttribute("sandbox", "allow-scripts allow-forms");
      const surface = document.createElement("dialog");
      surface.className = "package-section-host";
      surface.setAttribute("role", "presentation");
      surface.setAttribute("open", "");
      surface.append(frame);
      slot.append(surface);
      let overflow;
      const present = (modal) => {
        if (modal === surface.classList.contains("is-modal")) return;
        surface.close();
        surface.classList.toggle("is-modal", modal);
        if (modal) {
          overflow = document.body.style.overflow;
          document.body.style.overflow = "hidden";
          surface.showModal();
        } else {
          document.body.style.overflow = overflow;
          surface.setAttribute("open", "");
          frame.contentWindow.focus();
        }
      };
      // Escape must also release the host if a package fails to close its own modal.
      surface.addEventListener("cancel", (event) => {
        event.preventDefault();
        present(false);
      });
      const disconnect = openModuleFrame(frame, moduleId, screen.src, {
        minimumHeight: 0,
        present,
        navigate: (path) => {
          location.href = path;
        },
        resized: (height) => {
          slot.hidden = height === 0;
        },
        request: async (method, path, body) => {
          const reply = await fetch(path, {
            method,
            headers: body == null ? {} : { "content-type": "application/json" },
            body: body == null ? undefined : JSON.stringify(body)
          });
          if (!reply.ok) throw Object.assign(new Error(), { status: reply.status });
          return reply.status === 204 ? null : reply.json();
        },
        themeRoot: document.documentElement,
        theme: () => pageTheme(document.documentElement)
      });
      dispose = () => {
        if (surface.classList.contains("is-modal")) document.body.style.overflow = overflow;
        disconnect();
        surface.remove();
      };
    } catch {
      if (!slot.isConnected) return;
      const empty = document.createElement("div");
      empty.className = "jds-empty";
      empty.setAttribute("role", "status");
      empty.dataset.errorCode = `${moduleId}_today_unavailable`;
      const title = document.createElement("div");
      title.className = "jds-empty__title";
      title.textContent = "This section could not be loaded";
      const actions = document.createElement("div");
      actions.className = "jds-empty__actions";
      const retry = document.createElement("button");
      retry.type = "button";
      retry.className = "jds-btn jds-btn--secondary";
      retry.textContent = "Try again";
      retry.onclick = load;
      actions.append(retry);
      empty.append(title, actions);
      slot.replaceChildren(empty);
    }
  }
  await load();
}
function refresh() {
  for (const [slot, dispose] of active) {
    if (!slot.isConnected) {
      dispose();
      active.delete(slot);
    }
  }
  for (const slot of document.querySelectorAll("[data-module-section]")) {
    if (!active.has(slot)) void mount(slot);
  }
}
new MutationObserver(refresh).observe(document.getElementById("root"), {
  childList: true,
  subtree: true
});
refresh();
