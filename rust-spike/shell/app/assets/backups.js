/* global document, window, location */
"use strict";
const byId = (id) => document.getElementById(id);
const status = byId("status");
const dialog = byId("restore-dialog");
const folderDialog = byId("folder-dialog");
let settings = null;
let selected = null;
let busy = false;
let polling = false;
const date = (seconds) => new Date(seconds * 1000).toLocaleString();
const el = (tag, text, className) => {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  if (className) node.className = className;
  return node;
};
function say(text, code) {
  status.textContent = text;
  status.setAttribute("role", code ? "alert" : "status");
  status.dataset.code = code || "";
  byId("retry").hidden = !code;
}
function setBusy(value) {
  busy = value;
  for (const button of document.querySelectorAll("main button, main select"))
    button.disabled = value;
}
async function call(path, method = "GET", body) {
  const response = await fetch(path, {
    method,
    credentials: "same-origin",
    headers: body === undefined ? {} : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body)
  });
  if (response.status === 401) {
    location.assign("/sign-in");
    throw new Error("Reading backups…");
  }
  const result = await response.json();
  if (!response.ok) {
    const error = new Error(result.message || "The backups folder is not reachable.");
    error.code = result.code;
    throw error;
  }
  return result;
}
function button(text, action, kind = "quiet") {
  const node = el("button", text, `jds-btn jds-btn--${kind} jds-btn--sm`);
  node.type = "button";
  node.disabled = busy;
  node.addEventListener("click", action);
  return node;
}
function operation(value) {
  byId("progress").hidden = true;
  byId("done").hidden = true;
  if (!value) return;
  if (value.code) {
    byId("progress").hidden = true;
    byId("done").hidden = true;
    say(value.message, value.code);
    return;
  }
  const steps = ["archive-checked", "staging-created", "data-checked", "switching"];
  byId("progress").hidden = value.step === "done";
  byId("done").hidden = value.step !== "done";
  if (value.step === "done") {
    byId("restored").textContent = `Restored ${date(value.createdAt)}.`;
    say("");
    return;
  }
  setBusy(true);
  const index = Math.max(0, steps.indexOf(value.step));
  [...byId("restore-steps").children].forEach((node, i) => {
    if (i === index) node.setAttribute("aria-current", "step");
    else node.removeAttribute("aria-current");
  });
  if (!polling) {
    polling = true;
    window.setTimeout(async () => {
      polling = false;
      try {
        paint(await call("/api/backups"));
      } catch {
        operation(value);
      }
    }, 1500);
  }
}
function paint(result) {
  say("");
  settings = result.settings;
  byId("folder").textContent = settings.folder;
  byId("schedule").value = settings.hour === null ? "off" : String(settings.hour);
  const list = byId("backups");
  list.replaceChildren();
  for (const backup of result.backups) {
    const row = el("div", undefined, "backup-row");
    row.dataset.backup = backup.id;
    const info = el("div");
    info.append(
      el("strong", date(backup.createdAt)),
      el("p", `${(backup.size / (1024 * 1024)).toFixed(1)} MB`, "backup-meta")
    );
    const actions = el("div", undefined, "backup-actions");
    if (backup.pinned) actions.append(el("span", "Pinned", "jds-badge jds-badge--steel"));
    actions.append(
      el(
        "span",
        backup.verifyFailed ? "Verify failed" : backup.verified ? "Verified" : "Not verified",
        `jds-badge jds-badge--${backup.verifyFailed ? "red" : backup.verified ? "forest" : "neutral"}`
      )
    );
    actions.append(
      button(backup.pinned ? "Unpin" : "Pin", () => act(backup.pinned ? "unpin" : "pin", backup.id))
    );
    if (backup.verifyFailed)
      actions.append(
        button("Show details", () => say("This backup is damaged.", "app_backup_verify_failed"))
      );
    if (!backup.verified) actions.append(button("Verify", () => act("verify", backup.id)));
    if (!backup.verifyFailed)
      actions.append(
        button(
          "Restore",
          () => {
            selected = backup;
            byId("restore-title").textContent = `Restore ${date(backup.createdAt)}?`;
            byId("restore-warning").textContent =
              `Changes made after ${date(backup.createdAt)} are lost.`;
            byId("words").value = "";
            dialog.showModal();
          },
          "secondary"
        )
      );
    row.append(info, actions);
    list.append(row);
  }
  if (!result.backups.length) {
    const empty = el("div", undefined, "jds-empty");
    empty.setAttribute("role", "status");
    empty.append(el("div", "No backups yet", "jds-empty__title"));
    list.append(empty);
  }
  setBusy(false);
  operation(result.operation);
  if (!busy && settings.problem) {
    const message =
      settings.problem === "app_keystore_locked"
        ? "Your key store is locked."
        : settings.problem === "app_keystore_unavailable"
          ? "No key store found."
          : settings.problem === "app_backup_disk_full"
            ? "The backups drive is full. Free some space and try again."
            : settings.problem === "app_backup_permission"
              ? "Moss is not allowed to write to the backups folder."
              : settings.problem === "app_backup_database"
                ? "Moss could not read its data to back it up."
                : settings.problem === "app_backup_failed"
                  ? "The backup failed. The server log says why."
                  : "The backups folder is not reachable.";
    say(message, settings.problem);
  }
}
async function load() {
  setBusy(true);
  say("Reading backups…");
  try {
    paint(await call("/api/backups"));
  } catch (error) {
    setBusy(false);
    say(error.message, error.code || "app_backup_unavailable");
  }
}
async function act(action, id) {
  if (busy) return;
  setBusy(true);
  say(action === "backup" ? "Backing up…" : "Reading backups…");
  try {
    paint(await call("/api/backups", "POST", { action, id }));
  } catch (error) {
    try {
      paint(await call("/api/backups"));
    } catch {
      setBusy(false);
    }
    say(error.message, error.code || "app_backup_unavailable");
  }
}
byId("back-up").addEventListener("click", () => act("backup"));
byId("retry-button").addEventListener("click", () => act("dismiss-restore"));
byId("done")
  .querySelector("a")
  .addEventListener("click", async (event) => {
    event.preventDefault();
    if (busy) return;
    const href = event.currentTarget.href;
    setBusy(true);
    try {
      await call("/api/backups", "POST", { action: "dismiss-restore" });
      location.assign(href);
    } catch (error) {
      setBusy(false);
      say(error.message, error.code || "app_backup_unavailable");
    }
  });
byId("restore-cancel").addEventListener("click", () => dialog.close());
dialog.addEventListener("close", () => {
  byId("words").value = "";
});
byId("restore-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  const words = byId("words").value;
  byId("words").value = "";
  dialog.close();
  setBusy(true);
  try {
    operation(await call("/api/backups/restore", "POST", { id: selected.id, words }));
  } catch (error) {
    setBusy(false);
    say(error.message, error.code || "app_backup_unavailable");
  }
});
byId("change-folder").addEventListener("click", () => folderDialog.showModal());
byId("folder-cancel").addEventListener("click", () => folderDialog.close());
async function save(folder) {
  setBusy(true);
  try {
    paint(
      await call("/api/backups/settings", "PUT", {
        folder,
        hour: byId("schedule").value === "off" ? null : Number(byId("schedule").value)
      })
    );
  } catch (error) {
    setBusy(false);
    say(error.message, error.code || "app_backup_unavailable");
  }
}
byId("folder-form").addEventListener("submit", (event) => {
  event.preventDefault();
  folderDialog.close();
  save(byId("folder-input").value);
});
byId("schedule").addEventListener("change", () => save());
load();
