/* global document */

import { h, icon, PATHS, button, loading } from "./dom.mjs";

// Medication and insight export is not offered by the Rust routes yet, so only the two
// categories the server accepts are listed.
export const CATEGORIES = [
  ["checkins", "Mood check-ins"],
  ["therapyNotes", "Therapy notes"]
];
const SENSITIVE_COPY =
  "This file holds sensitive health data. I trust the person I'm sharing it with.";
const DAY = /^\d{4}-\d{2}-\d{2}$/;
const POLL_MS = 2000;

const validDay = (value) => {
  if (typeof value !== "string" || !DAY.test(value)) return false;
  const date = new Date(`${value}T00:00:00Z`);
  return Number.isFinite(date.getTime()) && date.toISOString().slice(0, 10) === value;
};

/** Days in the range, or null when either end is not a real date or the range runs backwards. */
export function exportRangeDays(from, to) {
  if (!validDay(from) || !validDay(to) || from > to) return null;
  return (Date.parse(`${to}T00:00:00Z`) - Date.parse(`${from}T00:00:00Z`)) / 86_400_000 + 1;
}

export function addDays(day, delta) {
  const date = new Date(`${day}T00:00:00Z`);
  date.setUTCDate(date.getUTCDate() + delta);
  return date.toISOString().slice(0, 10);
}

/** The 90 days up to `today`. */
export function defaultRange(today) {
  return { from: addDays(today, -90), to: today };
}

/** The export counts UTC days, so the default end date is the later of the local and UTC day.
 * That keeps an entry made this evening inside the range for people west of UTC. */
export function browserToday(now = new Date()) {
  const pad = (n) => String(n).padStart(2, "0");
  const local = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
  const utc = now.toISOString().slice(0, 10);
  return local > utc ? local : utc;
}

// The choice of dates, categories and the running export survives closing the dialog.
// Health content and the acknowledgement are never kept.
const draft = { from: null, to: null, categories: CATEGORIES.map(([key]) => key), jobId: null };

export function resetExportDraft() {
  Object.assign(draft, {
    from: null,
    to: null,
    categories: CATEGORIES.map(([key]) => key),
    jobId: null
  });
}

/** Opens the export dialog over the page. `api.call` reads and writes the Wellness routes.
 * `save({ filename, contentType, text })` hands the finished file to the page for download.
 * `today` is the person's calendar day (YYYY-MM-DD). Returns `{ close }`. */
export function openExportDialog({ api, save, today = browserToday(), returnFocus = null }) {
  const defaults = defaultRange(today);
  let acknowledged = false;
  let starting = false;
  let startError = null;
  let status = null; // The last export status reply, or an { unavailable: true } marker.
  let statusFailed = false;
  let downloadFailed = false;
  let downloading = false;
  let timer = null;
  let closed = false;

  const body = h("div", { class: "jds-dialog__body" });
  const foot = h("div", { class: "jds-dialog__foot" });
  const dialog = h(
    "div",
    {
      class: "jds-dialog jds-dialog--scroll-body",
      role: "dialog",
      "aria-modal": "true",
      "aria-labelledby": "wl-export-title",
      tabIndex: -1
    },
    h(
      "div",
      { class: "jds-dialog__head" },
      h(
        "div",
        { class: "jds-dialog__heading" },
        h("div", { class: "jds-dialog__title", id: "wl-export-title" }, "Export for a clinician"),
        h(
          "button",
          { type: "button", class: "jds-iconbtn", "aria-label": "Close export", onclick: close },
          icon(PATHS.close, { size: 18, stroke: 1.6 })
        )
      )
    ),
    body,
    foot
  );
  const scrim = h("div", { class: "jds-dialog-scrim" }, dialog);
  scrim.addEventListener("click", (event) => {
    if (event.target === scrim) close();
  });
  scrim.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.stopPropagation();
      close();
      return;
    }
    if (event.key !== "Tab") return;
    const stops = [...dialog.querySelectorAll("button, input, a[href]")].filter((n) => !n.disabled);
    if (stops.length === 0) return;
    const first = stops[0];
    const last = stops[stops.length - 1];
    const active = document.activeElement;
    if (event.shiftKey && (active === first || active === dialog)) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && active === last) {
      event.preventDefault();
      first.focus();
    }
  });

  function close() {
    if (closed) return;
    closed = true;
    clearTimeout(timer);
    scrim.remove();
    acknowledged = false;
    returnFocus?.focus?.();
  }

  const from = () => draft.from ?? defaults.from;
  const to = () => draft.to ?? defaults.to;

  function check(label, checked, onchange, disabled, className = "") {
    const input = h("input", { type: "checkbox", checked, disabled });
    input.addEventListener("change", () => onchange(input.checked));
    return h(
      "label",
      { class: `jds-check${className}` },
      input,
      h("span", { class: "jds-check__box" }, icon(PATHS.check, { size: 13, stroke: 2.6 })),
      h("span", {}, label)
    );
  }

  function field(id, label, value, { max, onchange, disabled }) {
    const input = h("input", { id, type: "date", class: "jds-input", value, max, disabled });
    input.addEventListener("change", () => onchange(input.value));
    return h(
      "label",
      { class: "jds-field", for: id },
      h("span", { class: "jds-label" }, label),
      input
    );
  }

  const cancel = () => button("Cancel", { variant: "secondary", onclick: close });
  const problem = (text) => h("p", { class: "jds-hint jds-hint--error", role: "alert" }, text);

  function form() {
    const days = exportRangeDays(from(), to());
    const rangeValid = days !== null && days <= 366 && to() <= defaults.to;
    const canGenerate = rangeValid && draft.categories.length > 0 && acknowledged && !starting;
    const failedMessage = startError ?? (status?.status === "failed" ? "The export failed." : null);
    return {
      body: h(
        "div",
        { class: "jds-form" },
        h(
          "div",
          { class: "wl-two" },
          field("wlexport-from", "From", from(), {
            max: to(),
            disabled: starting,
            onchange: (value) => {
              draft.from = value;
              paint();
            }
          }),
          field("wlexport-to", "To", to(), {
            max: defaults.to,
            disabled: starting,
            onchange: (value) => {
              draft.to = value;
              paint();
            }
          })
        ),
        rangeValid ? null : problem("Choose a date range of up to 366 days."),
        h(
          "div",
          { class: "jds-field", role: "group", "aria-label": "Include" },
          h("span", { class: "jds-label" }, "Include"),
          CATEGORIES.map(([key, label]) =>
            check(
              label,
              draft.categories.includes(key),
              (on) => {
                draft.categories = on
                  ? [...draft.categories, key]
                  : draft.categories.filter((c) => c !== key);
                paint();
              },
              starting
            )
          )
        ),
        check(
          SENSITIVE_COPY,
          acknowledged,
          (on) => {
            acknowledged = on;
            paint();
          },
          starting,
          " wl-consent"
        ),
        failedMessage ? problem(failedMessage) : null
      ),
      foot: [
        cancel(),
        button(starting ? "Starting" : "Create export", { disabled: !canGenerate, onclick: start })
      ]
    };
  }

  function reset() {
    draft.jobId = null;
    status = null;
    statusFailed = false;
    startError = null;
    acknowledged = false;
    paint();
  }

  async function download() {
    if (downloading) return;
    downloading = true;
    downloadFailed = false;
    paint();
    try {
      const file = await api.call(
        "GET",
        `/wellness/export/${encodeURIComponent(draft.jobId)}/download`
      );
      await save({ filename: file.filename, contentType: file.contentType, text: file.html });
    } catch {
      downloadFailed = true;
    } finally {
      downloading = false;
    }
    paint();
  }

  function view() {
    const state = status?.status;
    const expiresAt = status?.expiresAt;
    const expired =
      state === "expired" ||
      (state === "ready" && expiresAt && Date.parse(expiresAt) <= Date.now());
    if (!draft.jobId || state === "failed") return form();
    const known = ["pending", "building", "ready", "failed", "expired"].includes(state);
    const empty = (title, role = "status") =>
      h("div", { class: "jds-empty", role }, h("div", { class: "jds-empty__title" }, title));
    const again = () => button("New export", { variant: "secondary", onclick: reset });
    if (expired || status?.unavailable || (status && !known)) {
      return {
        body: empty(expired ? "This export has expired" : "This export is no longer available"),
        foot: [cancel(), button("New export", { onclick: reset })]
      };
    }
    if (statusFailed) {
      return {
        body: empty("Your export could not be loaded", "alert"),
        foot: [cancel(), button("Try again", { onclick: () => void poll() })]
      };
    }
    if (state === "ready") {
      return {
        body: h(
          "div",
          { role: "status" },
          empty("Your export is ready"),
          downloadFailed ? problem("The export could not be downloaded. Try again.") : null
        ),
        foot: [
          again(),
          button(downloading ? "Downloading" : "Download", {
            disabled: downloading,
            onclick: () => void download()
          })
        ]
      };
    }
    return {
      body: loading("Building your export"),
      foot: [button("Close", { variant: "secondary", onclick: close })]
    };
  }

  function paint() {
    if (closed) return;
    const stops = () => [...dialog.querySelectorAll("button, input, a[href]")];
    const at = stops().indexOf(document.activeElement);
    const next = view();
    body.replaceChildren(next.body);
    foot.replaceChildren(...next.foot);
    // Keep keyboard focus inside the dialog: same position if it still exists, else the dialog.
    if (at >= 0) (stops()[at] ?? dialog).focus();
    else if (!dialog.contains(document.activeElement)) dialog.focus();
  }

  async function poll() {
    clearTimeout(timer);
    if (closed || !draft.jobId) return;
    statusFailed = false;
    const job = draft.jobId;
    try {
      const reply = await api.call("GET", `/wellness/export/${encodeURIComponent(job)}`);
      if (draft.jobId !== job) return;
      status = reply;
    } catch (error) {
      if (draft.jobId !== job) return;
      if ([404, 410].includes(error?.status)) status = { unavailable: true };
      else statusFailed = true;
    }
    if (closed) return;
    paint();
    if (!statusFailed && (status?.status === "pending" || status?.status === "building")) {
      timer = setTimeout(() => void poll(), POLL_MS);
    }
  }

  async function start() {
    if (starting) return;
    starting = true;
    startError = null;
    paint();
    try {
      const reply = await api.call("POST", "/wellness/export", {
        from: from(),
        to: to(),
        categories: [...draft.categories]
      });
      draft.jobId = reply.jobId;
      status = { status: reply.status };
    } catch (error) {
      startError =
        error?.status === 409
          ? "Another export with different settings is in progress."
          : "The export failed.";
    } finally {
      starting = false;
    }
    paint();
    if (draft.jobId) void poll();
  }

  document.body.append(scrim);
  paint();
  dialog.focus();
  if (draft.jobId) void poll();
  return { close };
}
