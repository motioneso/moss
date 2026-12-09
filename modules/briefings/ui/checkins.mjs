/* global document, Intl */
import { briefingsApi } from "./api.mjs";
import { moduleClient } from "./guest-bridge.mjs";

const api = briefingsApi(moduleClient());
const esc = (s) =>
  String(s).replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]
  );

const SOURCE_ROWS = [
  ["calendar", "Calendar"],
  ["tasks", "Tasks"],
  ["memory", "Memory"]
];
const ALERT_SOURCES = [
  ["tasks", "Tasks"],
  ["calendar", "Calendar"],
  ["notes", "Notes"]
];
const CAPS = [4, 8, 12, 20];

const st = {
  phase: "loading",
  draft: null,
  saved: null,
  status: null,
  mutes: [],
  alerts: null,
  error: "",
  busy: false
};

const zone = () => {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || "";
  } catch {
    return "";
  }
};
const when = (iso) => {
  if (!iso) return "Not yet";
  const d = new Date(iso);
  return Number.isNaN(d.getTime())
    ? "Not yet"
    : d.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
};
const clock = (hhmm) => {
  const [h, m] = String(hhmm ?? "")
    .split(":")
    .map(Number);
  if (!Number.isInteger(h) || !Number.isInteger(m)) return "";
  const d = new Date(2000, 0, 1, h, m);
  return d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
};

const sw = (name, label, checked, disabled) =>
  `<div class="set-row"><div class="set-row__main"><div class="set-row__name">${esc(label)}</div></div>
   <div class="set-row__control"><label class="jds-switch"><input type="checkbox" aria-label="${esc(label)}" data-ck="${esc(name)}" ${checked ? "checked" : ""} ${disabled ? "disabled" : ""} /><span class="jds-switch__track"><span class="jds-switch__thumb"></span></span></label></div></div>`;

const dirty = () => st.draft && st.saved && JSON.stringify(st.draft) !== JSON.stringify(st.saved);

function view() {
  if (st.phase === "loading")
    return `<section class="pane__card" aria-busy="true"><p class="pane__carddesc" role="status">Loading check-in settings…</p></section>`;
  if (st.phase === "error")
    return `<section class="pane__card"><p class="pane__carddesc" role="alert">${esc(st.error || "Check-in settings couldn't load.")}</p>
      <button type="button" class="jds-btn jds-btn--primary jds-btn--sm" data-act="reload">Reload</button></section>`;
  const d = st.draft;
  const hold = st.status?.outcome === "held_allowance";
  const badge = hold
    ? `<span class="jds-badge jds-badge--amber">On hold</span>`
    : d.enabled
      ? `<span class="jds-badge jds-badge--forest">On</span>`
      : "";
  const q = st.alerts?.quietHours;
  const a = st.alerts;
  const cap = a?.dailyCardCap ?? 8;
  const caps = CAPS.includes(cap) ? CAPS : [...CAPS, cap].sort((x, y) => x - y);
  const mutes = st.mutes.length
    ? st.mutes
        .map(
          (
            m
          ) => `<div class="set-row"><div class="set-row__main"><div class="set-row__name">${esc(m.label)}</div></div>
          <div class="set-row__control"><button type="button" class="jds-btn jds-btn--quiet jds-btn--sm" data-unmute="${esc(m.id)}" ${st.busy ? "disabled" : ""}>Unmute</button></div></div>`
        )
        .join("")
    : `<div class="set-row"><div class="set-row__main"><div class="set-row__name">Muted topics</div></div><div class="set-row__control">None</div></div>`;
  return `
  ${st.error ? `<p class="briefings-note briefings-note--drift" role="alert">${esc(st.error)} <button type="button" class="jds-btn jds-btn--primary jds-btn--sm" data-act="reload">Reload</button></p>` : ""}
  <section class="pane__card">
    <header class="pane__cardhead"><div class="pane__cardheadmain"><h3 class="pane__cardtitle">Moss check-ins ${badge}</h3></div></header>
    <div class="pane__cardbody">
      ${sw("enabled", "Check in automatically", d.enabled, st.busy)}
      <div class="set-row"><div class="set-row__main"><div class="set-row__name">Frequency</div></div>
        <div class="set-row__control"><div class="jds-segmented" role="group" aria-label="Frequency">
          ${[30, 60].map((n) => `<button type="button" class="jds-segmented__opt" data-cad="${n}" aria-pressed="${d.cadenceMinutes === n}" ${st.busy ? "disabled" : ""}>${n === 30 ? "Every 30 minutes" : "Every hour"}</button>`).join("")}
        </div></div></div>
      <div class="set-row"><div class="set-row__main"><div class="set-row__name">Time zone</div></div><div class="set-row__control">${esc(zone() || "Not set")}</div></div>
      ${hold ? `<div class="set-row"><div class="set-row__main"><div class="set-row__name">Checks are on hold</div></div><div class="set-row__control"><button type="button" class="jds-btn jds-btn--secondary jds-btn--sm" data-act="ai">Connect your AI</button></div></div>` : ""}
    </div>
  </section>
  <section class="pane__card">
    <header class="pane__cardhead"><div class="pane__cardheadmain"><h3 class="pane__cardtitle">Check-in sources</h3></div></header>
    <div class="pane__cardbody">
      ${SOURCE_ROWS.map(([k, l]) => sw(`src:${k}`, l, d.sources[k], st.busy)).join("")}
      <div class="set-row"><div class="set-row__control">
        <button type="button" class="jds-btn jds-btn--primary" data-act="save" ${dirty() && !st.busy ? "" : "disabled"}>Save</button>
        <button type="button" class="jds-btn jds-btn--quiet" data-act="discard" ${dirty() && !st.busy ? "" : "disabled"}>Discard changes</button>
      </div></div>
    </div>
  </section>
  <section class="pane__card">
    <header class="pane__cardhead"><div class="pane__cardheadmain"><h3 class="pane__cardtitle">Check-in status</h3></div></header>
    <div class="pane__cardbody">
      <div class="set-row"><div class="set-row__main"><div class="set-row__name">Last check</div></div><div class="set-row__control">${esc(when(st.status?.lastCheckedAt))}</div></div>
      ${mutes}
    </div>
  </section>
  ${
    a
      ? `<section class="pane__card">
    <header class="pane__cardhead"><div class="pane__cardheadmain"><h3 class="pane__cardtitle">Alert cards</h3></div></header>
    <div class="pane__cardbody">
      ${sw("al:email", "Automatic email alerts", a.automaticEmailAlerts !== false, st.busy)}
      ${ALERT_SOURCES.map(([k, l]) => sw(`al:${k}`, `${l} alerts`, a.sources?.[k]?.enabled === true, st.busy)).join("")}
      <div class="set-row"><div class="set-row__main"><div class="set-row__name">Cards a day</div></div>
        <div class="set-row__control"><span class="jds-selectwrap"><select class="jds-select" aria-label="Cards a day" data-cap ${st.busy ? "disabled" : ""}>${caps.map((n) => `<option value="${n}" ${n === cap ? "selected" : ""}>${n}</option>`).join("")}</select><span class="jds-selectwrap__chev" aria-hidden="true"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="m6 9 6 6 6-6" /></svg></span></span></div></div>
      ${quietRow(q)}
    </div>
  </section>`
      : ""
  }`;
}

function quietRow(q) {
  if (!q) return "";
  if (st.editQuiet) {
    return `<div class="set-row"><div class="set-row__main"><div class="set-row__name">Quiet hours</div></div>
      <div class="set-row__control"><input class="jds-input" type="time" id="qh-start" aria-label="Quiet hours start" value="${esc(q.startLocalTime)}" />
      <input class="jds-input" type="time" id="qh-end" aria-label="Quiet hours end" value="${esc(q.endLocalTime)}" />
      <button type="button" class="jds-btn jds-btn--primary jds-btn--sm" data-act="qh-save">Save</button>
      <button type="button" class="jds-btn jds-btn--quiet jds-btn--sm" data-act="qh-cancel">Cancel</button></div></div>`;
  }
  const text = q.enabled ? `${clock(q.startLocalTime)} to ${clock(q.endLocalTime)}` : "Off";
  return `<div class="set-row"><div class="set-row__main"><div class="set-row__name">Quiet hours</div><div class="set-row__desc">${esc(text)}</div></div>
    <div class="set-row__control"><button type="button" class="jds-btn jds-btn--quiet jds-btn--sm" data-act="qh-edit">Change</button></div></div>`;
}

const message = (e, fallback) => (e instanceof Error && e.message ? e.message : fallback);

export async function mountCheckins(host, { openAi } = {}) {
  const paint = () => {
    host.innerHTML = view();
    wire();
  };
  const run = async (fn, fallback) => {
    if (st.busy) return;
    st.busy = true;
    st.error = "";
    paint();
    try {
      await fn();
    } catch (e) {
      st.error = e?.status === 409 ? message(e, fallback) : message(e, fallback);
    }
    st.busy = false;
    paint();
  };
  const loadAll = async () => {
    st.phase = "loading";
    st.error = "";
    st.editQuiet = false;
    paint();
    try {
      const [s, status, m] = await Promise.all([
        api.checkinSettings(),
        api.checkinStatus(),
        api.mutes()
      ]);
      st.saved = s.settings;
      st.draft = structuredClone(s.settings);
      st.status = status.status;
      st.mutes = m.mutes ?? [];
      st.alerts = await api
        .alertSettings()
        .then((r) => r.settings)
        .catch(() => null);
      st.phase = "ready";
    } catch (e) {
      st.phase = "error";
      st.error = message(e, "Check-in settings couldn't load.");
    }
    paint();
  };
  const patchAlerts = (patch) =>
    run(async () => {
      try {
        st.alerts = (await api.saveAlertSettings(patch)).settings;
      } catch (e) {
        if (e?.status === 409) {
          st.error = "Alert settings changed while saving. Reload and try again.";
          return;
        }
        throw e;
      }
    }, "Save failed");
  function wire() {
    for (const el of host.querySelectorAll("[data-ck]")) {
      el.onchange = () => {
        const k = el.dataset.ck;
        if (k === "enabled") {
          st.draft.enabled = el.checked;
          paint();
        } else if (k.startsWith("src:")) {
          st.draft.sources[k.slice(4)] = el.checked;
          paint();
        } else if (k === "al:email") patchAlerts({ automaticEmailAlerts: el.checked });
        else if (k.startsWith("al:"))
          patchAlerts({ sources: { [k.slice(3)]: { enabled: el.checked } } });
      };
    }
    for (const el of host.querySelectorAll("[data-cad]")) {
      el.onclick = () => {
        st.draft.cadenceMinutes = Number(el.dataset.cad);
        paint();
      };
    }
    for (const el of host.querySelectorAll("[data-unmute]")) {
      el.onclick = () =>
        run(async () => {
          await api.unmute(el.dataset.unmute);
          st.mutes = (await api.mutes()).mutes ?? [];
        }, "Couldn't unmute");
    }
    const cap = host.querySelector("[data-cap]");
    if (cap) cap.onchange = () => patchAlerts({ dailyCardCap: Number(cap.value) });
    for (const el of host.querySelectorAll("[data-act]")) {
      el.onclick = () => {
        const act = el.dataset.act;
        if (act === "reload") loadAll();
        else if (act === "ai") openAi?.();
        else if (act === "discard") {
          st.draft = structuredClone(st.saved);
          paint();
        } else if (act === "save")
          run(async () => {
            try {
              const r = await api.saveCheckinSettings({
                ...st.draft,
                expectedRevision: st.saved.revision
              });
              st.saved = r.settings;
              st.draft = structuredClone(r.settings);
              st.status = (await api.checkinStatus()).status;
            } catch (e) {
              if (e?.status === 409) {
                st.error = "Check-in settings changed while saving. Reload and try again.";
                return;
              }
              throw e;
            }
          }, "Save failed");
        else if (act === "qh-edit") {
          st.editQuiet = true;
          paint();
        } else if (act === "qh-cancel") {
          st.editQuiet = false;
          paint();
        } else if (act === "qh-save") {
          const startLocalTime = host.querySelector("#qh-start").value;
          const endLocalTime = host.querySelector("#qh-end").value;
          st.editQuiet = false;
          patchAlerts({ quietHours: { startLocalTime, endLocalTime } });
        }
      };
    }
  }
  await loadAll();
}
