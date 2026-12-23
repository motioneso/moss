let api;
const esc = (s) =>
  String(s).replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]
  );

const SOURCE_ROWS = [
  ["calendar", "Calendar"],
  ["tasks", "Tasks"],
  ["memory", "Memory"],
  ["sports", "Sports"],
  ["news", "News"]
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

const row = (label, control, detail = "") =>
  `<div class="jds-setting"><span class="jds-setting__label">${esc(label)}${detail ? `<span class="jds-setting__detail">${esc(detail)}</span>` : ""}</span>${control ? `<div class="jds-setting__control">${control}</div>` : ""}</div>`;
const sw = (name, label, checked, disabled) =>
  `<div class="jds-setting"><span class="jds-setting__label">${esc(label)}</span><label class="jds-setting__control jds-switch"><input type="checkbox" aria-label="${esc(label)}" data-ck="${esc(name)}" ${checked ? "checked" : ""} ${disabled ? "disabled" : ""} /><span class="jds-switch__track"><span class="jds-switch__thumb"></span></span></label></div>`;
const button = (label, attrs, variant = "secondary") =>
  `<button type="button" class="jds-btn jds-btn--${variant} jds-btn--sm" ${attrs}>${esc(label)}</button>`;
const section = (title, body, end = "") =>
  `<section class="jds-setting-section"><div class="jds-setting-section__head"><h2 class="jds-setting-section__title">${esc(title)}</h2>${end}</div>${body}</section>`;

const dirty = () => st.draft && st.saved && JSON.stringify(st.draft) !== JSON.stringify(st.saved);

function view() {
  if (st.phase === "loading")
    return section("Check-ins", '<div class="jds-load" role="status">Loading check-ins</div>');
  if (st.phase === "error")
    return section(
      "Check-ins",
      `<div class="jds-empty" role="alert"><div class="jds-empty__title">${esc(st.error || "Check-ins couldn't load")}</div><div class="jds-empty__actions">${button("Try again", 'data-act="reload"')}</div></div>`
    );
  const d = st.draft;
  const off = st.busy ? "disabled" : "";
  const hold = st.status?.outcome === "held_allowance";
  const a = st.alerts;
  const cap = a?.dailyCardCap ?? 8;
  const caps = CAPS.includes(cap) ? CAPS : [...CAPS, cap].sort((x, y) => x - y);
  return `
  ${st.error ? `<div class="briefings-problem" role="alert"><p class="jds-hint jds-hint--error">${esc(st.error)}</p>${button("Reload", 'data-act="reload"', "quiet")}</div>` : ""}
  ${section(
    "Check-ins",
    `${sw("enabled", "Check in automatically", d.enabled, st.busy)}
    ${hold ? row("Checks are on hold", button("Connect your AI", 'data-act="ai"')) : ""}
    ${row(
      "Frequency",
      `<div class="jds-segmented" role="group" aria-label="Frequency">${[30, 60]
        .map(
          (n) =>
            `<button type="button" class="jds-segmented__opt" data-cad="${n}" aria-pressed="${d.cadenceMinutes === n}" ${off}>${n === 30 ? "Every 30 minutes" : "Every hour"}</button>`
        )
        .join("")}</div>`,
      zone().split("/").pop().replaceAll("_", " ") + " time"
    )}
    ${SOURCE_ROWS.map(([k, l]) => sw(`src:${k}`, `Check ${l.toLowerCase()}`, d.sources[k], st.busy)).join("")}
    ${row("Last check", esc(when(st.status?.lastCheckedAt)))}
    ${dirty() ? `<div class="jds-setting briefings-save">${button("Discard changes", `data-act="discard" ${off}`, "quiet")}${button("Save", `data-act="save" ${off}`, "primary")}</div>` : ""}`
  )}
  ${
    st.mutes.length
      ? section(
          "Muted topics",
          st.mutes
            .map((m) =>
              row(m.label, button("Unmute", `data-unmute="${esc(m.id)}" ${off}`, "quiet"))
            )
            .join("")
        )
      : ""
  }
  ${
    a
      ? section(
          "Alerts",
          `${sw("al:email", "Email", a.automaticEmailAlerts !== false, st.busy)}
          ${ALERT_SOURCES.map(([k, l]) => sw(`al:${k}`, l, a.sources?.[k]?.enabled === true, st.busy)).join("")}
          <div class="jds-setting"><span class="jds-setting__label">Most in a day</span><div class="jds-setting__control"><span class="jds-selectwrap"><select class="jds-select" aria-label="Most alerts in a day" data-cap ${off}>${caps.map((n) => `<option value="${n}" ${n === cap ? "selected" : ""}>${n}</option>`).join("")}</select></span></div></div>
          ${quietRow(a.quietHours)}`
        )
      : ""
  }`;
}

function quietRow(q) {
  if (!q) return "";
  if (st.editQuiet) {
    return `<div class="jds-setting briefings-quiet"><span class="jds-setting__label">Quiet hours</span>
      <div class="jds-setting__control"><input class="jds-input" type="time" id="qh-start" aria-label="Quiet hours start" value="${esc(q.startLocalTime)}" />
      <span>to</span>
      <input class="jds-input" type="time" id="qh-end" aria-label="Quiet hours end" value="${esc(q.endLocalTime)}" />
      ${button("Cancel", 'data-act="qh-cancel"', "quiet")}${button("Save", 'data-act="qh-save"', "primary")}</div></div>`;
  }
  const text = q.enabled ? `${clock(q.startLocalTime)} to ${clock(q.endLocalTime)}` : "Off";
  return row("Quiet hours", button("Change", 'data-act="qh-edit"', "quiet"), text);
}

const message = (e, fallback) => (e instanceof Error && e.message ? e.message : fallback);

export async function mountCheckins(host, { api: client, openAi } = {}) {
  api = client;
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
      st.error = message(e, fallback);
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
    }, "That didn't save. Try again.");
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
          try {
            await api.unmute(el.dataset.unmute);
          } finally {
            st.mutes = (await api.mutes().catch(() => ({ mutes: st.mutes }))).mutes ?? [];
          }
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
          }, "That didn't save. Try again.");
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
