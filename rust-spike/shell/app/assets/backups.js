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
const folderCheck = MossStatus.line(byId("folder-check"));
const movingLine = MossStatus.line(byId("folder-moving"));
const moveDialog = byId("move-dialog");
// The desktop app sets this for a server on the same computer, where a folder picker can work.
const picker = window.mossFolderPicker === true;
let picked = "";
// The folder of the last move this page started, for Retry.
let moveFolder = "";
// True while this page started or follows a move, so it reports how the move ended.
let watching = false;
let moveTimer = 0;
let moveMisses = 0;
// The last failure for each backup row; rows are rebuilt on every paint.
const rowFailures = new Map();
// Errors where trying the same thing again could help.
const retryable = (code) =>
  !code ||
  code === "app_backup_unavailable" ||
  code === "app_backup_failed" ||
  code === "app_backup_busy";
const hourText = (hour) => MossStatus.clock(new Date(2026, 0, 1, hour));
const scheduleText = (hour) =>
  hour === null ? "Daily backups off" : `Backups run daily at ${hourText(hour)}`;
for (const option of byId("schedule").options) {
  if (option.value !== "off") option.textContent = `Daily at ${hourText(Number(option.value))}`;
}
// "Today 14:05", "Yesterday 09:30" or "Mon, Dec 21, 09:30", as every other settings page writes it.
const date = (seconds, inSentence = false) => {
  const when = new Date(seconds * 1000);
  const time = MossStatus.clock(when);
  const daysAgo = (days) => new Date(Date.now() - days * 86400000).toDateString();
  const near = ["Today", "Yesterday"].find((_, days) => when.toDateString() === daysAgo(days));
  if (near) return `${inSentence ? near.toLowerCase() : near} ${time}`;
  const sameYear = when.getFullYear() === new Date().getFullYear();
  const day = when.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    ...(sameYear ? { weekday: "short" } : { year: "numeric" })
  });
  return `${day}, ${time}`;
};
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
  for (const button of document.querySelectorAll(".backup-page button, .backup-page select"))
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
    throw new Error("Loading backups");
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
    byId("restored").textContent = `Restored ${date(value.createdAt, true)}.`;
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
    const row = el("li");
    row.dataset.backup = backup.id;
    const info = el("span", undefined, "jds-rows__main");
    info.append(
      el("span", date(backup.createdAt), "jds-rows__title"),
      el("span", `${(backup.size / (1024 * 1024)).toFixed(1)} MB`, "jds-rows__detail")
    );
    const actions = el("span", undefined, "jds-rows__actions");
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
            byId("restore-title").textContent = `Restore ${date(backup.createdAt, true)}?`;
            byId("restore-warning").textContent =
              `Changes made after ${date(backup.createdAt, true)} are lost.`;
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
    const empty = el("li", undefined, "backup-empty");
    empty.append(el("p", "No backups yet", "jds-hint"));
    list.append(empty);
  }
  setBusy(false);
  byId("schedule").disabled = scheduleSaving;
  operation(result.operation);
  showMove(result.move);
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
  say("Loading backups");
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
  } catch {
    backupLine.unknown(checkBackups);
  }
}
async function act(action, id) {
  if (busy) return;
  setBusy(true);
  say(action === "dismiss-restore" ? "Loading backups" : "");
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
const sizeText = (bytes) =>
  bytes >= 1024 ** 3
    ? `${(bytes / 1024 ** 3).toFixed(1)} GB`
    : `${Math.max(0.1, bytes / 1024 ** 2).toFixed(1)} MB`;
// The server's wording for these speaks of the current folder; a move is about the new one.
const moveText = (error) =>
  error.code === "app_backup_disk_full"
    ? "Not enough space in that folder."
    : error.code === "app_backup_permission"
      ? "Moss cannot write to that folder."
      : error.message;
function showMove(move) {
  const moving = move?.state === "moving";
  byId("folder-move").hidden = !moving;
  byId("change-folder").disabled = busy || moving;
  if (moving) {
    watching = true;
    moveFolder = move.requested;
    folderLine.clear();
    const percent = move.total ? Math.round((100 * move.done) / move.total) : 0;
    const text = move.total ? `Moving backups. ${move.done} of ${move.total}` : "Moving backups";
    byId("folder-bar").hidden = !move.total;
    byId("folder-fill").style.width = `${percent}%`;
    byId("folder-bar").setAttribute("aria-valuenow", String(percent));
    byId("folder-bar").setAttribute("aria-label", text);
    movingLine.working(text);
    followMove(1000);
    return;
  }
  // The server forgets a move when it restarts, so the outcome is unknown.
  if (watching && !move) {
    watching = false;
    folderLine.unknown(checkMove);
    return;
  }
  // An outcome left from an earlier move is not this move's result.
  if (!watching || !move || move.requested !== moveFolder) return;
  watching = false;
  if (move.state === "done")
    folderLine.done(
      move.moved
        ? `Backups now go to ${move.folder}. ${move.moved} moved.`
        : `Backups now go to ${move.folder}.`,
      "Changed",
      move.at
    );
  else
    folderLine.failed(
      `${moveText(move)} Still using the old folder.`,
      moveFolder ? () => startMove(moveFolder) : undefined,
      move.code
    );
}
// Reads the listing until the move ends. Five missed reads in a row stop with Check again.
function followMove(delay) {
  window.clearTimeout(moveTimer);
  moveTimer = window.setTimeout(async () => {
    try {
      const result = await call("/api/backups", "GET", undefined, 15000);
      moveMisses = 0;
      paint(result);
    } catch {
      moveMisses += 1;
      if (moveMisses < 5) return followMove(1000);
      moveMisses = 0;
      byId("folder-move").hidden = true;
      folderLine.unknown(checkMove);
    }
  }, delay);
}
async function checkMove() {
  folderLine.working("Checking");
  try {
    const result = await call("/api/backups");
    folderLine.clear();
    paint(result);
  } catch {
    folderLine.unknown(checkMove);
  }
}
async function startMove(folder) {
  moveFolder = folder;
  byId("change-folder").disabled = true;
  folderLine.working("Moving backups");
  try {
    await call("/api/backups/folder", "POST", { folder }, 30000);
  } catch (error) {
    byId("change-folder").disabled = busy;
    if (MossStatus.unconfirmed(error)) {
      watching = true;
      folderLine.unknown(checkMove);
    } else
      folderLine.failed(
        `${moveText(error)} Still using the old folder.`,
        () => startMove(folder),
        error.code
      );
    return;
  }
  watching = true;
  followMove(0);
}
function folderChoice() {
  return picker ? picked : byId("folder-input").value.trim();
}
function markFolder(invalid) {
  if (invalid) byId("folder-input").setAttribute("aria-invalid", "true");
  else byId("folder-input").removeAttribute("aria-invalid");
}
function confirmMove(check) {
  const many = check.count > 0;
  byId("move-title").textContent = many
    ? `Move ${check.count} backup${check.count === 1 ? "" : "s"}?`
    : "Use this folder?";
  byId("move-desc").textContent = many
    ? `From ${settings.folder} to ${check.destination}. ${sizeText(check.bytes)}.`
    : check.fresh
      ? `The current folder is not reachable. New backups go to ${check.destination}.`
      : `New backups go to ${check.destination}.`;
  byId("move-confirm").textContent = many ? "Move backups" : "Use folder";
  moveDialog.showModal();
}
async function checkChoice() {
  const folder = folderChoice();
  if (!folder) {
    markFolder(true);
    folderCheck.failed(picker ? "Choose a folder." : "Enter a folder path.");
    return;
  }
  const next = byId("folder-continue");
  next.disabled = true;
  markFolder(false);
  folderCheck.working("Checking the folder");
  try {
    const check = await call("/api/backups/folder/check", "POST", { folder }, 30000);
    folderCheck.clear();
    folderDialog.close();
    moveFolder = folder;
    confirmMove(check);
  } catch (error) {
    if (MossStatus.unconfirmed(error)) folderCheck.unknown(checkChoice);
    else {
      markFolder(true);
      folderCheck.failed(moveText(error), undefined, error.code);
    }
  } finally {
    next.disabled = false;
  }
}
byId("folder-pick").hidden = !picker;
byId("folder-typed").hidden = picker;
byId("change-folder").addEventListener("click", () => {
  folderCheck.clear();
  markFolder(false);
  folderDialog.showModal();
});
byId("folder-cancel").addEventListener("click", () => folderDialog.close());
byId("folder-input").addEventListener("input", () => {
  markFolder(false);
  folderCheck.clear();
});
byId("choose-folder").addEventListener("click", () =>
  window.ipc?.postMessage(JSON.stringify({ pickFolder: true }))
);
// The desktop app answers a pick with the chosen path, or nothing when cancelled.
window.mossFolderPicked = (path) => {
  if (typeof path !== "string" || !path) return;
  picked = path;
  byId("folder-chosen").textContent = path;
  folderCheck.clear();
};
byId("folder-form").addEventListener("submit", (event) => {
  event.preventDefault();
  checkChoice();
});
byId("move-cancel").addEventListener("click", () => moveDialog.close());
byId("move-form").addEventListener("submit", (event) => {
  event.preventDefault();
  moveDialog.close();
  startMove(moveFolder);
});
byId("schedule").addEventListener("change", saveSchedule);
load();
