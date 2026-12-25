// The mood and medication chart.
import { EMOTIONS, coreLabel, emoVars, localDay, localDayOffset, moodIndex } from "./core.mjs";
import { esc, failed, icons, loading, notice, sectionHead, signed } from "./html.mjs";

const LEFT = 48;
const RIGHT = 0;
const MOOD_TOP = 16;
const MOOD_H = 180;
const MOOD_BOT = MOOD_TOP + MOOD_H;
const DIVIDER = MOOD_BOT + 16;
const MARK_TOP = DIVIDER + 9;
const MARK_H = 22;
const MARK_MID = MARK_TOP + MARK_H / 2;
const H = MARK_TOP + MARK_H + 18;
const LABEL_GAP = 60;

// The chart is drawn at the width it has on screen, so its text never scales.
let VW = 760;
let PLOT_W = VW - LEFT - RIGHT;

export function setChartWidth(width) {
  VW = Math.max(280, Math.round(width));
  PLOT_W = VW - LEFT - RIGHT;
}

export const avgMood = (cks) =>
  cks.length === 0
    ? null
    : Math.round(
        (cks.reduce((s, c) => s + moodIndex(c.feelingCore, c.intensity ?? 3), 0) / cks.length) * 10
      ) / 10;

function shortLabel(day, locale) {
  return new Intl.DateTimeFormat(locale, {
    month: "short",
    day: "numeric",
    timeZone: "UTC"
  }).format(new Date(`${day}T12:00:00Z`));
}

/** One point per day in the window, oldest first. */
export function buildDays({ range, today, timeZone, checkins, adherence, locale }) {
  const byDay = new Map();
  for (const c of checkins) {
    const d = localDay(c.checkedInAt ?? c.createdAt ?? "", timeZone);
    if (d) byDay.set(d, [...(byDay.get(d) ?? []), c]);
  }
  const summary = new Map((adherence?.days ?? []).map((d) => [d.date, d]));
  return Array.from({ length: range }, (_, i) => {
    const date = localDayOffset(range - 1 - i, today);
    const s = summary.get(date);
    const list = byDay.get(date) ?? [];
    return {
      date,
      label: shortLabel(date, locale),
      isToday: date === today,
      checkin: list[0] ?? null,
      checkins: list,
      medFrac: s && s.scheduledCount > 0 ? s.takenCount / s.scheduledCount : 0,
      medTaken: s?.takenCount ?? 0,
      medDenom: s?.scheduledCount ?? 0,
      doses: s?.doses ?? []
    };
  });
}

export function dayDescription(day) {
  const mood = avgMood(day.checkins);
  const moodText =
    mood === null
      ? "No check-in"
      : `Mood ${signed(mood)}. ${day.checkin?.feelingCore ?? ""}${day.checkin?.feelingSecondary ? `, ${day.checkin.feelingSecondary}` : ""}`;
  const doses = (day.doses ?? [])
    .filter((d) => !d.prn)
    .map((d) => `${d.name}: ${d.status}`)
    .join(". ");
  return `${day.isToday ? "Today" : day.label}. ${moodText}. Medication: ${day.medTaken} of ${day.medDenom} taken${day.isToday ? " so far" : ""}.${doses ? ` ${doses}.` : ""}`;
}

const xOf = (i, n) => LEFT + ((i + 0.5) / n) * PLOT_W;
const moodY = (v) => MOOD_TOP + (1 - (v + 5) / 10) * MOOD_H;

function tooltip(d) {
  const v = avgMood(d.checkins);
  const mood =
    d.checkin && v !== null
      ? `<div class="wl-tip__mood"><span class="wl-dot" style="${emoVars(d.checkin.feelingCore)}"></span>${esc(d.checkin.feelingSecondary || coreLabel(d.checkin.feelingCore))}<span class="wl-tip__value">${signed(v)}</span></div>`
      : `<div class="wl-tip__mood">${d.isToday ? "No check-in yet" : "No check-in"}</div>`;
  const doses = (d.doses ?? [])
    .filter((x) => !x.prn)
    .map(
      (x) =>
        `<div class="wl-tip__row"><span>${esc(x.name)}</span><span class="wl-tip__status">${esc(x.status)}</span></div>`
    )
    .join("");
  return `<div aria-hidden="true" class="wl-tip" data-tip><div class="wl-tip__day">${d.isToday ? "Today" : esc(d.label)}</div>${mood}${
    d.medDenom
      ? `<div class="wl-tip__row wl-tip__row--head"><span>Medication</span><span>${d.medTaken} of ${d.medDenom}</span></div>${doses}`
      : ""
  }</div>`;
}

export function chartView(days, chart) {
  const n = days.length;
  const colW = PLOT_W / n;
  const active = chart.pinned ?? chart.hover;
  const step = Math.max(1, Math.ceil(LABEL_GAP / colW));
  const guides = [5, 2.5, 0, -2.5, -5]
    .map(
      (g) =>
        `<line x1="${LEFT}" y1="${moodY(g)}" x2="${VW - RIGHT}" y2="${moodY(g)}" stroke="var(--border)" stroke-width="1" stroke-dasharray="${g === 0 ? "0" : "2 4"}" opacity="${g === 0 ? 1 : 0.7}"/>`
    )
    .join("");
  const pts = days.map((d, i) => ({ i, d, v: avgMood(d.checkins) })).filter((p) => p.v !== null);
  const line = pts.map((p, k) => `${k ? "L" : "M"}${xOf(p.i, n)} ${moodY(p.v)}`).join(" ");
  const dots = pts
    .map(
      (p) =>
        `<circle cx="${xOf(p.i, n)}" cy="${moodY(p.v)}" r="${active === p.i ? 6 : 4.4}" fill="var(--wellness-${p.d.checkin.feelingCore}-tint)" stroke="var(--surface)" stroke-width="1.5" opacity="${active == null || active === p.i ? 1 : 0.45}"/>`
    )
    .join("");
  const marks = days
    .map((d, i) => {
      const op = d.isToday ? 0.5 : 1;
      const mark =
        d.medFrac <= 0
          ? ""
          : d.medFrac >= 0.999
            ? `<circle cx="${xOf(i, n)}" cy="${MARK_MID}" r="3.7" fill="var(--accent-fg)" opacity="${op}"/>`
            : `<circle cx="${xOf(i, n)}" cy="${MARK_MID}" r="3.3" fill="var(--accent-fg)" opacity="${(0.34 + 0.4 * d.medFrac) * op}"/>`;
      return `<g opacity="${active != null && active !== i ? 0.34 : 1}">${mark}</g>`;
    })
    .join("");
  const labels = days
    .map((d, i) =>
      (n - 1 - i) % step === 0
        ? `<text x="${d.isToday ? VW : xOf(i, n)}" y="${H - 3}" text-anchor="${d.isToday ? "end" : "middle"}" class="wl-axis">${d.isToday ? "Today" : esc(d.label)}</text>`
        : ""
    )
    .join("");
  const cols = days
    .map(
      (_, i) =>
        `<rect x="${xOf(i, n) - colW / 2}" y="0" width="${colW}" height="${H}" fill="transparent" data-col="${i}"/>`
    )
    .join("");
  const band =
    active != null
      ? `<rect x="${xOf(active, n) - colW / 2}" y="${MOOD_TOP - 6}" width="${colW}" height="${H - MOOD_TOP}" rx="5" fill="var(--surface-2)"/>`
      : "";
  const options = days
    .map(
      (d, i) =>
        `<option value="${i}"${chart.pinned === i ? " selected" : ""}>${d.isToday ? "Today" : esc(d.label)}</option>`
    )
    .join("");
  const rows = days
    .map(
      (d) =>
        `<tr><th scope="row">${d.isToday ? "Today" : esc(d.label)}</th><td>${avgMood(d.checkins) === null ? "No check-in" : signed(avgMood(d.checkins))}</td><td>${d.medDenom ? `${d.medTaken} of ${d.medDenom}` : "None due"}</td></tr>`
    )
    .join("");
  const pinned = chart.pinned != null ? days[chart.pinned] : null;
  return `<div class="wl-plot"><svg viewBox="0 0 ${VW} ${H}" height="${H}" role="img" aria-label="Mood trend with daily medication adherence">
        ${guides}
        <text x="0" y="${moodY(5) + 4}" class="wl-axis">Bright</text>
        <text x="0" y="${moodY(0) + 4}" class="wl-axis">Even</text>
        <text x="0" y="${moodY(-5) + 4}" class="wl-axis">Heavy</text>
        ${band}<path d="${line}" fill="none" stroke="var(--text-faint)" stroke-width="1.6" stroke-linejoin="round" stroke-linecap="round"/>${dots}
        <line x1="${LEFT}" y1="${DIVIDER}" x2="${VW - RIGHT}" y2="${DIVIDER}" stroke="var(--border)" stroke-width="1"/>
        ${days.some((d) => d.medDenom) ? `<text x="0" y="${MARK_MID + 4}" class="wl-axis">Doses</text>` : ""}
        ${marks}${labels}${cols}
      </svg>${active != null && days[active] ? tooltip(days[active]) : ""}</div>
    <div class="wl-plotfoot"><div class="wl-legend">${EMOTIONS.map((e) => `<span><span class="wl-dot" style="${emoVars(e.core)}"></span>${coreLabel(e.core)}</span>`).join("")}</div>
      <select class="jds-select" aria-label="Inspect a day" data-field="inspect"><option value="">Choose a day</option>${options}</select></div>
    ${pinned ? `<p class="wl-dayline" role="status">${esc(dayDescription(pinned))}</p>` : ""}
    <details class="wl-values jds-details" data-details${chart.detailsOpen ? " open" : ""}><summary>Daily values</summary><table><thead><tr><th scope="col">Day</th><th scope="col">Mood</th><th scope="col">Doses taken</th></tr></thead><tbody>${rows}</tbody></table></details>`;
}

/** Puts the tooltip beside its day, clamped to the chart, after the markup is in place. */
export function placeTooltip(root, index, count, days) {
  const tip = root.querySelector("[data-tip]");
  const canvas = root.querySelector(".wl-plot");
  if (!tip || !canvas || index == null) return;
  const scale = canvas.clientWidth / VW;
  const px = xOf(index, count) * scale;
  const mood = avgMood(days[index].checkins);
  const py = (mood === null ? MOOD_TOP + 10 : moodY(mood)) * scale;
  tip.style.left = `${Math.max(0, Math.min(canvas.clientWidth - tip.offsetWidth, px - tip.offsetWidth / 2))}px`;
  tip.style.top = `${Math.max(0, Math.min(canvas.clientHeight - tip.offsetHeight, py - tip.offsetHeight))}px`;
}

export function trendsView(state, days) {
  const t = state.trends;
  const has = Boolean(t.checkins && t.adherence);
  const status = !has
    ? t.error
      ? failed("Trends could not be loaded", "trends-retry")
      : loading("Loading trends")
    : t.error
      ? notice("Trends could not be refreshed", "trends-retry")
      : "";
  const seg = `<div class="jds-segmented" role="group" aria-label="Chart range">${[14, 30].map((r) => `<button type="button" class="jds-segmented__opt" aria-pressed="${t.range === r}" data-act="range" data-range="${r}">${r} days</button>`).join("")}</div>`;
  const help = t.helpOpen
    ? `<div class="jds-popover__panel" role="dialog" aria-label="Reading this chart"><dl class="wl-key"><dt>Mood line</dt><dd>Each check-in lands between Heavy, -5, and Bright, +5. The dot takes the colour of the feeling.</dd><dt>Doses</dt><dd>A full dot is every dose taken that day. A faint dot is some of them.</dd></dl></div>`
    : "";
  const actions = `<span class="jds-popover" data-help><button type="button" class="jds-iconbtn" aria-label="Reading this chart" aria-expanded="${t.helpOpen}" data-act="help-toggle">${icons.help()}</button>${help}</span>${seg}`;
  return `<section aria-label="Trends">${sectionHead("Trends", actions)}${status}${has ? chartView(days, state.chart) : ""}</section>`;
}
