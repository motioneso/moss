// The Upcoming screen: the month's bills, suggestions and saved bill plans.
import {
  esc,
  button,
  badge,
  sectionHead,
  emptyState,
  loadingLine,
  errorState,
  stepper,
  note
} from "./html.mjs";
import { formatCents, monthLabel, shortDayLabel } from "./format.mjs";
import {
  accountName,
  billTotals,
  cadenceLabel,
  categoryName,
  occurrenceDate,
  occurrenceKey,
  quietState,
  stateLabel,
  weekdayDayLabel,
  weeksOf
} from "./upcoming-model.mjs";
import { billDialog } from "./bill-dialogs.mjs";

function actions(o, view, busy) {
  const target = `${o.name}, ${shortDayLabel(occurrenceDate(o))}`;
  const key = ` data-key="${esc(occurrenceKey(o))}"`;
  const one = (label, act, short = label) =>
    `<button type="button" class="jds-btn jds-btn--secondary jds-btn--sm" data-act="${act}"${key} aria-label="${esc(label)}, ${esc(target)}"${busy ? " disabled" : ""}>${short}</button>`;
  const parts =
    o.state === "projected"
      ? [one("Match posted", "bill-match", "Match"), one("Skip occurrence", "bill-skip", "Skip")]
      : [one("Undo review", "bill-undo")];
  if (o.canRecordEntry) parts.push(one("Record bill entry", "bill-record", "Record"));
  if (o.canAdjust) parts.push(one("Change this occurrence", "bill-adjust", "Change"));
  if (o.canAdjust && o.adjusted) parts.push(one("Reset one-off change", "bill-reset", "Reset"));
  return `<div class="jds-rows__actions">${parts.join("")}</div>`;
}

function row(o, view, busy) {
  const date = occurrenceDate(o);
  const bits = [weekdayDayLabel(date)];
  if (o.adjusted) bits.push(`one-off change from ${shortDayLabel(o.dueDate)}`);
  bits.push(accountName(view, o.accountId), categoryName(view, o.categoryId));
  const tone = o.state === "posted" ? "success" : o.state === "projected" ? "neutral" : "warning";
  return `<li><div class="jds-rows__main"><strong class="jds-rows__title">${esc(o.name)}</strong><span class="jds-rows__detail">${esc(bits.join(" · "))}</span></div>${quietState(o, view) ? "" : badge(stateLabel(o, view), tone)}<span class="jds-rows__figure">${formatCents(o.expectedCents, view.isoCurrency)}</span>${actions(o, view, busy)}</li>`;
}

function planRow(p, view, busy) {
  const ends = p.endDate
    ? p.endDate < view.today
      ? `stopped after ${shortDayLabel(p.endDate)}`
      : `stops ${shortDayLabel(p.endDate)}`
    : "";
  const bits = [
    accountName(view, p.accountId),
    `${cadenceLabel(p.cadence)} from ${shortDayLabel(p.anchorDate)}`
  ];
  if (ends) bits.push(ends);
  const live = !p.endDate || p.endDate >= view.today;
  const stop =
    live && p.cadence !== "once"
      ? button(p.endDate ? "Stop sooner" : "Stop future bills", {
          act: "bill-stop",
          extra: ` data-plan="${esc(p.id)}"${busy ? " disabled" : ""}`
        })
      : "";
  return `<li><div class="jds-rows__main"><strong class="jds-rows__title">${esc(p.name)}</strong><span class="jds-rows__detail">${esc(bits.join(" · "))}</span></div><span class="jds-rows__figure">${formatCents(p.amountCents, view.isoCurrency)}</span>${stop ? `<div class="jds-rows__actions">${stop}</div>` : ""}</li>`;
}

function suggestionRow(s, view, busy) {
  const extra = ` data-sug="${esc(s.payeeKey)}|${esc(s.accountId)}|${esc(s.cadence)}|${s.amountCents}"${busy ? " disabled" : ""}`;
  return `<li><div class="jds-rows__main"><strong class="jds-rows__title">${esc(s.name)}</strong><span class="jds-rows__detail">${esc(`${cadenceLabel(s.cadence)} · last ${shortDayLabel(s.lastDate)} · next ${shortDayLabel(s.nextDate)} · ${s.accountName ?? ""}`)}</span></div><span class="jds-rows__figure">${formatCents(s.amountCents, view.isoCurrency)}</span><div class="jds-rows__actions">${button("Add as a bill", { act: "sug-add", extra })}${button("Dismiss", { act: "sug-dismiss", variant: "quiet", extra })}</div></li>`;
}

const hasBills = (v) => v.plans.length > 0 || v.occurrences.length > 0;

export const upcomingActions = (s) =>
  s.data && !s.data.setupRequired && !s.error
    ? `${s.blocked ? button("Check saved bills", { act: "bill-reload" }) : ""}${hasBills(s.data) ? button("Add a bill", { act: "bill-add", variant: "primary", disabled: s.busy }) : ""}`
    : "";

export function upcomingView(s) {
  const head = `<div class="jds-toolbar">${stepper({ label: monthLabel(s.month), prev: "bill-prev", next: "bill-next" })}</div>`;
  const message = s.message ? note("info", s.message) : "";
  if (s.error) {
    return `${head}${errorState("Bills could not be loaded", button("Try again", { act: "bill-reload", size: "md" }))}`;
  }
  const v = s.data;
  if (!v) return `${head}${loadingLine("Loading bills")}`;
  if (v.setupRequired) {
    return `${head}${emptyState("Choose a budget currency", "Bills follow the currency your budget uses.", button("Open Budget", { act: "tab", variant: "primary", extra: ' data-tab="budget"' }))}`;
  }
  const busy = s.busy;
  const addBtn = button("Add a bill", { act: "bill-add", variant: "primary", disabled: busy });
  const totals = billTotals(v.occurrences);
  const money = (c) => formatCents(c, v.isoCurrency);
  const weeks = weeksOf(v.occurrences);
  const list = weeks.length
    ? weeks
        .map(
          (w) =>
            `<section class="fnm-week"><h3 class="jds-eyebrow">${esc(w.label)}</h3><ul class="jds-rows">${w.items.map((o) => row(o, v, busy)).join("")}</ul></section>`
        )
        .join("")
    : `<p class="jds-hint">Nothing due in ${esc(monthLabel(s.month))}</p>`;
  const bills = !hasBills(v)
    ? emptyState("No bills yet", "", addBtn, true)
    : `<section>${sectionHead("Bills due", `${money(totals.due)} due · ${money(totals.paid)} paid · ${money(totals.toGo)} to go`)}<div class="fnm-weeks">${list}</div></section>`;
  const sug = s.suggestions?.length
    ? `<section>${sectionHead("Suggested bills")}<ul class="jds-rows">${s.suggestions.map((x) => suggestionRow(x, v, busy)).join("")}</ul></section>`
    : "";
  const plans = v.plans.length
    ? `<section>${sectionHead("Your bill plans")}<ul class="jds-rows">${v.plans.map((p) => planRow(p, v, busy)).join("")}</ul></section>`
    : "";
  return `${head}${message}<div class="fnm-sections">${bills}${sug}${plans}</div>${s.dialog ? billDialog(s.dialog, v) : ""}`;
}
