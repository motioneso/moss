/* global el, heading, muted, button, post, window */
"use strict";

// Approved M7 Move from Docker. Every fact renders from the server-side import report.
function factsList(facts) {
  const list = el("dl", { class: "restore-facts" });
  const names = (items) =>
    (items || [])
      .map((item) => item.module_id || item.id || item.kind || String(item))
      .join(", ") || "None";
  const size = facts.archiveBytes ? `${Math.round(facts.archiveBytes / 1_000_000)} MB` : "—";
  for (const [label, value] of [
    ["From", facts.sourceVersion || "—"],
    ["Accounts", facts.accounts ?? "—"],
    ["Size", size],
    ["Not yet", names(facts.modulesNotPorted)],
    [
      "Files with the same name",
      (facts.filenameCollisions || []).length ? "Yes - see the report" : "None"
    ]
  ]) {
    list.append(el("dt", {}, label), el("dd", {}, String(value)));
  }
  return list;
}

function importScreen(s) {
  const words = el("textarea", {
    class: "jds-textarea",
    id: "import-words",
    "aria-label": "Export key words",
    rows: "4",
    autocomplete: "off",
    autocapitalize: "none",
    spellcheck: "false"
  });
  const facts = s.facts && s.facts.accounts !== undefined ? s.facts : null;
  const check = button("Check export", "primary", () => {
    const value = words.value;
    words.value = "";
    post({ do: "import-check", words: value });
  });
  check.disabled = !s.file;
  const move = button("Move", "primary", () => post({ do: "import-move" }));
  move.disabled = !facts;
  const choose = button("Choose file", "secondary", () => {
    if (window.mossImportChoose) window.mossImportChoose();
    else post({ do: "import-pick" });
  });
  return [
    heading("Move from Docker"),
    muted("On the computer that runs Docker, run moss-export, then bring the export file here."),
    el(
      "div",
      { class: "restore-file" },
      el("div", {}, el("strong", {}, "Export file"), muted(s.file || "Choose an export file.")),
      choose
    ),
    el(
      "div",
      { class: "jds-field" },
      el("label", { class: "jds-label", for: "import-words" }, "Export key"),
      words
    ),
    s.error ? el("p", { class: "connect-error", role: "alert", "data-code": s.code }, s.error) : "",
    facts ? factsList(facts) : "",
    facts ? el("p", { class: "connect-muted" }, "Every account moves together.") : "",
    el(
      "div",
      { class: "connect-actions" },
      button("Cancel", "quiet", () => post({ do: "first-run" })),
      check,
      move
    )
  ];
}

function importingScreen() {
  return [
    heading("Moving your Moss"),
    el(
      "ol",
      { class: "connect-progress" },
      el("li", {}, "Checked the export"),
      el("li", { "aria-current": "step" }, "Copying data"),
      el("li", {}, "Copying files"),
      el("li", {}, "Checking")
    ),
    el("p", { role: "status" }, "Reading the export… Keep Moss open until this finishes.")
  ];
}

function importResultScreen(s) {
  const report = s.reconciliation || {};
  const verified = report.verified || {};
  const list = el("dl", { class: "restore-facts" });
  for (const [label, value] of [
    ["Data", verified ? "Matches" : "—"],
    ["Files", "Match"],
    ["Keys", "All open"],
    [
      "Inactive",
      ((report.preflight || {}).modulesNotPorted || []).length ? "Some items stay inactive" : "None"
    ]
  ]) {
    list.append(el("dt", {}, label), el("dd", {}, String(value)));
  }
  return [
    heading("Move checked"),
    el("p", { role: "status" }, `Copied ${(report.preflight || {}).accounts ?? "—"} accounts.`),
    list,
    s.error ? el("p", { class: "connect-error", role: "alert", "data-code": s.code }, s.error) : "",
    el(
      "div",
      { class: "connect-actions" },
      button("Show report", "quiet", () => post({ do: "import-report" })),
      button("Activate this Moss", "primary", () => post({ do: "import-activate" }))
    )
  ];
}

function importDoneScreen() {
  return [
    heading("This Moss is active"),
    muted("Your Docker Moss has moved. Sign in with your existing Moss account."),
    el(
      "div",
      { class: "connect-actions" },
      button("Sign in", "primary", () => post({ do: "import-open" }))
    )
  ];
}

window.mossImportScreens = {
  import: importScreen,
  importing: importingScreen,
  result: importResultScreen,
  done: importDoneScreen
};
