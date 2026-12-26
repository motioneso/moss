/* global el, heading, muted, button, back, post, window */
"use strict";

(() => {
  // Approved M1 first run, M3 servers, M6 update states and the desktop Version row.
  const clock = (seconds) =>
    seconds
      ? new Date(seconds * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })
      : "";
  const day = (seconds) => {
    if (!seconds) return "";
    const when = new Date(seconds * 1000);
    const today = new Date();
    return when.toDateString() === today.toDateString()
      ? `Today ${clock(seconds)}`
      : `${when.toLocaleDateString()} ${clock(seconds)}`;
  };
  const failure = (text) => el("p", { class: "connect-error", role: "alert" }, text);
  const sectionLabel = (text, ...extra) =>
    el("div", { class: "connect-section-label" }, el("span", {}, text), ...extra);
  const entry = (main, meta, ...actions) =>
    el(
      "div",
      { class: "connect-entry" },
      el(
        "div",
        {},
        el("strong", {}, main),
        meta ? el("div", { class: "connect-muted" }, meta) : ""
      ),
      actions.length ? el("div", { class: "connect-actions" }, ...actions) : ""
    );

  function firstRunScreen(s) {
    const choice = (title, detail, message) =>
      el(
        "button",
        {
          class: "jds-card jds-card--interactive connect-choice",
          type: "button",
          onclick: () => post(message)
        },
        el("strong", {}, title),
        muted(detail)
      );
    return [
      heading("Where does your Moss live?"),
      s && s.error ? failure(s.error) : "",
      el(
        "div",
        { class: "connect-choices" },
        choice("This computer", "Moss runs here.", { do: "this-computer" }),
        choice("Another computer", "Connect to a Moss you already run.", { do: "another" })
      ),
      el(
        "div",
        { class: "connect-actions connect-actions--start" },
        button("Restore a backup", "secondary", () => post({ do: "restore" })),
        button("Move from Docker", "secondary", () => post({ do: "docker-import" }))
      )
    ];
  }

  function diskScreen(s) {
    const badge = {
      on: ["pine", "On"],
      off: ["amber", "Off"],
      unknown: ["neutral", "Unknown"]
    }[s.disk] || ["neutral", "Unknown"];
    return [
      heading("Disk encryption"),
      el(
        "div",
        { class: "connect-entry" },
        el("div", {}, el("strong", {}, "Disk encryption")),
        el(
          "div",
          { class: "connect-actions" },
          el("span", { class: `jds-badge jds-badge--${badge[0]}`, "data-disk": s.disk }, badge[1]),
          s.disk === "on"
            ? ""
            : button("Open disk settings", "secondary", () => post({ do: "disk-settings" }))
        )
      ),
      el(
        "div",
        { class: "connect-actions" },
        button("Continue", "primary", () => post({ do: "disk-continue" }))
      )
    ];
  }

  function versionText(row) {
    if (!row) return "";
    const parts = [row.version || "—"];
    if (row.failed) parts.push("Could not check");
    else if (row.latest && row.latest !== row.version) parts.push(`${row.latest} is ready`);
    else if (row.checkedAt) parts.push("Up to date");
    if (row.checkedAt) parts.push(`Checked ${clock(row.checkedAt)}`);
    return parts.join(" · ");
  }

  function serversScreen(s) {
    const extra = s.extra || {};
    const local = s.servers.find((server) => server.local);
    const rows = s.servers.map((server) => {
      const meta = [
        server.local ? "" : "Another computer",
        server.version ? `Moss ${server.version}` : "",
        server.local && server.backup && server.backup.verified
          ? `Backed up ${day(server.backup.at)}`
          : ""
      ]
        .filter(Boolean)
        .join(" · ");
      return entry(
        server.name,
        meta || server.detail,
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
      );
    });
    const facts = local
      ? el(
          "div",
          { class: "connect-result" },
          sectionLabel("This computer"),
          el(
            "dl",
            { class: "restore-facts", "aria-label": "This computer" },
            el("dt", {}, "Status"),
            el("dd", {}, local.state),
            el("dt", {}, "Version"),
            el("dd", {}, versionText(extra.update) || local.version || "—"),
            el("dt", {}, "Last backup"),
            el(
              "dd",
              {},
              local.backup
                ? `${day(local.backup.at)}${local.backup.verified ? " · Verified" : ""}`
                : "None yet"
            ),
            el("dt", {}, "Sharing"),
            el("dd", {}, local.sharing ? "On" : "Off"),
            el("dt", {}, "Starts"),
            el("dd", {}, extra.login ? "When you sign in" : "When you open Moss")
          ),
          el(
            "div",
            { class: "connect-actions connect-actions--start" },
            local.state === "Running"
              ? button("Back up now", "secondary", () => post({ do: "backups", id: local.id }))
              : "",
            button("Check for updates", "secondary", () => post({ do: "check-updates" }))
          )
        )
      : "";
    return [
      sectionLabel(
        "Servers",
        button("Add", "quiet", () => post({ do: "first-run" }))
      ),
      s.servers.length
        ? el("div", { class: "connect-servers" }, ...rows)
        : el(
            "div",
            { class: "jds-empty", role: "status" },
            el("div", { class: "jds-empty__title" }, "No servers yet"),
            el(
              "div",
              { class: "jds-empty__actions" },
              button("Add a server", "primary", () => post({ do: "first-run" }))
            )
          ),
      facts,
      el(
        "div",
        { class: "connect-actions connect-actions--start" },
        button("New server here", "secondary", () => post({ do: "new-server" })),
        button("Desktop settings", "secondary", () => post({ do: "desktop" }))
      )
    ];
  }

  // The last result for each desktop control. The screen redraws from scratch after every
  // change, so the line and its settle time live here.
  const desktopResults = {};

  function desktopScreen(s) {
    const row = s.version;
    if (s.result) desktopResults[s.result.control] = { ...s.result, at: Date.now() };
    const statusFor = (control) => {
      const host = el("p", { "aria-live": "polite" });
      const result = desktopResults[control];
      if (result && window.MossStatus) {
        const line = window.MossStatus.line(host);
        if (result.ok) line.done(result.text, "Saved", result.at);
        else
          line.failed(
            result.text,
            result.retry ? () => post(result.retry) : undefined,
            result.code
          );
      }
      return host;
    };
    const switchFor = (label, checked, onchange) => {
      const input = el("input", { type: "checkbox", "aria-label": label });
      input.checked = checked;
      input.addEventListener("change", () => onchange(input.checked));
      return el(
        "label",
        { class: "jds-switch" },
        input,
        el("span", { class: "jds-switch__track" }, el("span", { class: "jds-switch__thumb" }))
      );
    };
    return [
      back("Servers", { do: "servers" }),
      heading("Desktop settings"),
      muted(
        s.tray
          ? "Closing the window keeps Moss in the tray. Click its icon to open Moss again."
          : "The tray is unavailable. Closing the window quits the app; servers keep running."
      ),
      row
        ? entry(
            "Version",
            versionText(row),
            button("Check now", "secondary", () => post({ do: "check-updates" }))
          )
        : "",
      row
        ? el(
            "div",
            { class: "connect-entry" },
            el("div", {}, el("strong", {}, "Update automatically")),
            switchFor("Update automatically", !!s.autoUpdate, (enabled) =>
              post({ do: "auto-update", enabled })
            )
          )
        : "",
      row ? statusFor("auto-update") : "",
      s.supported
        ? el(
            "div",
            { class: "connect-actions connect-actions--start" },
            button(s.login ? "Turn off start at login" : "Start Moss at login", "secondary", () =>
              post({ do: "login", enabled: !s.login })
            ),
            button(
              s.notifications ? "Turn off notifications" : "Allow desktop notifications",
              "secondary",
              () => post({ do: "notifications", enabled: !s.notifications })
            ),
            s.notifications
              ? button("Send test notification", "secondary", () =>
                  post({ do: "test-notification" })
                )
              : ""
          )
        : muted("Desktop integration is unavailable on this system."),
      s.supported ? statusFor("integration") : "",
      muted(
        "Notifications report server connections and stops. While connected, new reminders and chat replies appear when the server page is in the background. Notification text stays in Moss."
      ),
      button("Quit app", "quiet", () => post({ do: "quit" }))
    ];
  }

  function updateReadyScreen(s) {
    return [
      el(
        "div",
        { class: "jds-dialog connect-dialog", role: "dialog", "aria-labelledby": "update-title" },
        el(
          "div",
          { class: "jds-dialog__head" },
          el(
            "div",
            { class: "jds-dialog__heading" },
            el(
              "div",
              { class: "jds-dialog__title", id: "update-title" },
              `Moss ${s.version} is ready`
            )
          )
        ),
        el(
          "div",
          { class: "jds-dialog__foot" },
          button("Later", "quiet", () => post({ do: "update-later" })),
          button("Update now", "primary", () => post({ do: "update-now" }))
        )
      )
    ];
  }

  function updatingScreen(s) {
    const steps = [
      "Downloaded",
      "Signature checked",
      "Backed up",
      "Updating your data",
      "Checking",
      "Switching over"
    ];
    return [
      sectionLabel(`Updating to ${s.version}`),
      el(
        "ol",
        { class: "connect-progress", "aria-label": "Update progress" },
        ...steps.map((label, index) =>
          el(
            "li",
            index < s.done ? { class: "done" } : index === s.done ? { "aria-current": "step" } : {},
            label
          )
        )
      )
    ];
  }

  function updateFailedScreen(s) {
    const needsHelp = s.code === "app_update_recovery_needed";
    const details = el("p", { class: "connect-muted connect-code", hidden: "" }, s.code || "");
    return [
      sectionLabel("Update failed"),
      failure(s.message),
      el(
        "div",
        { class: "connect-actions connect-actions--start" },
        needsHelp ? button("Restore last backup", "primary", () => post({ do: "restore" })) : "",
        button("Show details", needsHelp ? "quiet" : "secondary", () => {
          details.hidden = !details.hidden;
        }),
        button("Servers", "quiet", () => post({ do: "servers" }))
      ),
      details
    ];
  }

  function updateStatusScreen(s) {
    const body =
      s.status === "checking"
        ? [el("p", { role: "status" }, "Checking for updates…")]
        : s.status === "error"
          ? [
              failure(s.message || "Could not check for updates."),
              el(
                "div",
                { class: "connect-actions connect-actions--start" },
                button("Retry", "primary", () => post({ do: "check-updates" }))
              )
            ]
          : [el("p", { role: "status" }, "Moss is up to date.")];
    return [back("Servers", { do: "servers" }), sectionLabel("Updates"), ...body];
  }

  window.mossAppScreens = {
    firstRun: firstRunScreen,
    disk: diskScreen,
    servers: serversScreen,
    desktop: desktopScreen,
    updateReady: updateReadyScreen,
    updating: updatingScreen,
    updateFailed: updateFailedScreen,
    updateStatus: updateStatusScreen
  };
})();
