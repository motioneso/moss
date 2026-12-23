/* global document, window */
import { moduleClient } from "./guest-bridge.mjs";
const client = moduleClient();
const $ = (id) => document.getElementById(id);
// Only fixed path failures become guidance; never display arbitrary backend text.
const pathFailures = new Map([
  ["Path does not exist or cannot be resolved", "That folder could not be found or opened."],
  ["Path is not within an allowed notes root", "That folder is outside the folders you can use."]
]);
const NO_FOLDERS = "No folders are available. An administrator chooses which folders you can use.";
let known = false;
let busy = false;
let linked = null;
let failed = false;
let focusAfter = null;
const action = (id) => document.querySelector(`[data-action="${id}"]`);
function say(text, error = false) {
  $("notice").textContent = text;
  $("notice").classList.toggle("jds-hint--error", error);
}
function whenText(iso) {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  const days = Math.round(
    (new Date().setHours(0, 0, 0, 0) - new Date(iso).setHours(0, 0, 0, 0)) / 864e5
  );
  const time = date.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  const day =
    days === 0
      ? "Today"
      : days === 1
        ? "Yesterday"
        : `${date.toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric" })},`;
  return `${day} ${time}`;
}
function syncText(sync) {
  if (!sync) return "Not yet";
  const counts = [`${sync.ingested} updated`, `${sync.skipped} unchanged`];
  if (sync.errors) counts.push(`${sync.errors} failed`);
  return [whenText(sync.at), ...counts, sync.lastError].filter(Boolean).join(" · ");
}
function render() {
  $("loading").hidden = known || failed;
  $("load-error").hidden = !failed;
  $("folder-state").hidden = !known;
  for (const button of document.querySelectorAll("button")) button.disabled = busy;
  $("folder-path").disabled = busy;
  action("link").disabled = busy || !$("folder-path").value.trim();
  action("unlink").hidden = !linked;
  $("sync-row").hidden = !linked;
  $("linked-path").textContent = linked || "None chosen";
  action("browse").textContent = linked ? "Change" : "Choose";
  void client.resize(document.documentElement.scrollHeight).catch(() => {});
}
async function request(method, path, body) {
  let reply;
  try {
    reply = await client.request(method, `/${path}`, body);
  } catch (error) {
    if (!Number.isInteger(error?.status)) throw error;
    reply = { status: error.status, body: error.body };
  }
  // The server returns the plain body; the package check host returns {status, body}.
  if (!(reply && typeof reply.status === "number" && "body" in reply)) {
    reply = { status: 200, body: reply };
  }
  if (reply.status >= 400) {
    const error = new Error("Notes request failed");
    error.status = reply.status;
    if (reply.status === 400) error.folderMessage = pathFailures.get(reply.body?.error);
    throw error;
  }
  return reply.body;
}
async function run(operation) {
  if (busy) return;
  busy = true;
  render();
  try {
    await operation();
  } catch {
    say("That could not be done. Try again.", true);
  } finally {
    busy = false;
    render();
    focusAfter?.focus();
    focusAfter = null;
  }
}
async function load() {
  known = false;
  failed = false;
  closeDialogs();
  say("");
  render();
  try {
    const source = await request("GET", "notes-source");
    const status = await request("GET", "notes-last-sync");
    linked = source.path;
    $("sync-status").textContent = syncText(status.lastSync);
    known = true;
  } catch {
    failed = true;
  }
}
function closeDialogs() {
  $("chooser").close();
  $("unlink-confirm").close();
}
async function list(path) {
  $("browse-error").textContent = "";
  try {
    const result = await request(
      "GET",
      `notes-source/directories${path ? `?path=${encodeURIComponent(path)}` : ""}`
    );
    $("folder-path").value = result.path || "";
    $("roots").hidden = !result.path;
    $("directories").replaceChildren();
    for (const folder of result.directories) {
      const row = document.createElement("li");
      // All dynamic text is account data, never interpreted as HTML.
      const button = document.createElement("button");
      button.type = "button";
      button.className = "jds-rows__main";
      const name = document.createElement("span");
      name.className = "jds-rows__title";
      name.textContent = folder.name;
      button.append(name);
      button.addEventListener("click", () => run(() => list(folder.path)));
      row.append(button);
      $("directories").append(row);
    }
    if (!result.directories.length) {
      const row = document.createElement("li");
      row.className = "jds-hint";
      row.textContent = "No folders inside this one.";
      $("directories").append(row);
    }
  } catch (error) {
    $("directories").replaceChildren();
    $("browse-error").textContent =
      error.status === 503 ? NO_FOLDERS : error.folderMessage || "That folder could not be opened.";
  }
}
async function save(path) {
  if (!known) return;
  $("browse-error").textContent = "";
  try {
    const result = await request("PUT", "notes-source", { path });
    linked = result.path;
    closeDialogs();
    $("sync-status").textContent = syncText(null);
    say(linked ? "Folder linked." : "Folder unlinked.");
    focusAfter = action("browse");
  } catch (error) {
    if (path !== null && (error.status === 400 || error.status === 503)) {
      $("browse-error").textContent =
        error.status === 503
          ? NO_FOLDERS
          : error.folderMessage || "That folder could not be linked.";
      focusAfter = $("folder-path");
      return;
    }
    // A transport failure may follow a committed selection. Force an authoritative
    // read before allowing a second write rather than guessing which path won.
    known = false;
    failed = true;
    closeDialogs();
    throw new Error("Folder save failed", { cause: error });
  }
}
action("reload").onclick = () => run(load);
action("browse").onclick = () =>
  run(async () => {
    if (!known) return;
    say("");
    $("chooser").showModal();
    $("chooser-heading").focus();
    await list(null);
  });
action("sync").onclick = () =>
  run(async () => {
    if (!known || !linked) return;
    say("");
    try {
      await request("POST", "notes/sync");
      say("Sync started.");
    } catch (error) {
      say(
        error.status === 409
          ? "Link a notes folder first."
          : "Sync could not be started. Try again.",
        true
      );
    }
    focusAfter = action("sync");
  });
action("roots").onclick = () => run(() => list(null));
action("list-path").onclick = () => run(() => list($("folder-path").value));
action("cancel").onclick = () => $("chooser").close();
action("cancel-x").onclick = () => $("chooser").close();
action("unlink").onclick = () => {
  if (!known || busy) return;
  say("");
  $("unlink-confirm").showModal();
  $("unlink-heading").focus();
};
action("cancel-unlink").onclick = () => $("unlink-confirm").close();
action("cancel-unlink-x").onclick = () => $("unlink-confirm").close();
action("confirm-unlink").onclick = () => run(() => save(null));
action("link").onclick = () => run(() => save($("folder-path").value));
$("folder-path").oninput = render;
$("folder-path").onkeydown = (event) => {
  if (event.key === "Enter") {
    event.preventDefault();
    action("list-path").click();
  }
};
window.addEventListener("pagehide", () => client.dispose(), { once: true });
void client
  .theme()
  .then((theme) => {
    if (typeof theme?.theme === "string") document.documentElement.dataset.theme = theme.theme;
    if (typeof theme?.colorMode === "string")
      document.documentElement.dataset.colorMode = theme.colorMode;
  })
  .catch(() => {});
new window.ResizeObserver(() => {
  void client.resize(document.documentElement.scrollHeight).catch(() => {});
}).observe(document.body);
run(load);
