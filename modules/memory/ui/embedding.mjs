/* global document */
import { moduleClient } from "./guest-bridge.mjs";
import { screen, unavailable, loading, change } from "./search-model.mjs";

const client = moduleClient();
const root = document.getElementById("root");
const $ = (id) => document.getElementById(id);

// Only fixed wording is shown; backend text is never displayed.
const FAILURES = new Map([
  [403, "Only an admin can change the search model."],
  [400, "That address or model name was refused. Check both and try again."]
]);
const REEMBED_FAILURES = new Map([
  [409, "Nothing needs a new search model, or an update is already running."],
  [503, "Set up a search model first."]
]);

const state = {
  phase: "loading",
  view: null,
  choice: "device",
  form: { url: "", model: "", key: "", confirm: false },
  reembed: null,
  busy: false,
  error: "",
  reembedError: ""
};
let timer = null;
let reembedTimer = null;

async function request(method, path, body) {
  let reply;
  try {
    reply = await client.request(method, path, body);
  } catch (error) {
    if (!Number.isInteger(error?.status)) throw error;
    reply = { status: error.status, body: error.body };
  }
  if (!(reply && typeof reply.status === "number" && "body" in reply)) {
    reply = { status: 200, body: reply };
  }
  if (reply.status >= 400) {
    const error = new Error("Memory request failed");
    error.status = reply.status;
    throw error;
  }
  return reply.body;
}

function draw() {
  const active = document.activeElement?.id;
  // A checkbox or button has no caret and reads null here.
  const caret = document.activeElement?.selectionStart ?? null;
  root.innerHTML =
    state.phase === "loading"
      ? loading()
      : state.phase === "broken"
        ? unavailable()
        : screen(state);
  const field = active ? $(active) : null;
  field?.focus();
  if (field && caret != null) field.setSelectionRange(caret, caret);
  void client.resize(document.documentElement.scrollHeight).catch(() => {});
}

function take(view) {
  state.view = view;
  state.choice = view.provider === "none" ? "off" : (view.provider ?? "device");
  state.form = {
    url: view.url ?? "",
    model: view.model ?? view.defaultModel ?? "",
    key: "",
    confirm: false
  };
}

// A download moves on its own, so its progress is read until it ends.
function watch() {
  clearTimeout(timer);
  if (state.view?.device?.state !== "downloading") return;
  timer = setTimeout(async () => {
    try {
      state.view = { ...state.view, device: (await request("GET", "/embedding")).device };
      draw();
    } catch {
      // The next read tries again.
    }
    watch();
  }, 2000);
}

async function run(work) {
  if (state.busy) return;
  state.busy = true;
  state.error = "";
  draw();
  try {
    take(await work());
    void readReembed();
  } catch (error) {
    state.error = FAILURES.get(error?.status) ?? "That could not be saved. Try again.";
  }
  state.busy = false;
  draw();
  watch();
}

async function load() {
  state.phase = "loading";
  draw();
  try {
    take(await request("GET", "/embedding"));
    state.phase = "ready";
  } catch {
    state.phase = "broken";
  }
  draw();
  watch();
  void readReembed();
}

// The old search data stays in use until a re-embed finishes.
async function readReembed() {
  clearTimeout(reembedTimer);
  try {
    state.reembed = await request("GET", "/reembed");
    if (state.reembed.run?.status === "running") reembedTimer = setTimeout(readReembed, 3000);
  } catch {
    state.reembed = null;
  }
  if (state.phase === "ready") draw();
}

async function reembed(path) {
  state.busy = true;
  state.reembedError = "";
  draw();
  try {
    await request("POST", path, {});
  } catch (error) {
    state.reembedError =
      REEMBED_FAILURES.get(error?.status) ?? "That could not be started. Try again.";
  }
  state.busy = false;
  await readReembed();
}

function save() {
  const { url, key } = state.form;
  if (
    state.choice === "endpoint" &&
    !key &&
    state.view.hasCredential &&
    url.trim() !== (state.view.url ?? "")
  ) {
    state.error = "The address changed. Enter the key for the new address.";
    return draw();
  }
  return run(() => request("PUT", "/embedding", change(state)));
}

const actions = {
  retry: load,
  save,
  download: () => run(() => request("POST", "/embedding/download", {})),
  start: () => reembed("/reembed/start"),
  cancel: () => reembed("/reembed/cancel")
};

root.addEventListener("click", (event) => {
  const target = event.target.closest?.("[data-act],[data-choice]");
  if (!target || target.disabled) return;
  if (target.dataset.choice) {
    state.choice = target.dataset.choice;
    state.error = "";
    draw();
  } else void actions[target.dataset.act]?.();
});
root.addEventListener("input", (event) => {
  const { id } = event.target;
  if (!(id in state.form)) return;
  state.form[id] = id === "confirm" ? event.target.checked : event.target.value;
  draw();
});
root.addEventListener("keydown", (event) => {
  if (event.key === "Enter" && event.target.matches?.("input:not([type=checkbox])"))
    $("save")?.click();
});
void load();
