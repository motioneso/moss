/* global document, window */
// The app's own screens. Actions go to the app through window.ipc; the app answers by
// calling window.moss.show(state).
"use strict";

const post = (message) => window.ipc.postMessage(JSON.stringify(message));
const root = document.getElementById("screen");
let retryTimer = null;
let retryDelay = 2;

function el(tag, attrs = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(attrs)) {
    if (key === "onclick") node.addEventListener("click", value);
    else if (key === "class") node.className = value;
    else node.setAttribute(key, value);
  }
  for (const child of children) node.append(child);
  return node;
}

const button = (label, kind, onclick) =>
  el("button", { class: `jds-btn jds-btn--${kind}`, type: "button", onclick }, label);
const heading = (text) =>
  el("div", {}, el("p", { class: "jds-eyebrow" }, "Moss"), el("h1", {}, text));
const muted = (text) => el("p", { class: "connect-muted" }, text);
const back = (label, message) =>
  el(
    "button",
    { class: "jds-btn jds-btn--link connect-back", type: "button", onclick: () => post(message) },
    `← ${label}`
  );

function stopRetry() {
  clearTimeout(retryTimer);
  retryTimer = null;
}

const screens = {
  restore: window.mossRestoreScreens.restore,
  restoring: window.mossRestoreScreens.restoring,
  "restore-done": window.mossRestoreScreens.done,
  "docker-import": (window.mossImportScreens || {}).import,
  importing: (window.mossImportScreens || {}).importing,
  "docker-import-result": (window.mossImportScreens || {}).result,
  "docker-import-done": (window.mossImportScreens || {}).done,
  "first-run": () => [
    heading("Where does your Moss live?"),
    el(
      "div",
      { class: "connect-choices" },
      el(
        "button",
        { class: "connect-choice", type: "button", onclick: () => post({ do: "this-computer" }) },
        el("strong", {}, "This computer"),
        muted("Keep your Moss here.")
      ),
      el(
        "button",
        { class: "connect-choice", type: "button", onclick: () => post({ do: "another" }) },
        el("strong", {}, "Another computer"),
        muted("Connect to a Moss you already run.")
      ),
      el(
        "button",
        { class: "connect-choice", type: "button", onclick: () => post({ do: "docker-import" }) },
        el("strong", {}, "Move from Docker"),
        muted("Bring an export from your Docker Moss.")
      )
    )
  ],

  add: (s) => {
    const input = el("input", {
      class: "jds-input",
      id: "address",
      name: "address",
      type: "text",
      inputmode: "url",
      autocomplete: "off",
      spellcheck: "false",
      placeholder: "https://192.168.1.20:5201"
    });
    input.value = s.address || "";
    const form = el(
      "form",
      { class: "auth-form" },
      el(
        "div",
        { class: "jds-field" },
        el("label", { class: "jds-label", for: "address" }, "Address"),
        input
      ),
      muted("Use an address from Sharing on that computer."),
      s.error ? el("p", { class: "connect-error", role: "alert" }, s.error) : "",
      el(
        "div",
        { class: "connect-actions" },
        el("button", { class: "jds-btn jds-btn--primary", type: "submit" }, "Continue")
      )
    );
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      post({ do: "probe", address: input.value });
    });
    queueMicrotask(() => input.focus());
    return [
      back(s.first ? "Back" : "Servers", s.first ? { do: "first-run" } : { do: "servers" }),
      heading("Connect to another computer"),
      form
    ];
  },

  check: (s) => [
    back("Back", { do: "another", address: s.address }),
    heading(s.changed ? `${s.name} has a new certificate` : "Does this match?"),
    muted("Open Sharing on that computer and compare."),
    el("p", { class: "connect-code", id: "fingerprint" }, s.fingerprint),
    muted(s.address.replace("https://", "")),
    el(
      "div",
      { class: "connect-actions" },
      button("Cancel", "secondary", () =>
        post(s.changed ? { do: "servers" } : { do: "another", address: s.address })
      ),
      button("It matches", "primary", () =>
        post({
          do: s.changed ? "accept-new" : "confirm",
          id: s.id,
          address: s.address,
          fingerprint: s.fingerprint
        })
      )
    )
  ],

  create: (s) => {
    const input = el("input", {
      class: "jds-input",
      id: "name",
      name: "name",
      type: "text",
      autocomplete: "off",
      spellcheck: "false",
      placeholder: "work"
    });
    input.value = s.name || "";
    const form = el(
      "form",
      { class: "auth-form" },
      el(
        "div",
        { class: "jds-field" },
        el("label", { class: "jds-label", for: "name" }, "Name"),
        input
      ),
      s.error ? el("p", { class: "connect-error", role: "alert" }, s.error) : "",
      el(
        "div",
        { class: "connect-actions" },
        el("button", { class: "jds-btn jds-btn--primary", type: "submit" }, "Create")
      )
    );
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      post({ do: "create", name: input.value.trim() });
    });
    queueMicrotask(() => input.focus());
    return [back("Servers", { do: "servers" }), heading("New server on this computer"), form];
  },

  "confirm-stop": (s) => [
    back("Servers", { do: "servers" }),
    heading("Stop Moss?"),
    muted("Phones and other computers lose access until you start it again."),
    el(
      "div",
      { class: "connect-actions" },
      button("Cancel", "secondary", () => post({ do: "servers" })),
      button("Stop", "primary", () => post({ do: "confirm-stop", id: s.id }))
    )
  ],

  "stop-failed": (s) => [
    heading("Moss could not stop."),
    muted(s.reason),
    button("Servers", "secondary", () => post({ do: "servers" }))
  ],

  stopping: (s) => [heading(s.name), muted("Stopping…")],

  desktop: (s) => [
    back("Servers", { do: "servers" }),
    heading("Desktop settings"),
    muted(
      s.tray
        ? "Closing the window keeps Moss in the tray. Click its icon to open Moss again."
        : "The tray is unavailable. Closing the window quits the app; servers keep running."
    ),
    s.error ? el("p", { class: "connect-error", role: "alert" }, s.error) : "",
    s.supported
      ? el(
          "div",
          { class: "connect-actions" },
          button(s.login ? "Turn off start at login" : "Start Moss at login", "secondary", () =>
            post({ do: "login", enabled: !s.login })
          ),
          button(
            s.notifications ? "Turn off notifications" : "Allow desktop notifications",
            "secondary",
            () => post({ do: "notifications", enabled: !s.notifications })
          ),
          s.notifications
            ? button("Send test notification", "secondary", () => post({ do: "test-notification" }))
            : ""
        )
      : muted("Desktop integration is unavailable on this system."),
    muted(
      "Notifications report server connections and stops. While connected, new reminders and chat replies appear when the server page is in the background. Notification text stays in Moss."
    ),
    button("Quit app", "quiet", () => post({ do: "quit" }))
  ],

  "recovery-key": (s) => {
    if (s.loading) return [heading("Your recovery key"), muted("Making your key…")];
    if (!s.words) {
      return [
        heading("Your recovery key"),
        s.code === "app_recovery_authorization_required"
          ? ""
          : el("p", { class: "connect-error", role: "alert" }, s.reason || "No key store found."),
        el(
          "div",
          { class: "connect-actions" },
          s.code === "app_keystore_locked"
            ? button("Unlock and retry", "primary", () => post({ do: "recovery-retry" }))
            : button("Try again", "primary", () => post({ do: "recovery-retry" })),
          s.code !== "app_keystore_locked"
            ? button("Open system settings", "quiet", () => post({ do: "recovery-settings" }))
            : ""
        )
      ];
    }
    const inputs = (s.ask || []).map((position) => {
      const input = el("input", {
        class: "jds-input",
        type: "text",
        autocomplete: "off",
        spellcheck: "false",
        "data-position": String(position)
      });
      return el(
        "div",
        { class: "jds-field" },
        el("label", { class: "jds-label" }, `Word ${position}`),
        input
      );
    });
    return [
      heading("Your recovery key"),
      muted("Backups open only with these words."),
      el(
        "ol",
        { class: "connect-words", "aria-label": "Recovery words" },
        ...s.words.map((word, index) => el("li", {}, `${index + 1}. ${word}`))
      ),
      el(
        "div",
        { class: "connect-actions" },
        button("Copy", "secondary", () => {
          const copy = el("textarea", { "aria-hidden": "true" });
          copy.value = s.words.join(" ");
          root.append(copy);
          copy.select();
          document.execCommand("copy");
          copy.value = "";
          copy.remove();
        }),
        button("Print", "secondary", () => post({ do: "recovery-print" })),
        button("Save as file", "secondary", () => post({ do: "recovery-save" }))
      ),
      el("h2", {}, "Check your key"),
      el("div", { class: "connect-check" }, ...inputs),
      s.error ? el("p", { class: "connect-error", role: "alert" }, s.error) : "",
      el(
        "div",
        { class: "connect-actions" },
        button("Continue", "primary", () => {
          const checked = {};
          for (const node of root.querySelectorAll("[data-position]")) {
            checked[node.dataset.position] = node.value;
          }
          post({ do: "recovery-check", checked });
        })
      )
    ];
  },

  "setting-up": (s) => [heading(s.name), muted("Setting up. The first start can take a minute.")],

  connecting: (s) => [heading(s.name), muted("Connecting…")],

  problem: (s) => {
    const countdown = muted("");
    const nodes = [heading(`Can't reach ${s.name}`), el("p", { id: "reason" }, s.reason)];
    if (s.retry) {
      nodes.push(countdown);
      let left = retryDelay;
      const tick = () => {
        if (left <= 0) {
          retryDelay = Math.min(retryDelay * 2, 60);
          post({ do: "retry" });
          return;
        }
        countdown.textContent = `Trying again in ${left} second${left === 1 ? "" : "s"}.`;
        left -= 1;
        retryTimer = setTimeout(tick, 1000);
      };
      tick();
    }
    nodes.push(
      el(
        "div",
        { class: "connect-actions" },
        button(s.local ? "Start" : "Try again", "primary", () =>
          post({ do: s.local && s.code === "app_server_service_failed" ? "start" : "retry" })
        ),
        button("Switch server", "secondary", () => post({ do: "servers" }))
      )
    );
    return nodes;
  },

  version: (s) => [
    heading(s.title),
    muted(s.detail),
    el(
      "div",
      { class: "connect-actions" },
      button("Switch server", "secondary", () => post({ do: "servers" }))
    )
  ],

  servers: (s) => [
    heading("Servers"),
    el(
      "ul",
      { class: "connect-servers" },
      ...s.servers.map((server) =>
        el(
          "li",
          { class: "connect-server" },
          el("div", {}, el("p", {}, el("strong", {}, server.name)), muted(server.detail)),
          el(
            "div",
            { class: "connect-actions" },
            el(
              "span",
              {
                class: `jds-indicator jds-indicator--${["Running", "Reachable"].includes(server.state) ? "ready" : "idle"}`
              },
              el("span", { class: "jds-indicator__dot" }),
              el("span", {}, server.state)
            ),
            server.removable
              ? button("Remove", "quiet", () => post({ do: "remove", id: server.id }))
              : "",
            server.local && server.state === "Stopped"
              ? button("Start", "secondary", () => post({ do: "start", id: server.id }))
              : button("Open", "primary", () => post({ do: "open", id: server.id })),
            server.stoppable
              ? button("Stop", "secondary", () => post({ do: "stop", id: server.id }))
              : ""
          )
        )
      )
    ),
    el(
      "div",
      { class: "connect-actions" },
      button("New server here", "secondary", () => post({ do: "new-server" })),
      button("Add another computer", "primary", () => post({ do: "another" })),
      button("Desktop settings", "secondary", () => post({ do: "desktop" }))
    )
  ]
};

window.moss = {
  show(state) {
    stopRetry();
    // A retry passes through "connecting", so only other screens reset the growing wait.
    if (state.screen !== "problem" && state.screen !== "connecting") retryDelay = 2;
    root.replaceChildren(...screens[state.screen](state));
    document.body.dataset.screen = state.screen;
    document.body.dataset.problem = state.code ?? "";
  }
};

// Opening the app reconnects; only the owner pressing Start clears an explicit Stop.
post({ do: "retry" });
