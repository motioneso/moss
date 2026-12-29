// The band at the top: where today stands, then the two figures that change slowly.
import { notice, signed } from "./html.mjs";
import { MOOD_BAND_LABELS, moodBand } from "./core.mjs";
import { todaysCheckins } from "./today.mjs";

/** Drawn once. The words, figures and Export slot fill in separately, so a repaint of one never wipes another. */
export const heroShell = () =>
  `<header class="jds-masthead jds-masthead--field jds-masthead--compact"><div class="jds-masthead__row"><div class="jds-masthead__main"><p class="jds-masthead__eyebrow">Today</p><h1 class="jds-masthead__title"><span id="wl-herotitle">Wellness</span></h1><p class="jds-masthead__lede" id="wl-herolede"></p></div><div class="jds-masthead__aside"><div id="wl-herostats"></div><span id="wl-export-slot"></span></div></div></header>`;

/** Medication first while doses are left, then how the day feels. */
export function heroText(state) {
  const scheduled = (state.med.schedule?.slots ?? []).filter((slot) => !slot.asNeeded);
  const left = scheduled.filter(
    (slot) => slot.status !== "taken" && slot.status !== "skipped"
  ).length;
  const doses = !scheduled.length
    ? ""
    : left === 0
      ? "All doses logged"
      : left === 1
        ? "1 dose left"
        : `${left} doses left`;
  if (!state.checkins) return { title: doses || "Wellness", lede: "" };
  const latest = todaysCheckins(state.checkins, state.today, state.timeZone)[0];
  const feeling = latest
    ? `Feeling ${(latest.feelingSecondary || latest.feelingCore).toLowerCase()}`
    : "Not checked in yet";
  return doses ? { title: doses, lede: feeling } : { title: feeling, lede: "" };
}

const figure = (label, value, attrs = "") =>
  `<div class="jds-masthead__figure"><dt class="jds-masthead__figure-label">${label}</dt><dd class="jds-masthead__figure-value"${attrs}>${value}</dd></div>`;

export function heroStats(state, avgMood, streak) {
  if (!state.checkins) {
    return `<p role="status">${state.checkinsError ? "Check-ins unavailable" : "Loading check-ins"}</p>`;
  }
  const figures = [];
  if (avgMood !== null)
    figures.push(
      figure(
        "Mood, 14 days",
        `${signed(avgMood)}<small> ${MOOD_BAND_LABELS[moodBand(avgMood)] ?? ""}</small>`
      )
    );
  if (streak > 0)
    figures.push(
      figure(
        "Streak",
        `${streak}<small> ${streak === 1 ? "day" : "days"}</small>`,
        ' title="Days in a row with a check-in, through yesterday"'
      )
    );
  return figures.length ? `<dl class="jds-masthead__figures">${figures.join("")}</dl>` : "";
}

/** The sections say so themselves when nothing has loaded, so this covers a failed refresh only. */
export const errorLine = (state) =>
  state.checkinsError && state.checkins
    ? notice("Check-ins could not be refreshed", "checkins-retry")
    : "";
