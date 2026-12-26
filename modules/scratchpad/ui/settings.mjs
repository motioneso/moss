/* global document */
import { moduleClient } from "./guest-bridge.mjs";
import { scratchpadApi } from "./api.mjs";
const client = moduleClient();
const api = scratchpadApi(client);
const root = document.getElementById("root");
root.innerHTML = `<div class="jds-load" id="loading" role="status">Loading Scratchpad settings</div>
<div class="jds-empty" id="failed" role="alert" hidden><div class="jds-empty__title">Scratchpad settings could not be loaded</div><div class="jds-empty__actions"><button type="button" class="jds-btn jds-btn--secondary" id="retry">Try again</button></div></div>
<section class="jds-setting-section" id="settings" hidden>
<div class="jds-setting"><span class="jds-setting__label">Shortcut</span><div class="jds-setting__control sc-controls"><button type="button" class="jds-btn jds-btn--quiet jds-btn--sm" id="reset">Reset</button><button type="button" class="jds-btn jds-btn--secondary jds-btn--sm sc-kbd" id="shortcut" aria-label="Change Scratchpad shortcut"></button></div></div>
<div class="jds-setting"><span class="jds-setting__label" id="sync-label">Copy to my notes folder<span class="jds-setting__detail" id="folder" hidden>No notes folder connected</span></span><div class="jds-setting__control sc-controls"><button type="button" class="jds-btn jds-btn--secondary jds-btn--sm" id="connect" hidden>Connect one</button><label class="jds-switch" id="sync-switch"><input type="checkbox" id="sync" aria-labelledby="sync-label"/><span class="jds-switch__track"><span class="jds-switch__thumb"></span></span></label></div></div>
<p class="jds-hint" id="state" role="status"></p>
</section>`;
const state = root.querySelector("#state");
const shortcut = root.querySelector("#shortcut");
const sync = root.querySelector("#sync");
const DEFAULT_SHORTCUT = "mod+shift+s";
let note;
let recording = false;
let busy = false;
const label = (value) =>
  value
    .split("+")
    .map(
      (p) =>
        ({
          mod: /Mac/.test(globalThis.navigator?.platform ?? "") ? "Cmd" : "Ctrl",
          ctrl: "Ctrl",
          cmd: "Cmd",
          meta: "Cmd",
          shift: "Shift",
          alt: "Alt"
        })[p] ?? p.toUpperCase()
    )
    .join(" + ");
function render() {
  shortcut.textContent = recording ? "Press the keys" : label(note.shortcut);
  shortcut.setAttribute("aria-pressed", String(recording));
  sync.checked = note.syncToNotes;
  sync.disabled = !note.notesFolderConfigured || busy;
  shortcut.disabled = busy;
  const reset = root.querySelector("#reset");
  reset.disabled = busy;
  reset.hidden = note.shortcut === DEFAULT_SHORTCUT;
}
function say(text, failed = false) {
  state.textContent = text;
  state.classList.toggle("jds-hint--error", failed);
}
const show = (id) => {
  for (const part of ["loading", "failed", "settings"])
    root.querySelector(`#${part}`).hidden = part !== id;
};
async function load() {
  show("loading");
  try {
    note = await api.read();
    const connected = note.notesFolderConfigured;
    root.querySelector("#folder").hidden = connected;
    root.querySelector("#connect").hidden = connected;
    root.querySelector("#sync-switch").hidden = !connected;
    render();
    show("settings");
  } catch {
    show("failed");
  }
}
async function save(settings) {
  if (busy) return;
  busy = true;
  recording = false;
  render();
  say("Saving");
  try {
    Object.assign(note, await api.settings(settings));
    say("Saved");
  } catch (error) {
    say(
      error.body?.code === "scratchpad_shortcut_invalid"
        ? "Use Ctrl, Cmd or Alt with a key other than K."
        : error.body?.code === "scratchpad_notes_folder_missing"
          ? "Connect a notes folder first."
          : "That could not be saved. Try again.",
      true
    );
  } finally {
    busy = false;
    render();
  }
}
shortcut.addEventListener("click", () => {
  recording = true;
  render();
});
shortcut.addEventListener("blur", () => {
  recording = false;
  if (note) render();
});
shortcut.addEventListener("keydown", (event) => {
  if (!recording) return;
  if (event.key === "Escape") {
    recording = false;
    render();
    return;
  }
  if (["Control", "Meta", "Alt", "Shift", "Tab"].includes(event.key)) return;
  event.preventDefault();
  const parts = [];
  if (event.ctrlKey || event.metaKey) parts.push("mod");
  if (event.altKey) parts.push("alt");
  if (event.shiftKey) parts.push("shift");
  if (!event.ctrlKey && !event.metaKey && !event.altKey) {
    say("Use Ctrl, Cmd or Alt with a key.", true);
    return;
  }
  parts.push(event.key.toLowerCase());
  void save({ shortcut: parts.join("+") });
});
root
  .querySelector("#reset")
  .addEventListener("click", () => void save({ shortcut: DEFAULT_SHORTCUT }));
sync.addEventListener("change", () => void save({ syncToNotes: sync.checked }));
root.querySelector("#retry").addEventListener("click", () => void load());
root
  .querySelector("#connect")
  .addEventListener("click", () => void client.navigate("/settings/notes"));
await client
  .theme()
  .then((t) => {
    document.documentElement.dataset.colorMode = t.colorMode;
  })
  .catch(() => {});
await load();
