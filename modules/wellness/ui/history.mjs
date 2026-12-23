// Check-in history.
import { clockOptions } from "./guest-bridge.mjs";
import {
  MOOD_BAND_LABELS,
  coreLabel,
  emoVars,
  localDay,
  moodBand,
  moodIndex,
  stamp
} from "./core.mjs";
import { button, esc, icons, loading, notice, problem, sectionHead, signed } from "./html.mjs";

export function historyRows(history, filter) {
  let rows = history.slice().sort((a, b) => (stamp(b) < stamp(a) ? -1 : 1));
  if (filter === "notes")
    rows = rows.filter((c) => c.note && (c.feelingCore === "sad" || c.feelingCore === "anger"));
  return rows;
}

function whenText(full, today, timeZone) {
  if (!full) return "";
  const day = localDay(full, timeZone);
  if (day === today) return "Today";
  return new Intl.DateTimeFormat(undefined, {
    weekday: "short",
    month: "short",
    day: "numeric",
    timeZone: "UTC"
  }).format(new Date(`${day}T12:00:00Z`));
}

const clockText = (full, timeZone) =>
  full.length > 10
    ? new Intl.DateTimeFormat(undefined, { ...clockOptions(), timeZone }).format(new Date(full))
    : "";

function entry(ck, open, today, timeZone) {
  const full = stamp(ck);
  const id = `checkin-${esc(ck.id)}`;
  const value = moodIndex(ck.feelingCore, ck.intensity ?? 3);
  const feeling = ck.feelingSecondary || coreLabel(ck.feelingCore);
  const detail = open
    ? `<div id="${id}" class="wl-entry__detail">${ck.note ? `<p class="wl-mood__note">${esc(ck.note)}</p>` : ""}${
        ck.sensations?.length
          ? `<div class="jds-chiprow">${ck.sensations.map((s) => `<span class="jds-badge jds-badge--outline">${esc(s)}</span>`).join("")}</div>`
          : ""
      }<div class="wl-entry__foot"><span class="jds-caption">${ck.intensity ? `Strength ${ck.intensity} of 5, ` : ""}mood ${(MOOD_BAND_LABELS[moodBand(value)] ?? "").toLowerCase()}</span>${button("Edit", { act: "history-edit", extra: ` data-id="${esc(ck.id)}"` })}</div></div>`
    : "";
  return `<li class="wl-entry${open ? " is-open" : ""}"><button type="button" class="wl-entry__head" aria-expanded="${open}" aria-controls="${id}" data-act="history-toggle" data-id="${esc(ck.id)}"><span class="wl-entry__when"><span>${esc(whenText(full, today, timeZone))}</span><span class="jds-caption">${esc(clockText(full, timeZone))}</span></span><span class="wl-entry__feeling" style="${emoVars(ck.feelingCore)}"><span class="wl-dot"></span><span class="jds-rows__title">${esc(feeling)}</span>${ck.feelingSecondary ? `<span class="jds-caption">${esc(coreLabel(ck.feelingCore))}</span>` : ""}</span><span class="wl-entry__note" ${ck.note ? 'title="Has a note"' : ""}>${ck.note ? icons.note() : ""}</span><span class="wl-entry__value">${signed(value)}</span><span class="wl-entry__chev">${icons.chevron()}</span></button>${detail}</li>`;
}

export function historyView(state) {
  const h = state.history;
  const { today, timeZone } = state;
  const filtered = state.histFilter === "notes";
  const wrap = (actions, body) =>
    `<section aria-label="Check-in history">${sectionHead("History", actions)}${body}</section>`;
  if (!h.pages) {
    return wrap(
      "",
      h.error
        ? problem("Check-in history could not be loaded", "history-retry")
        : loading("Loading check-in history")
    );
  }
  const rows = historyRows(h.items, state.histFilter);
  const shown = rows.slice(0, h.limit);
  const filter = filtered
    ? `<span class="jds-chip">Sad or angry, with a note<button type="button" class="jds-chip__x" aria-label="Clear filter" data-act="hist-clear">${icons.x(14)}</button></span>`
    : "";
  const empty = `<div class="jds-empty"><div class="jds-empty__title">${filtered ? "No check-ins match" : "No check-ins yet"}</div></div>`;
  const hidden = rows.length - h.limit;
  const label = h.loadingMore
    ? "Loading"
    : h.moreError
      ? "Try again"
      : hidden > 0
        ? `Show ${Math.min(10, hidden)} more`
        : "Load older check-ins";
  const more =
    hidden > 0 || h.next || h.moreError
      ? `<div class="wl-more">${h.moreError ? `<span role="alert">Older check-ins could not be loaded</span>` : ""}${button(label, { act: "history-more", disabled: h.loadingMore })}</div>`
      : "";
  return wrap(
    filter,
    `${h.error ? notice("Check-in history could not be refreshed", "history-retry") : ""}${
      shown.length
        ? `<ul class="jds-rows wl-entries">${shown.map((ck) => entry(ck, h.openId === ck.id, today, timeZone)).join("")}</ul>`
        : empty
    }${more}`
  );
}
