/* global el, heading, muted, button, post, window */
"use strict";

// Approved M5 New computer panel. Selection belongs to the shell, never a backups list.
function restoreScreen(s) {
  const words = el("textarea", {
    class: "jds-textarea",
    id: "restore-words",
    "aria-label": "Recovery key words",
    rows: "4",
    autocomplete: "off",
    autocapitalize: "none",
    spellcheck: "false"
  });
  const facts = s.facts || {};
  const restore = button("Restore", "primary", () => {
    const value = words.value;
    words.value = "";
    post({ do: "restore-run", words: value });
  });
  restore.disabled = !facts.file;
  const choose = button("Choose file", "secondary", () => {
    if (window.mossRestoreChoose) window.mossRestoreChoose();
    else post({ do: "restore-pick" });
  });
  const definition = el("dl", { class: "restore-facts" });
  for (const [label, value] of [
    [
      "From",
      facts.machine ? `Moss on ${facts.machine}` : facts.file ? "—" : "Choose a backup file"
    ],
    ["Made", facts.made ? new Date(facts.made * 1000).toLocaleString() : "—"],
    ["Version", facts.version || "—"],
    ["Accounts", facts.accounts ?? "—"],
    ["Restores to", "A new Moss on this computer"]
  ]) {
    definition.append(el("dt", {}, label), el("dd", {}, String(value)));
  }
  return [
    heading("Restore a backup"),
    el(
      "div",
      { class: "restore-split" },
      el(
        "div",
        { class: "restore-form" },
        el(
          "div",
          { class: "restore-file" },
          el("div", {}, el("strong", {}, "Backup file"), muted(facts.file || "No file chosen")),
          choose
        ),
        el(
          "div",
          { class: "jds-field" },
          el("label", { class: "jds-label", for: "restore-words" }, "Recovery key"),
          words
        ),
        s.error
          ? el("p", { class: "connect-error", role: "alert", "data-code": s.code }, s.error)
          : "",
        el(
          "div",
          { class: "connect-actions" },
          button("Back", "quiet", () => post({ do: "first-run" })),
          restore
        )
      ),
      el("div", {}, el("p", { class: "jds-eyebrow" }, "This backup"), definition)
    )
  ];
}

function restoringScreen(s) {
  return [
    heading(s.finishingSetup ? "Finishing setup" : "Restoring your Moss"),
    muted(
      s.finishingSetup
        ? "Your computer may ask you to approve setup."
        : "Checking the backup and restoring to a new Moss on this computer…"
    ),
    el("p", { role: "status" }, "Keep Moss open until this finishes.")
  ];
}

function restoreDoneScreen(s) {
  const pending = s.screen === "restore-setup";
  return [
    heading(pending ? "Your backup is restored" : "Your Moss is ready"),
    pending
      ? el("p", { class: "connect-error", role: "alert", "data-code": s.code }, s.error)
      : muted("Your backup has been restored. Sign in with your existing Moss account."),
    el(
      "div",
      { class: "connect-actions" },
      button(pending ? "Finish setup" : "Sign in", "primary", () =>
        post({ do: pending ? "restore-finish" : "restore-open" })
      )
    )
  ];
}

window.mossRestoreScreens = {
  restore: restoreScreen,
  restoring: restoringScreen,
  done: restoreDoneScreen
};
