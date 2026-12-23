// Today section: the medication card and the mood card.
import { clockText } from "./guest-bridge.mjs";
import {
  EMOTIONS,
  MOOD_BAND_LABELS,
  coreLabel,
  emoVars,
  moodBand,
  moodIndex,
  stamp,
  localDay
} from "./core.mjs";
import { button, esc, icons, loading, notice, problem, sectionHead, signed } from "./html.mjs";

export const PRN_REASONS = ["Pain", "Anxiety", "Nausea", "Headache", "Trouble sleeping"];

export const slotClock = (slot) => clockText(slot.localTime ?? slot.scheduledFor?.slice(11, 16));

export function todaysCheckins(checkins, today, timeZone) {
  return checkins
    .filter((c) => stamp(c) && localDay(stamp(c), timeZone) === today)
    .sort((a, b) => (stamp(b) < stamp(a) ? -1 : 1));
}

const STATUS_TEXT = { taken: "Taken", skipped: "Skipped" };

function asNeededRow(slot, state, blocked) {
  const { saving, prn, unresolved } = state.med;
  const open = prn.openFor === slot.medicationId;
  const id = `data-med="${esc(slot.medicationId)}"`;
  const panel = open
    ? `<div class="wl-asneeded"><div class="jds-chiprow" role="group" aria-label="Reason">${PRN_REASONS.map(
        (r) =>
          `<button type="button" class="jds-btn jds-btn--chip jds-btn--sm${prn.reason === r ? " jds-btn--active" : ""}" aria-pressed="${prn.reason === r}" data-act="prn-reason" data-reason="${esc(r)}"${saving ? " disabled" : ""}>${esc(r)}</button>`
      ).join(
        ""
      )}</div><div class="wl-asneeded__row"><input class="jds-input" type="text" value="${esc(prn.reason)}" placeholder="Reason (optional)" aria-label="Reason for this dose" maxlength="120" data-field="prn-reason"${saving ? " disabled" : ""}>${button("Cancel", { act: "prn-cancel", size: "md", disabled: saving })}${button("Log dose", { act: "prn-log", variant: "primary", size: "md", disabled: blocked || unresolved, extra: ` ${id}` })}</div></div>`
    : "";
  const count = slot.prnCount ?? 0;
  return `<li class="wl-dose"><span class="wl-dose__box wl-dose__box--none"></span><span class="jds-rows__main"><span class="jds-rows__title">${esc(slot.name)}</span><span class="jds-rows__detail">As needed${count ? `, ${count} logged today` : ""}</span></span>${
    open
      ? ""
      : button("Log a dose", {
          act: "prn-open",
          disabled: blocked,
          extra: ` ${id} aria-expanded="false"`
        })
  }${panel}</li>`;
}

function medicationRows(state) {
  const { schedule, saving } = state.med;
  const blocked = Boolean(state.med.scheduleError || saving);
  return schedule.slots
    .map((slot) => {
      if (slot.asNeeded) return asNeededRow(slot, state, blocked);
      const on = slot.status === "taken";
      const clock = slotClock(slot);
      return `<li class="wl-dose${on ? " is-on" : ""}" role="button" tabindex="0" data-act="dose" data-med="${esc(slot.medicationId)}" data-next="${on ? "skipped" : "taken"}" data-slot="${esc(slot.scheduledFor ?? "")}" aria-disabled="${blocked}" aria-label="${esc(`${slot.name}, ${clock}, ${slot.status}. ${on ? "Mark skipped (replaces taken)" : "Mark taken"}`)}"><span class="wl-dose__box">${on ? icons.check(14) : ""}</span><span class="jds-rows__main"><span class="jds-rows__title">${esc(slot.name)}</span></span>${
        STATUS_TEXT[slot.status]
          ? `<span class="jds-rows__detail">${STATUS_TEXT[slot.status]}</span>`
          : ""
      }<span class="wl-dose__time">${esc(clock)}</span></li>`;
    })
    .join("");
}

export function medCard(state) {
  const m = state.med;
  const slots = m.schedule?.slots ?? [];
  const scheduled = slots.filter((s) => !s.asNeeded);
  const taken = scheduled.filter((s) => s.status === "taken").length;
  const parts = [];
  const alert = (title, text, act, label, disabled) =>
    `<div class="jds-recovery" role="alert"><div><div class="jds-recovery__title">${esc(title)}</div>${text ? `<div class="jds-recovery__msg">${esc(text)}</div>` : ""}<div class="jds-recovery__actions">${button(label, { act, disabled })}</div></div></div>`;
  if (m.unresolved) {
    parts.push(
      alert(
        "That dose may not have saved",
        m.checkFailed ? "Saved doses could not be loaded." : "",
        "prn-check",
        "Check saved doses",
        m.checking
      )
    );
  }
  if (m.failed) {
    const what = m.failed.status === "prn" ? "an as-needed dose" : m.failed.status;
    parts.push(
      alert(
        `The dose could not be saved as ${what}`,
        "",
        "dose-retry",
        "Try again",
        Boolean(m.scheduleError || m.saving)
      )
    );
  }
  if (!m.schedule && !m.scheduleError) parts.push(loading("Loading medication"));
  if (m.scheduleError) {
    parts.push(
      m.schedule
        ? notice("The schedule could not be refreshed", "schedule-retry")
        : problem("Medication could not be loaded", "schedule-retry")
    );
  }
  if (m.schedule) {
    parts.push(
      slots.length === 0
        ? `<div class="jds-empty"><div class="jds-empty__title">No medication scheduled</div></div>`
        : `<ul class="jds-rows">${medicationRows(state)}</ul>`
    );
  }
  const meta = m.saving
    ? `<span class="jds-caption" role="status">Saving</span>`
    : scheduled.length
      ? `<span class="jds-caption">${taken} of ${scheduled.length} taken</span>`
      : m.rechecked
        ? `<span class="jds-caption" role="status">Saved doses checked</span>`
        : "";
  return `<section aria-label="Medication">${sectionHead(
    state.inDialog ? "" : "Medication",
    `${meta}${m.noManage ? "" : button("Manage", { act: "manage-open" })}`
  )}${parts.join("")}</section>`;
}

export function moodCard(state) {
  const wrap = (actions, body) =>
    `<section aria-label="Mood">${sectionHead("Mood", actions)}${body}</section>`;
  if (!state.checkins) {
    return wrap(
      "",
      state.checkinsError
        ? problem("Check-ins could not be loaded", "checkins-retry")
        : loading("Loading check-ins")
    );
  }
  const list = todaysCheckins(state.checkins, state.today, state.timeZone);
  const latest = list[0];
  if (!latest) {
    const strip = EMOTIONS.map(
      (em) =>
        `<button type="button" class="wl-emo" style="${emoVars(em.core)}" data-act="checkin-seed" data-core="${em.core}"><span class="wl-emo__dot"></span>${coreLabel(em.core)}</button>`
    ).join("");
    return wrap(
      button("Start check-in", { act: "checkin-open", variant: "primary" }),
      `<div class="wl-emos" role="group" aria-label="Start with a feeling">${strip}</div>`
    );
  }
  const value = moodIndex(latest.feelingCore, latest.intensity ?? 3);
  const avg =
    Math.round(
      (list.reduce((s, c) => s + moodIndex(c.feelingCore, c.intensity ?? 3), 0) / list.length) * 10
    ) / 10;
  const fact = (label, text) => `<div><dt>${label}</dt><dd>${text}</dd></div>`;
  const pips = [1, 2, 3, 4, 5]
    .map((n) => `<span class="wl-pip${n <= (latest.intensity ?? 0) ? " is-on" : ""}"></span>`)
    .join("");
  const tags = latest.sensations?.length
    ? `<div class="jds-chiprow">${latest.sensations.map((s) => `<span class="jds-badge jds-badge--outline">${esc(s)}</span>`).join("")}</div>`
    : "";
  return wrap(
    `${button("Edit", { act: "checkin-edit-today", variant: "quiet" })}${button("Check in again", { act: "checkin-open" })}`,
    `<div class="wl-mood" style="${emoVars(latest.feelingCore)}"><div class="wl-mood__top"><span class="wl-emo__dot"></span><strong>${esc(latest.feelingSecondary || coreLabel(latest.feelingCore))}</strong>${latest.feelingSecondary ? `<span class="jds-caption">${esc(coreLabel(latest.feelingCore))}</span>` : ""}</div><dl class="wl-facts">${fact(
      "Mood",
      `${signed(value)}, ${esc((MOOD_BAND_LABELS[moodBand(value)] ?? "").toLowerCase())}`
    )}${fact(
      "Strength",
      `<span class="wl-pips" role="img" aria-label="${latest.intensity ?? 0} of 5">${pips}</span>`
    )}${list.length > 1 ? fact("Average", signed(avg)) + fact("Check-ins", String(list.length)) : ""}</dl>${tags}${latest.note ? `<p class="wl-mood__note">${esc(latest.note)}</p>` : ""}</div>`
  );
}

export const todaySection = (state) =>
  `<div class="wl-pair">${medCard(state)}${moodCard(state)}</div>`;
export { MOOD_BAND_LABELS };
