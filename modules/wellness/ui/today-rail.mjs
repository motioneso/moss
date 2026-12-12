/* global document, Element, HTMLElement, ResizeObserver */
// Quick actions on Today. The medications dialog and the check-in dialog are the
// Wellness screen's own, so a dose or a check-in saved here is the same record.
import { moduleClient } from "./guest-bridge.mjs";
import { wellnessApi } from "./api.mjs";
import { medCard } from "./today.mjs";
import { dialogHtml, icons } from "./html.mjs";
import {
  checkinModalHtml,
  newCheckinState,
  checkinBody,
  searchHits,
  resultsHtml
} from "./checkin-modal.mjs";

const client = moduleClient();
const api = wellnessApi(client);
const $ = (id) => document.getElementById(id);

const state = {
  today: "",
  loadFailed: false,
  med: {
    schedule: null,
    scheduleError: false,
    saving: false,
    prn: { openFor: null, reason: "" },
    unresolved: false,
    checking: false,
    checkFailed: false,
    failed: null,
    rechecked: false,
    noManage: false
  },
  modal: null
};

const tick = () => client.resize?.(document.documentElement.scrollHeight);

const scheduled = () => (state.med.schedule?.slots ?? []).filter((s) => !s.asNeeded);

function countLine() {
  const slots = scheduled();
  if (!slots.length) return "";
  const taken = slots.filter((s) => s.status === "taken").length;
  return taken === slots.length
    ? `All ${slots.length} logged`
    : `${taken} of ${slots.length} logged`;
}

function paintRail() {
  const line = countLine();
  $("root").innerHTML = state.loadFailed
    ? `<div class="well"><div class="well__head"><span class="jds-eyebrow jds-eyebrow--strong jds-eyebrow--accent">Quick actions</span><span class="well__title">Wellness</span></div>
        <div class="well__row"><p class="well__note" role="alert">Quick actions couldn't load. <button type="button" class="jds-btn jds-btn--link" data-act="rail-retry">Retry</button></p></div></div>`
    : `<div class="well"><div class="well__head"><span class="jds-eyebrow jds-eyebrow--strong jds-eyebrow--accent">Quick actions</span><span class="well__title">Wellness</span></div>
        <div class="well__row"><div class="well__rowtext"><div class="well__label">Medications${line ? `<span class="well__count">${line}</span>` : ""}</div></div>
          <button type="button" class="jds-iconbtn jds-iconbtn--sm" aria-label="Log medication" data-act="meds-open">${icons.plus()}</button></div>
        <div class="well__row"><div class="well__rowtext"><div class="well__label">Mood check-in</div></div>
          <button type="button" class="jds-btn jds-btn--primary jds-btn--sm" data-act="checkin-open">Check in</button></div></div>`;
  tick();
}

function paintModal() {
  const host = $("wl-modal");
  if (!state.modal) {
    host.innerHTML = "";
  } else if (state.modal.kind === "checkin") {
    host.innerHTML = checkinModalHtml(state.modal.m);
  } else {
    host.innerHTML = dialogHtml({
      title: "Medications",
      closeLabel: "Close",
      body: medCard({ ...state, med: state.med })
    });
  }
  host.querySelector(".jds-dialog")?.focus();
  tick();
}

async function setModal(modal) {
  const wasOpen = Boolean(state.modal);
  state.modal = modal;
  if (modal && !wasOpen) await client.present(true).catch(() => {});
  paintModal();
  if (!modal && wasOpen) await client.present(false).catch(() => {});
}

const closeModal = () => {
  if (!state.modal || state.modal.m?.saving) return;
  void setModal(null);
};

async function loadSchedule() {
  state.med.scheduleError = false;
  try {
    state.med.schedule = await api.schedule(state.today);
  } catch {
    state.med.scheduleError = true;
  }
  paintRail();
  if (state.modal?.kind === "meds") paintModal();
}

async function saveDose(input) {
  const m = state.med;
  m.saving = true;
  m.failed = null;
  m.rechecked = false;
  paintModal();
  const body = { status: input.status };
  if (input.scheduledFor) body.scheduledFor = input.scheduledFor;
  if (input.status === "prn") body.prnReason = input.prnReason || null;
  try {
    await api.logDose(input.medicationId, body);
    m.prn = { openFor: null, reason: "" };
    m.unresolved = false;
  } catch (error) {
    m.failed = input;
    if (input.status === "prn" && !Number.isInteger(error?.status)) m.unresolved = true;
  }
  m.saving = false;
  paintModal();
  await loadSchedule();
}

async function recheckDoses() {
  const m = state.med;
  m.checking = true;
  m.checkFailed = false;
  paintModal();
  try {
    m.schedule = await api.schedule(state.today);
    m.unresolved = false;
    m.failed = null;
    m.rechecked = true;
  } catch {
    m.checkFailed = true;
  }
  m.checking = false;
  paintModal();
  paintRail();
}

async function saveCheckin() {
  const m = state.modal?.m;
  if (!m || m.saving || !(m.emotion && m.feeling)) return;
  m.saving = true;
  m.failed = false;
  paintModal();
  try {
    await api.createCheckin(checkinBody(m));
    await setModal(null);
  } catch {
    if (state.modal) {
      m.saving = false;
      m.failed = true;
      paintModal();
    }
  }
}

function pickEmotion(core, feeling = null) {
  const m = state.modal.m;
  if (m.emotion !== core) m.sensations = [];
  m.emotion = core;
  m.feeling = feeling;
  paintModal();
  document.querySelector("#wl-modal [data-reveal]")?.focus();
}

const toggle = (list, value) =>
  list.includes(value) ? list.filter((v) => v !== value) : [...list, value];

function onAct(act, el) {
  const med = state.med;
  switch (act) {
    case "rail-retry":
      void start();
      return;
    case "manage-open":
      void client.navigate("/wellness").catch(() => {});
      return;
    case "meds-open":
      void setModal({ kind: "meds", m: {} });
      return;
    case "checkin-open":
      void setModal({ kind: "checkin", m: newCheckinState({ initial: null, seed: null }) });
      return;
    case "modal-close":
      closeModal();
      return;
    case "schedule-retry":
      void loadSchedule();
      return;
    case "prn-open":
      med.prn = { openFor: med.prn.openFor === el.dataset.med ? null : el.dataset.med, reason: "" };
      paintModal();
      return;
    case "prn-cancel":
      med.prn = { openFor: null, reason: "" };
      paintModal();
      return;
    case "prn-reason":
      med.prn.reason = el.dataset.reason;
      paintModal();
      return;
    case "prn-log":
      void saveDose({
        medicationId: el.dataset.med,
        status: "prn",
        prnReason: med.prn.reason.trim()
      });
      return;
    case "prn-check":
      void recheckDoses();
      return;
    case "dose-retry":
      if (med.failed) void saveDose(med.failed);
      return;
    case "dose":
      if (med.saving || med.scheduleError) return;
      void saveDose({
        medicationId: el.dataset.med,
        status: el.dataset.next,
        scheduledFor: el.dataset.slot || null
      });
      return;
    case "pick-core":
      if (state.modal?.kind === "checkin") pickEmotion(el.dataset.core);
      return;
    case "sensation": {
      const m = state.modal?.m;
      if (m) {
        m.sensations = toggle(m.sensations, el.dataset.value);
        paintModal();
      }
      return;
    }
    case "pick-hit": {
      const hit = searchHits(state.modal.m.search)[Number(el.dataset.i)];
      if (hit) {
        state.modal.m.search = "";
        if (hit.isCore) pickEmotion(hit.core);
        else pickEmotion(hit.core, hit.label);
      }
      return;
    }
    case "checkin-save":
      void saveCheckin();
      return;
    default:
  }
}

document.addEventListener("click", (event) => {
  const target = event.target;
  if (!(target instanceof Element)) return;
  if (target.matches("[data-scrim]") && state.modal) {
    closeModal();
    return;
  }
  const el = target.closest("[data-act]");
  if (el && !el.hasAttribute("disabled")) onAct(el.dataset.act, el);
});

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && state.modal) {
    closeModal();
    return;
  }
  const row =
    event.target instanceof Element
      ? event.target.closest('[role="button"][data-act="dose"]')
      : null;
  if (row && (event.key === "Enter" || event.key === " ")) {
    event.preventDefault();
    onAct("dose", row);
  }
});

document.addEventListener("input", (event) => {
  const el = event.target;
  if (!(el instanceof HTMLElement)) return;
  const field = el.dataset.field;
  if (field === "note" && state.modal?.kind === "checkin") state.modal.m.note = el.value;
  else if (field === "search" && state.modal?.kind === "checkin") {
    state.modal.m.search = el.value;
    const results = document.querySelector("[data-results]");
    if (results) {
      results.innerHTML = resultsHtml(el.value);
      results.hidden = el.value.trim() === "";
    }
  } else if (field === "prn-reason") state.med.prn.reason = el.value;
});

document.addEventListener("change", (event) => {
  const el = event.target;
  if (state.modal?.kind !== "checkin" || !(el instanceof HTMLElement)) return;
  const m = state.modal.m;
  if (el.name === "checkin-core") pickEmotion(el.value);
  else if (el.name === "checkin-feeling") {
    m.feeling = el.value;
    paintModal();
    document.querySelector("#wl-modal [data-reveal]")?.focus();
  } else if (el.name === "checkin-intensity") {
    m.intensity = Number(el.value);
    paintModal();
  }
});

async function start() {
  state.loadFailed = false;
  try {
    const day = await api.localDay();
    state.today = day.date;
  } catch {
    state.loadFailed = true;
    paintRail();
    return;
  }
  await loadSchedule();
  if (state.med.scheduleError) {
    state.loadFailed = true;
    paintRail();
  }
}

new ResizeObserver(tick).observe(document.body);
paintRail();
void start();
