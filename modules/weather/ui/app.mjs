/* global document */
import { moduleClient } from "./guest-bridge.mjs";
import { weatherApi } from "./api.mjs";
import { locationText, savedMessage, readBrowserPosition } from "./view.mjs";

const api = weatherApi(moduleClient());
const root = document.getElementById("root");

const state = {
  phase: "loading",
  location: null,
  unit: "imperial",
  search: "",
  candidates: [],
  searched: false,
  busy: false,
  finding: false,
  note: "",
  noteTone: "ready"
};

const esc = (s) =>
  String(s).replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]
  );

function render() {
  if (state.phase === "loading") {
    root.innerHTML = `<div class="jds-load" role="status">Loading weather settings</div>`;
    return;
  }
  if (state.phase === "error") {
    root.innerHTML = `<div class="jds-empty" role="alert"><div class="jds-empty__title">Weather settings could not be loaded</div>
      <div class="jds-empty__actions"><button type="button" class="jds-btn jds-btn--secondary" id="retry">Try again</button></div></div>`;
    document.getElementById("retry").onclick = load;
    return;
  }
  const working = state.busy || state.finding;
  const disabled = working ? "disabled" : "";
  const unitOpt = (value, label) =>
    `<button type="button" class="jds-segmented__opt" data-unit="${value}" aria-pressed="${state.unit === value}" ${state.busy ? "disabled" : ""}>${label}</button>`;
  root.innerHTML = `
  <section class="jds-setting-section" aria-label="Weather">
    <div class="jds-setting">
      <span class="jds-setting__label">Unit</span>
      <div class="jds-setting__control"><div class="jds-segmented" role="group" aria-label="Unit">${unitOpt("imperial", "Fahrenheit")}${unitOpt("metric", "Celsius")}</div></div>
    </div>
    <div class="jds-setting">
      <span class="jds-setting__label">Location<span class="jds-setting__detail">${esc(locationText(state.location))}</span></span>
      <div class="jds-setting__control"><button type="button" class="jds-btn jds-btn--secondary jds-btn--sm" id="find" ${disabled}>${state.finding ? "Finding you" : "Use my location"}</button></div>
    </div>
    <form class="jds-setting jds-setting--stack" id="search">
      <label class="jds-setting__label" for="query">Another place</label>
      <div class="jds-setting__control weather-search">
        <input class="jds-input" id="query" value="${esc(state.search)}" placeholder="City, region or country" autocomplete="off" ${disabled} />
        <button class="jds-btn jds-btn--secondary" id="go" ${!state.search.trim() || working ? "disabled" : ""}>Search</button>
      </div>
    </form>
    ${
      state.candidates.length
        ? `<ul class="jds-rows weather-places" aria-label="Places found">${state.candidates
            .map(
              (
                c,
                i
              ) => `<li><div class="jds-rows__main"><span class="jds-rows__title">${esc(c.label)}</span></div>
          <div class="jds-rows__actions"><button type="button" class="jds-btn jds-btn--secondary jds-btn--sm" data-pick="${i}" aria-label="Use ${esc(c.label)}" ${state.busy ? "disabled" : ""}>Use</button></div></li>`
            )
            .join("")}</ul>`
        : ""
    }
    ${state.searched && !state.candidates.length ? `<p class="jds-hint" role="status">No places matched that search.</p>` : ""}
    ${state.note ? `<p class="jds-hint${state.noteTone === "drift" ? " jds-hint--error" : ""}" role="status">${esc(state.note)}</p>` : ""}
  </section>`;
  for (const b of root.querySelectorAll("[data-unit]")) b.onclick = () => setUnit(b.dataset.unit);
  for (const b of root.querySelectorAll("[data-pick]")) {
    b.onclick = () => save(state.candidates[Number(b.dataset.pick)]);
  }
  const query = document.getElementById("query");
  query.oninput = () => {
    state.search = query.value;
    document.getElementById("go").disabled = !state.search.trim() || state.busy || state.finding;
  };
  document.getElementById("search").onsubmit = (event) => {
    event.preventDefault();
    if (state.search.trim()) runSearch();
  };
  document.getElementById("find").onclick = useMyLocation;
}

const fail = (error) => {
  state.note =
    error instanceof Error && error.message ? error.message : "That could not be done. Try again.";
  state.noteTone = "drift";
};

async function run(work) {
  state.busy = true;
  state.note = "";
  render();
  try {
    await work();
  } catch (error) {
    fail(error);
  }
  state.busy = false;
  state.finding = false;
  render();
}

async function load() {
  state.phase = "loading";
  render();
  try {
    const [location, unit] = await Promise.all([api.location(), api.unit()]);
    state.location = location.location ?? null;
    state.unit = unit.unit === "metric" ? "metric" : "imperial";
    state.phase = "ready";
  } catch {
    state.phase = "error";
  }
  render();
}

const runSearch = () =>
  run(async () => {
    const found = await api.search(state.search.trim());
    state.candidates = found.candidates ?? [];
    state.searched = true;
  });

const save = (place) =>
  run(async () => {
    const saved = await api.saveLocation(place);
    state.location = saved.location ?? null;
    state.candidates = [];
    state.searched = false;
    state.search = "";
    state.note = savedMessage(state.location);
    state.noteTone = "ready";
  });

const setUnit = (unit) =>
  run(async () => {
    const saved = await api.saveUnit(unit);
    state.unit = saved.unit === "metric" ? "metric" : "imperial";
  });

async function useMyLocation() {
  state.finding = true;
  state.note = "";
  render();
  try {
    const position = await readBrowserPosition();
    const { location } = await api.reverse(position.coords.latitude, position.coords.longitude);
    state.finding = false;
    await save(location);
  } catch (error) {
    state.finding = false;
    fail(error);
    render();
  }
}

load();
