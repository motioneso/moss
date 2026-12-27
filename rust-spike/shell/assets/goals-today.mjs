/* global HTMLElement, customElements, document */
import {
  failureLine,
  openModuleFrame,
  pageTheme,
  readScreen,
  sectionTitle
} from "/module-shared/host-bridge.mjs";

// Only the shell owns the signed-in requests. The package owns the Goals markup.
class GoalsToday extends HTMLElement {
  connectedCallback() {
    this.controller = new AbortController();
    void this.open(this.controller.signal);
  }
  disconnectedCallback() {
    this.controller?.abort();
    this.dispose?.();
    this.replaceChildren();
  }
  fail(signal) {
    if (signal.aborted) return;
    this.hidden = false;
    this.replaceChildren(
      sectionTitle("Long-term goals"),
      failureLine("Goals could not be loaded.", () => {
        this.replaceChildren();
        void this.open(signal);
      })
    );
  }
  async open(signal) {
    try {
      const response = await readScreen("goals", "/goals/today", { signal });
      if (response.status === 404) return; // Package not installed.
      if (!response.ok) throw new Error();
      const screen = await response.json();
      if (signal.aborted) return;
      const frame = document.createElement("iframe");
      frame.title = "Long-term goals";
      frame.className = "goals-today-frame";
      frame.setAttribute("sandbox", "allow-scripts allow-forms");
      this.replaceChildren(frame);
      this.dispose = openModuleFrame(frame, "goals", screen.src, {
        minimumHeight: 0,
        failed: () => this.fail(signal),
        resized: (height) => {
          this.hidden = height === 0;
        },
        request: async (method, path, body) => {
          const reply = await fetch(path, {
            method,
            signal,
            credentials: "same-origin",
            headers: body === null ? {} : { "content-type": "application/json" },
            body: body === null ? undefined : JSON.stringify(body)
          });
          if (!reply.ok) throw Object.assign(new Error(), { status: reply.status });
          return reply.json();
        },
        themeRoot: document.documentElement,
        theme: () => pageTheme(document.documentElement),
        navigate: async () => {
          throw new Error();
        },
        chat: async () => {
          throw new Error();
        },
        open: async () => {
          throw new Error();
        },
        save: async () => {
          throw new Error();
        }
      });
    } catch {
      this.fail(signal);
    }
  }
}
customElements.define("moss-goals-today", GoalsToday);
