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
let scheduleSaving = false;
const { MossStatus } = window;
const scheduleLine = MossStatus.line(byId("schedule-status"));
const folderLine = MossStatus.line(byId("folder-status"));
const backupLine = MossStatus.line(byId("backup-status"));
// The last failure for each backup row; rows are rebuilt on every paint.
const rowFailures = new Map();
// Errors where trying the same thing again could help.
const retryable = (code) =>
  !code ||
  code === "app_backup_unavailable" ||
  code === "app_backup_failed" ||
  code === "app_backup_busy";
const scheduleText = (hour) =>
  hour === null ? "Daily backups off" : `Backups run daily at ${String(hour).padStart(2, "0")}:00`;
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
// A change with a time limit that passes with no answer reads as "Couldn't confirm".
async function call(path, method = "GET", body, timeout) {
  const response = await fetch(path, {
    method,
    credentials: "same-origin",
    headers: body === undefined ? {} : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: timeout && window.AbortSignal?.timeout ? window.AbortSignal.timeout(timeout) : undefined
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
function showSchedule() {
  byId("schedule").value = settings.hour === null ? "off" : String(settings.hour);
}
// A schedule reply never unlocks an action that is still running.
function paintSchedule(result) {
  if (!busy) return paint(result);
  settings = result.settings;
  showSchedule();
}
function paint(result) {
  say("");
  settings = result.settings;
  byId("folder").textContent = settings.folder;
  if (!scheduleSaving) showSchedule();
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
    const rowStatus = el("p");
    rowStatus.setAttribute("aria-live", "polite");
    const rowLine = MossStatus.line(rowStatus);
    const failure = rowFailures.get(backup.id);
    if (failure?.unknown)
      rowLine.unknown(() => {
        rowFailures.delete(backup.id);
        load();
      });
    else if (failure) rowLine.failed(failure.text, failure.retry, failure.code);
    if (backup.verifyFailed)
      actions.append(
        button("Show details", () =>
          rowLine.failed("This backup is damaged.", undefined, "app_backup_verify_failed")
        )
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
    row.append(info, actions, rowStatus);
    list.append(row);
  }
  if (!result.backups.length) {
    const empty = el("div", undefined, "jds-empty");
    empty.setAttribute("role", "status");
    empty.append(el("div", "No backups yet", "jds-empty__title"));
    list.append(empty);
  }
  setBusy(false);
  byId("schedule").disabled = scheduleSaving;
  operation(result.operation);
  if (!busy && settings.problem && byId("backup-status").dataset.code !== settings.problem) {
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
async function reread() {
  try {
    paint(await call("/api/backups"));
  } catch {
    setBusy(false);
  }
}
async function backUp() {
  if (busy) return;
  setBusy(true);
  say("");
  backupLine.working("Backing up");
  try {
    paint(await call("/api/backups", "POST", { action: "backup" }));
    backupLine.done("Backup finished", "Backed up");
  } catch (error) {
    if (MossStatus.unconfirmed(error)) {
      setBusy(false);
      backupLine.unknown(checkBackups);
      return;
    }
    // Set the line first so the repaint leaves the same problem off the page status.
    backupLine.failed(error.message, retryable(error.code) ? backUp : undefined, error.code);
    await reread();
  }
}
async function checkBackups() {
  backupLine.working("Checking");
  try {
    paint(await call("/api/backups"));
    backupLine.clear();
  } catch (error) {
    backupLine.unknown(checkBackups);
  }
}
async function act(action, id) {
  if (busy) return;
  setBusy(true);
  say(action === "dismiss-restore" ? "Reading backups…" : "");
  try {
    const result = await call("/api/backups", "POST", { action, id });
    rowFailures.delete(id);
    paint(result);
  } catch (error) {
    const unconfirmed = MossStatus.unconfirmed(error);
    if (id) {
      rowFailures.set(
        id,
        unconfirmed
          ? { unknown: true }
          : {
              text: error.message,
              retry: retryable(error.code) ? () => act(action, id) : undefined,
              code: error.code
            }
      );
      await reread();
    } else {
      await reread();
      say(error.message, error.code || "app_backup_unavailable");
    }
  }
}
byId("back-up").addEventListener("click", backUp);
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
  folderLine.working("Moving backups");
  try {
    paint(
      await call("/api/backups/settings", "PUT", {
        folder,
        hour: byId("schedule").value === "off" ? null : Number(byId("schedule").value)
      })
    );
    folderLine.done("Folder changed");
  } catch (error) {
    await reread();
    if (MossStatus.unconfirmed(error)) folderLine.unknown(checkFolder);
    else folderLine.failed(error.message, undefined, error.code || "app_backup_unavailable");
  }
}
async function saveSchedule() {
  if (scheduleSaving) return;
  const select = byId("schedule");
  const value = select.value;
  const hour = value === "off" ? null : Number(value);
  scheduleSaving = true;
  select.disabled = true;
  scheduleLine.working("Saving");
  const retry = () => {
    select.value = value;
    saveSchedule();
  };
  try {
    const result = await call("/api/backups/settings", "PUT", { hour }, 15000);
    scheduleSaving = false;
    paintSchedule(result);
    scheduleLine.done(scheduleText(hour));
  } catch (error) {
    scheduleSaving = false;
    if (MossStatus.unconfirmed(error)) scheduleLine.unknown(checkSchedule(hour));
    else {
      // The menu goes back to the schedule the server holds.
      try {
        paintSchedule(await call("/api/backups"));
      } catch {
        showSchedule();
      }
      scheduleLine.failed(error.message, retryable(error.code) ? retry : undefined, error.code);
    }
  }
  select.disabled = busy;
}
// The folder path on screen shows where backups now go.
async function checkFolder() {
  folderLine.working("Checking");
  try {
    paint(await call("/api/backups"));
    folderLine.clear();
  } catch {
    folderLine.unknown(checkFolder);
  }
}
const checkSchedule = (hour) => async () => {
  scheduleLine.working("Checking");
  try {
    paintSchedule(await call("/api/backups"));
    if (settings.hour === hour) scheduleLine.done(scheduleText(hour));
    else scheduleLine.failed("The schedule did not change.", saveSchedule);
  } catch (error) {
    if (MossStatus.unconfirmed(error)) scheduleLine.unknown(checkSchedule(hour));
    else scheduleLine.failed(error.message, checkSchedule(hour), error.code);
  }
};
byId("folder-form").addEventListener("submit", (event) => {
  event.preventDefault();
  folderDialog.close();
  save(byId("folder-input").value);
});
byId("schedule").addEventListener("change", saveSchedule);
load();
