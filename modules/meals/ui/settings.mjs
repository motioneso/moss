/* global document */
import { moduleClient } from "./guest-bridge.mjs";
import { mealsApi, noticeFor } from "./api.mjs";
import { esc } from "./format.mjs";
import { btn, caption, empty, loading, segmented, select } from "./kit.mjs";

const client = moduleClient();
const api = mealsApi(client);
const root = document.getElementById("root");

const UNITS = [
  ["us", "US"],
  ["metric", "Metric"]
];

const PANTRY = [
  ["ignore", "Ignore the Pantry"],
  ["prefer", "Prefer what's on hand"],
  ["only", "Only what's on hand"]
];

let state = { kind: "loading" };
let saving = false;
let failed = null;

function row(title, control, stack = false) {
  return `<div class="jds-setting${stack ? " jds-setting--stack" : ""}"><span class="jds-setting__label">${title}</span><div class="jds-setting__control">${control}</div></div>`;
}

function body() {
  if (state.kind === "loading") return loading("Loading settings");
  if (state.kind === "error") {
    return empty(
      "Settings could not be loaded",
      "",
      btn("Try again", "retry", { variant: "secondary" })
    );
  }
  const k = state.kitchen;
  return `${failed ? caption(esc(failed), ' role="alert"') : ""}<section class="jds-setting-section"><h2 class="jds-setting-section__title">Kitchen</h2>${row(
    "Units",
    segmented("Units", UNITS, k.unitsSystem, { act: "units", disabled: saving })
  )}${row(
    "Pantry in new plans",
    select("pantry-mode", PANTRY, k.defaultPantryMode, {
      label: "Pantry in new plans",
      disabled: saving
    }),
    true
  )}</section>`;
}

function draw() {
  root.innerHTML = `<div class="mls-stack">${body()}</div>`;
  void client.resize(document.documentElement.scrollHeight).catch(() => {});
}

async function load() {
  try {
    const kitchen = await api.read("meals.kitchen.get");
    state = { kind: "ready", kitchen };
  } catch {
    state = { kind: "error" };
  }
  draw();
}

async function save(patch) {
  if (saving) return;
  saving = true;
  failed = null;
  draw();
  const outcome = await api.write("meals.kitchen.save", patch);
  saving = false;
  if (outcome.kind !== "succeeded") failed = noticeFor(outcome);
  await load();
}

root.addEventListener("click", (event) => {
  const el = event.target.closest("[data-act]");
  if (!el || el.disabled) return;
  if (el.dataset.act === "retry") {
    state = { kind: "loading" };
    draw();
    void load();
  } else if (el.dataset.act === "units") void save({ unitsSystem: el.dataset.to });
});

root.addEventListener("change", (event) => {
  const el = event.target;
  if (el.id === "pantry-mode") void save({ defaultPantryMode: el.value });
});

draw();
void load();
