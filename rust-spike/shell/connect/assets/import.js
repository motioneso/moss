/* global el, heading, muted, button, post, window, document */
"use strict";

// Approved M7 Move from Docker. Every fact renders from the server-side import report.
const moduleName = (item) => item.module_id || item.id || item.kind || String(item);
const names = (items) => (items || []).map(moduleName).join(", ") || "None";
// Features the old app had built in. They are turned on here because their data moved.
const titled = (ids) =>
  (ids || []).map((id) => id.charAt(0).toUpperCase() + id.slice(1)).join(", ") || "None";
const draftWarning = () =>
  el(
    "p",
    { class: "connect-muted", role: "note", "data-draft-warning": "" },
    "Unsent chat messages stay in the old browser and won't appear here—ask everyone to send or copy them before moving."
  );
function sizeText(bytes) {
  if (!bytes) return "—";
  if (bytes >= 1_000_000_000) return `${(bytes / 1_000_000_000).toFixed(1)} GB`;
  return `${Math.max(1, Math.round(bytes / 1_000_000))} MB`;
}

function factsList(facts) {
  const list = el("dl", { class: "restore-facts" });
  const from = Array.isArray(facts.sourceVersion)
    ? facts.sourceVersion
        .map((entry) => entry.version || entry.image || "")
        .filter(Boolean)
        .join(", ")
    : facts.sourceVersion;
  const collisions = (facts.filenameCollisions || []).map((entry) =>
    typeof entry === "string" ? entry : `${entry.first} / ${entry.second}`
  );
  for (const [label, value] of [
    ["From", from || "—"],
    ["Accounts", facts.accounts ?? "—"],
    ["Size", sizeText(facts.archiveBytes)],
    ["Space needed", sizeText(facts.requiredFreeBytes)],
    ["Will turn on at first start", titled(facts.modulesTurnedOn)],
    ["Not carried over", names(facts.modulesNotPorted)],
    ["Files with the same name", collisions.length ? collisions.join(", ") : "None"],
    [
      "Sign-ins that do not move",
      (facts.unportableCredentials || []).length
        ? (facts.unportableCredentials || []).map(moduleName).join(", ")
        : "None"
    ]
  ]) {
    list.append(el("dt", {}, label), el("dd", {}, String(value)));
  }
  return list;
}

// One row per captured folder. Folders that move to Moss take a name chosen here; inactive
// ones keep their own place and only show where they came from.
function folderRows(s, inputs) {
  const rows = [];
  for (const folder of s.folders || []) {
    const id = `import-folder-${rows.length}`;
    if (folder.fixed) {
      rows.push(
        el(
          "div",
          { class: "jds-field" },
          el("span", { class: "jds-label" }, folder.from),
          muted(`Kept inactive in preserved/${folder.root}`)
        )
      );
      continue;
    }
    const input = el("input", {
      class: "jds-input",
      id,
      type: "text",
      value: folder.name,
      autocomplete: "off",
      spellcheck: "false",
      "aria-label": `Folder name for ${folder.from}`
    });
    inputs[folder.root] = input;
    input.addEventListener("input", () => {
      // An unchecked name is never applied, so Move waits for the next check.
      const stale = document.querySelector("[data-move]");
      if (stale) stale.disabled = true;
    });
    rows.push(
      el(
        "div",
        { class: "jds-field" },
        el("label", { class: "jds-label", for: id }, folder.from),
        input,
        muted("Moves into vault/ under this name.")
      )
    );
  }
  return rows;
}

// Names the move cannot place, one line each with the reason, and the way to start the old app
// again. The export stops the old app, so a refusal must say how to bring it back.
function shellQuote(text) {
  return /^[A-Za-z0-9._/-]+$/.test(text) ? text : `'${text.replaceAll("'", `'\\''`)}'`;
}

function refusedFiles(facts, s) {
  if (!facts || facts.canStage !== false || s.error) return [];
  const bad = facts.unportableFilenames || [];
  const base = String(s.file || "moss.mossbak")
    .split(/[\\/]/)
    .pop()
    .replace(/\.[^.]*$/, "");
  const lines = [
    ...bad.map((entry) => (typeof entry === "string" ? entry : `${entry.name}: ${entry.reason}`)),
    ...(facts.filenameCollisions || []).map(
      (entry) =>
        `${entry.first} and ${entry.second}: the same name once capital letters and accent spelling are ignored`
    )
  ];
  return [
    el(
      "p",
      { class: "connect-error", role: "alert" },
      lines.length
        ? "These files cannot move as they are:"
        : "Some file names cannot move. Rename them on the Docker computer, then export again."
    ),
    ...lines.map((line) => muted(line)),
    muted(
      "The export stopped your old Moss. If you have not moved this data into Moss, start it again on the Docker computer with: " +
        `moss-docker-export start-old-app ${shellQuote(base + ".fence.json")} --nothing-imported` +
        ". The receipt file is in the folder you exported to. Never use this after Activate."
    )
  ];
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
  const inputs = {};
  const folders = facts ? folderRows(s, inputs) : [];
  const check = button("Check export", "primary", () => {
    const value = words.value;
    words.value = "";
    const destinations = {};
    for (const [root, input] of Object.entries(inputs)) destinations[root] = input.value;
    post({ do: "import-check", words: value, destinations });
  });
  check.disabled = !s.file;
  const move = button("Move", "primary", () => post({ do: "import-move" }));
  move.disabled = !facts || facts.canStage === false;
  move.setAttribute("data-move", "");
  const choose = button("Choose file", "secondary", () => {
    if (window.mossImportChoose) window.mossImportChoose();
    else post({ do: "import-pick" });
  });
  return [
    heading("Move from Docker"),
    draftWarning(),
    el("p", { class: "jds-eyebrow" }, "1 · Export"),
    muted("On the computer that runs Docker, run: moss-export --out moss.mossbak"),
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
    el("p", { class: "jds-eyebrow" }, "2 · Check"),
    facts ? factsList(facts) : muted("Choose an export file."),
    folders.length ? el("p", { class: "jds-eyebrow" }, "Folders") : "",
    ...folders,
    folders.length ? muted("Change a name, then choose Check export again.") : "",
    facts && facts.sharedInstallNotice
      ? el("p", { class: "connect-muted", role: "note" }, facts.sharedInstallNotice)
      : "",
    facts ? el("p", { class: "connect-muted" }, "Every account moves together.") : "",
    ...refusedFiles(facts, s),
    el("p", { class: "jds-eyebrow" }, "3 · Move"),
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

// Records Rust wrote after the move. The old app will not have them. Counts per module, then the
// record IDs per table. Row content is never shown.
function rollbackList(branch) {
  const list = branch.list || {};
  const total = list.total || {};
  const box = el(
    "section",
    { class: "connect-report", "data-rollback-list": "true" },
    el(
      "p",
      { role: "status" },
      `Rolled back after writes. Kept as a separate copy (backup ${branch.backup?.id ?? "—"}). The old app will not have ${total.added ?? 0} new, ${total.changed ?? 0} changed and ${total.removed ?? 0} removed records.`
    )
  );
  for (const module of list.modules || []) {
    const part = el(
      "details",
      {},
      el(
        "summary",
        {},
        `${module.module}: ${module.added} new, ${module.changed} changed, ${module.removed} removed`
      )
    );
    for (const [table, kinds] of Object.entries(module.tables || {})) {
      for (const [label, ids] of [
        ["New", kinds.added],
        ["Changed", kinds.changed],
        ["Removed", kinds.removed]
      ]) {
        if (ids && ids.length)
          part.append(el("p", {}, `${table} ${label.toLowerCase()}: ${ids.join(", ")}`));
      }
    }
    box.append(part);
  }
  return box;
}

function importResultScreen(s) {
  const report = s.reconciliation || {};
  const verified = report.verified || {};
  const before = report.preflight || {};
  const inactive = names(before.modulesNotPorted);
  const fileCount = verified.fileHashes
    ? Object.keys(verified.fileHashes).length
    : (verified.files ?? "—");
  const tableCount =
    verified.tables && typeof verified.tables === "object"
      ? Object.keys(verified.tables).length
      : (verified.tables ?? "—");
  const list = el("dl", { class: "restore-facts" });
  for (const [label, value] of [
    ["Data", `${verified.accounts ?? "—"} accounts, ${tableCount} tables checked`],
    ["Files", `${fileCount} files match`],
    ["Keys", `${verified.credentialsOpened ?? "—"} keys open`],
    ["Will turn on at first start", titled(before.modulesTurnedOn)],
    ["Not carried over", inactive]
  ]) {
    list.append(el("dt", {}, label), el("dd", {}, String(value)));
  }
  const children = [
    heading("Move checked"),
    el("p", { role: "status" }, `Copied ${before.accounts ?? "—"} accounts.`),
    list,
    s.error ? el("p", { class: "connect-error", role: "alert", "data-code": s.code }, s.error) : ""
  ];
  if (s.showReport) {
    children.push(
      el(
        "pre",
        { class: "connect-report" },
        `Accounts checked: ${verified.accounts ?? "—"}\nTables checked: ${tableCount}\nFiles checked: ${fileCount}\nKeys opened: ${verified.credentialsOpened ?? "—"}\nWill turn on at first start: ${titled(before.modulesTurnedOn)}\nNot carried over: ${inactive}\nWorkers started: ${report.workersStarted ? "yes" : "no"}`
      )
    );
    if (s.rollbackBranch) children.push(rollbackList(s.rollbackBranch));
  }
  children.push(
    draftWarning(),
    el(
      "div",
      { class: "connect-actions" },
      button("Show report", "quiet", () => post({ do: "import-report" })),
      button("Activate this Moss", "primary", () => post({ do: "import-activate" }))
    )
  );
  return children;
}

function importDoneScreen(s) {
  return [
    heading("This Moss is active"),
    muted("Your Docker Moss has moved. Sign in with your existing Moss account."),
    ...(s.sharingReminder
      ? [
          muted(
            "Phones and other computers can reach Moss directly again once you turn on Sharing in Moss settings."
          )
        ]
      : []),
    ...(s.frontPort
      ? [
          muted(
            "Your https link through a proxy needs one change. Point the proxy at https on port " +
              s.frontPort +
              " of this computer and let it accept this Moss's own certificate and keep the original Host header. Your link then works without turning on Sharing, and anyone who can reach that proxy can reach Moss. Sharing is only needed for phones and other computers that reach Moss directly, and it asks your computer for administrator approval to open the port."
          )
        ]
      : []),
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
