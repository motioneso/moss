// The Manage medications dialog.
import { button, chip, dialogHtml, esc, icons, loading, problem } from "./html.mjs";
import {
  SCHEDULE_CHOICES,
  WEEKDAY_LABELS,
  MONTH_POSITION_LABELS,
  MAX_DOSES_PER_DAY,
  startDateRequired,
  supportsReminders,
  usesClockTimes,
  usesWeekdays,
  describeFormProblems,
  isValidClockTime
} from "./meds-form.mjs";

const iconBtn = (label, icon, act, attrs) =>
  `<button type="button" class="jds-iconbtn" aria-label="${esc(label)}" data-act="${act}"${attrs}>${icon}</button>`;

function howOften(m) {
  const type = m.frequencyType || "as_needed";
  if (type !== "times_per_day") return String(type).replace(/_/g, " ");
  const times = m.scheduleTimes?.length ?? 0;
  if (times === 0) return "every day";
  return times === 1 ? "once a day" : times === 2 ? "twice a day" : `${times} times a day`;
}

const sentence = (text) => text.charAt(0).toUpperCase() + text.slice(1);

function medRow(m) {
  const id = ` data-id="${esc(m.id)}"`;
  return `<li><span class="jds-rows__main"><span class="jds-rows__title">${esc(m.name)}</span><span class="jds-rows__detail">${esc(sentence([m.dosage, howOften(m)].filter(Boolean).join(", ")))}</span></span><span class="jds-rows__actions">${
    m.frequencyType === "every_n_hours"
      ? ""
      : iconBtn(`Edit ${m.name}`, icons.pencil(16), "med-edit", id)
  }${iconBtn(`Remove ${m.name}`, icons.trash(16), "med-remove", id)}</span></li>`;
}

const field = (label, control) =>
  `<div class="jds-field" role="group" aria-label="${esc(label)}"><span class="jds-label">${esc(label)}</span>${control}</div>`;

const row = (html) => `<div class="wl-inline">${html}</div>`;

const chips = (html) => `<div class="jds-chiprow">${html}</div>`;

const num = (name, value, attrs, label) =>
  `<input type="number" class="jds-input wl-number" data-mfield="${name}" value="${Number.isFinite(value) ? value : ""}" ${attrs} aria-label="${esc(label)}">`;

const check = (name, on, label) =>
  `<label class="jds-check"><input type="checkbox" data-mfield="${name}"${on ? " checked" : ""}><span class="jds-check__box">${icons.check(13)}</span>${esc(label)}</label>`;

const dayChips = (isOn, act) =>
  WEEKDAY_LABELS.map((d) =>
    chip(d.short, isOn(d.value), act, { value: d.value, aria: d.long })
  ).join("");

function monthlyFields(f) {
  const kinds = [
    ["date", "On a date"],
    ["weekdayPosition", "On a weekday"]
  ];
  const pick = chips(
    kinds.map(([v, l]) => chip(l, f.monthKind === v, "med-month-kind", { value: v })).join("")
  );
  const detail =
    f.monthKind === "date"
      ? row(
          `${num("monthDay", f.monthDay, `min="1" max="31"${f.monthDayIsLast ? " disabled" : ""}`, "Day of the month")}${check("monthDayIsLast", f.monthDayIsLast, "Last day of the month")}`
        )
      : `${chips(
          MONTH_POSITION_LABELS.map((p) =>
            chip(p.label, f.monthWeekdayPosition === p.value, "med-month-pos", { value: p.value })
          ).join("")
        )}${chips(dayChips((day) => f.monthWeekday === day, "med-month-weekday"))}`;
  return field("Day of the month", pick + detail);
}

function scheduleFields(f) {
  let html = "";
  if (f.choice === "every_interval") {
    const units = ["days", "weeks", "months"]
      .map((u) =>
        chip(u[0].toUpperCase() + u.slice(1), f.intervalUnit === u, "med-unit", { value: u })
      )
      .join("");
    html += field(
      "Repeat every",
      row(`${num("intervalCount", f.intervalCount, 'min="1"', "Repeat every")}${chips(units)}`)
    );
  }
  if (f.choice === "monthly") html += monthlyFields(f);
  if (f.choice === "cycle") {
    html += field(
      "Cycle",
      row(
        `${num("cycleDaysOn", f.cycleDaysOn, 'min="1"', "Days on")}<span>days on</span>${num("cycleDaysOff", f.cycleDaysOff, 'min="0"', "Days off")}<span>days off</span>`
      )
    );
  }
  if (usesWeekdays(f)) {
    html += field(
      "Days of the week",
      chips(dayChips((day) => f.weekdays.includes(day), "med-weekday"))
    );
  }
  return html;
}

function timesField(f) {
  if (!usesClockTimes(f.choice)) return "";
  const many = f.times.length > 1;
  const times = f.times
    .map((t, i) => {
      const bad = t !== "" && !isValidClockTime(t);
      return `<span class="wl-time"><input type="time" class="jds-input" data-mfield="time" data-i="${i}" value="${esc(t)}" aria-label="Dose time ${i + 1}"${bad ? ' aria-invalid="true"' : ""}>${
        many
          ? iconBtn(`Remove dose time ${i + 1}`, icons.x(16), "med-time-remove", ` data-i="${i}"`)
          : ""
      }</span>`;
    })
    .join("");
  const add =
    f.times.length < MAX_DOSES_PER_DAY
      ? button("Add a time", { act: "med-time-add", variant: "quiet" })
      : "";
  return field(many ? "Times of day" : "Time of day", row(times + add));
}

export function formView(m) {
  const f = m.form;
  const problems = describeFormProblems(f);
  const started = Boolean(m.editingId || f.name.trim());
  const error = m.formFailed
    ? "That could not be saved. Check the details and try again."
    : started
      ? (problems[0] ?? "")
      : "";
  return `<section class="wl-medform"><h3 class="wl-subhead">${m.editingId ? "Edit medication" : "Add a medication"}</h3><div class="jds-form">
    <div class="wl-two"><label class="jds-field"><span class="jds-label">Name</span><input class="jds-input" data-mfield="name" value="${esc(f.name)}"></label>
      <label class="jds-field"><span class="jds-label">Dose</span><input class="jds-input" data-mfield="dose" placeholder="50 mg" value="${esc(f.dose)}"></label></div>
    ${field("Schedule", chips(SCHEDULE_CHOICES.map((c) => chip(c.label, f.choice === c.value, "med-choice", { value: c.value })).join("")))}
    ${scheduleFields(f)}${timesField(f)}
    <label class="jds-field wl-date"><span class="jds-label">${startDateRequired(f.choice) ? "Starts on" : "Starts on (optional)"}</span>
      <input type="date" class="jds-input" data-mfield="startDate" value="${esc(f.startDate)}"></label>
    ${
      supportsReminders(f.choice)
        ? `<div class="wl-switchrow"><span class="jds-label">Remind me when a dose is due</span><label class="jds-switch"><input type="checkbox" role="switch" data-mfield="remindersEnabled" aria-label="Remind me when a dose is due"${f.remindersEnabled ? " checked" : ""}><span class="jds-switch__track"><span class="jds-switch__thumb"></span></span></label></div>`
        : ""
    }
    <div class="wl-formfoot">${error ? `<span class="jds-hint jds-hint--error" role="alert" data-med-error>${esc(error)}</span>` : ""}${m.editingId ? button("Cancel", { act: "med-cancel-edit", variant: "quiet", size: "md" }) : ""}${button(
      m.saving ? "Saving" : m.editingId ? "Save changes" : "Add medication",
      {
        act: "med-save",
        variant: "primary",
        size: "md",
        disabled: problems.length > 0 || m.saving
      }
    )}</div></div></section>`;
}

export function listView(m) {
  if (m.loading && !m.items.length) return loading("Loading medication");
  if (m.loadError) return problem("Medication could not be loaded", "med-reload");
  const failed = m.removeFailed
    ? `<p class="jds-hint jds-hint--error" role="alert">That could not be removed. Try again.</p>`
    : "";
  return `${failed}${m.items.length ? `<ul class="jds-rows jds-rows--inline">${m.items.map(medRow).join("")}</ul>` : ""}`;
}

export const medsModalHtml = (m) =>
  dialogHtml({
    title: "Manage medications",
    className: "jds-dialog--scroll-body wl-dialog--wide",
    closeLabel: "Close medications",
    body: `<div data-meds-list>${listView(m)}</div><div data-meds-form>${formView(m)}</div>`,
    footer: button("Done", { act: "modal-close", size: "md" })
  });
