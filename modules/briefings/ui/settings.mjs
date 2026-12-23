/* global document */
import { moduleClient } from "./guest-bridge.mjs";
import { briefingsApi } from "./api.mjs";
import { mountCheckins } from "./checkins.mjs";
import {
  MORNING_NEWS_TOOL,
  MORNING_SPORTS_TOOL,
  findDefinition,
  targetTimeFor,
  toggleToolName,
  createRequest,
  updateRequest,
  sourceLabels
} from "./view.mjs";

const api = briefingsApi(moduleClient());
const root = document.getElementById("root");

const state = {
  phase: "loading",
  definitions: [],
  externalSources: [],
  signals: {},
  busy: false,
  error: ""
};

const esc = (s) =>
  String(s).replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]
  );

const localZone = () => {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || undefined;
  } catch {
    return undefined;
  }
};

const SIGNALS = [
  { key: "email", label: "Email" },
  { key: "calendar", label: "Calendar" }
];

const row = (label, detail, control) => `
  <div class="jds-setting">
    <span class="jds-setting__label">${esc(label)}${detail ? `<span class="jds-setting__detail">${esc(detail)}</span>` : ""}</span>
    ${control}
  </div>`;

const toggle = (name, label, checked, disabled, detail = "") =>
  row(
    label,
    detail,
    `<label class="jds-setting__control jds-switch"><input type="checkbox" aria-label="${esc(label)}" data-switch="${esc(name)}" ${checked ? "checked" : ""} ${disabled ? "disabled" : ""} /><span class="jds-switch__track"><span class="jds-switch__thumb"></span></span></label>`
  );

const timeRow = (label, id, value, disabled) =>
  row(
    label,
    "",
    `<div class="jds-setting__control"><input class="jds-input" type="time" id="${id}" value="${esc(value)}" aria-label="${esc(label)}" ${disabled ? "disabled" : ""} /></div>`
  );

const section = (title, body) => `
  <section class="jds-setting-section">
    <div class="jds-setting-section__head"><h2 class="jds-setting-section__title">${esc(title)}</h2></div>
    ${body}
  </section>`;

function render() {
  if (state.phase === "loading") {
    root.innerHTML = `<div class="jds-load" role="status">Loading briefing settings</div>`;
    return;
  }
  if (state.phase === "error") {
    root.innerHTML = `<div class="jds-empty" role="alert"><div class="jds-empty__title">Briefing settings could not be loaded</div>
      <div class="jds-empty__actions"><button type="button" class="jds-btn jds-btn--secondary" id="retry">Try again</button></div></div>`;
    document.getElementById("retry").onclick = load;
    return;
  }
  const morning = findDefinition(state.definitions, "morning");
  const evening = findDefinition(state.definitions, "evening");
  const d = state.busy;
  const morningTools = morning?.selectedToolNames ?? [];
  const switched = [
    "News",
    "Sports",
    ...state.externalSources.map((s) => s.label),
    ...SIGNALS.filter((x) => x.key in state.signals).map((x) => x.label)
  ];
  const labels = sourceLabels(morningTools).filter((label) => !switched.includes(label));
  const external = state.externalSources
    .map((s) =>
      toggle(`ext:${s.toolName}`, s.label, morningTools.includes(s.toolName), d || !morning)
    )
    .join("");
  const signalRows = SIGNALS.filter((x) => x.key in state.signals)
    .map((x) => toggle(`sig:${x.key}`, x.label, state.signals[x.key], d))
    .join("");
  const keep = document.getElementById("checkins");
  root.innerHTML = `
  ${state.error ? `<p class="jds-hint jds-hint--error" role="alert">${esc(state.error)}</p>` : ""}
  ${section(
    "Schedule",
    `${timeRow("Morning briefing", "morning-time", targetTimeFor(morning, "morning"), d)}
    ${toggle("evening", "Evening review", evening?.enabled ?? false, d)}
    ${evening?.enabled ? timeRow("Evening review time", "evening-time", targetTimeFor(evening, "evening"), d) : ""}`
  )}
  ${section(
    "Morning sources",
    `${toggle("news", "News", morningTools.includes(MORNING_NEWS_TOOL), d || !morning)}
    ${toggle("sports", "Sports", morningTools.includes(MORNING_SPORTS_TOOL), d || !morning)}
    ${external}
    ${signalRows}
    ${labels.length ? row("Also reads", labels.join(", "), "") : ""}`
  )}
  <div id="checkins"></div>`;
  const slot = document.getElementById("checkins");
  if (keep) slot.replaceWith(keep);
  else
    mountCheckins(slot, {
      api,
      openAi: () =>
        moduleClient()
          .navigate("/settings/ai")
          .catch(() => {})
    });
  for (const input of root.querySelectorAll("[data-switch]")) {
    input.onchange = () => onSwitch(input.dataset.switch, input.checked);
  }
  const mt = document.getElementById("morning-time");
  if (mt) mt.onchange = () => save("morning", { targetTime: mt.value });
  const et = document.getElementById("evening-time");
  if (et) et.onchange = () => save("evening", { targetTime: et.value });
}

function onSwitch(name, checked) {
  if (name === "evening") return save("evening", { enabled: checked });
  if (name.startsWith("sig:")) return saveSignal(name.slice(4), checked);
  const tool =
    name === "news" ? MORNING_NEWS_TOOL : name === "sports" ? MORNING_SPORTS_TOOL : name.slice(4);
  const morning = findDefinition(state.definitions, "morning");
  return save("morning", {
    selectedToolNames: toggleToolName(morning?.selectedToolNames ?? [], tool)
  });
}

async function save(type, patch) {
  if (state.busy) return;
  state.busy = true;
  state.error = "";
  render();
  try {
    const current = findDefinition(state.definitions, type);
    if (current) await api.update(current.id, updateRequest(current, patch));
    else {
      await api.create(
        createRequest({
          briefingType: type,
          enabled: patch.enabled,
          targetTime: patch.targetTime,
          timezone: localZone()
        })
      );
    }
    await refresh();
  } catch (error) {
    state.error =
      error instanceof Error && error.message
        ? error.message
        : "That could not be saved. Try again.";
  }
  state.busy = false;
  render();
}

async function saveSignal(key, enabled) {
  if (state.busy) return;
  state.busy = true;
  state.error = "";
  render();
  try {
    state.signals = await api.setSourceSignals({ [key]: enabled });
  } catch (error) {
    state.error =
      error instanceof Error && error.message
        ? error.message
        : "That could not be saved. Try again.";
  }
  state.busy = false;
  render();
}

async function refresh() {
  const data = await api.definitions();
  state.definitions = data.definitions ?? [];
  state.externalSources = data.externalSources ?? [];
  state.signals = await api.sourceSignals().catch(() => ({}));
}

async function load() {
  state.phase = "loading";
  render();
  try {
    await refresh();
    state.phase = "ready";
  } catch {
    state.phase = "error";
  }
  render();
}

load();
