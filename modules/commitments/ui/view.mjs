export const esc = (value) =>
  String(value ?? "").replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]
  );

/** Calendar arithmetic in the browser's local zone, including daylight saving changes. */
export function snoozeUntil(choice, now, date) {
  const local = new Date(now);
  if (choice === "date") {
    if (!/^\d{4}-\d{2}-\d{2}$/.test(date ?? "")) throw new Error("Pick a future date.");
    const [year, month, day] = date.split("-").map(Number);
    local.setFullYear(year, month - 1, day);
    if (local.getFullYear() !== year || local.getMonth() !== month - 1 || local.getDate() !== day)
      throw new Error("Pick a valid date.");
  } else if (choice === "tomorrow" || choice === "week") {
    local.setDate(local.getDate() + (choice === "tomorrow" ? 1 : 7));
  } else throw new Error("Choose when to review this again.");
  local.setHours(0, 0, 0, 0);
  if (local.getTime() <= new Date(now).getTime()) throw new Error("Pick a future date.");
  return local.toISOString();
}

export function dueLabel(value, locale) {
  if (!value) return "";
  const date = new Date(`${value}T12:00:00`);
  return Number.isNaN(date.getTime())
    ? ""
    : `Due ${date.toLocaleDateString(locale, { month: "short", day: "numeric" })}`;
}

const names = { email: "Email", chat: "Chat", notes: "Notes" };

function rowHtml(row, busy, picker, pickerDate, minimumDate) {
  const id = esc(row.id);
  const disabled = busy ? " disabled" : "";
  const sources = [
    ...new Set([
      ...(row.evidence ?? []).map((s) => s.sourceKind),
      ...(row.threadRef ? ["email"] : [])
    ])
  ].filter((s) => names[s]);
  const meta = [
    row.counterpartyLabel ? `To ${row.counterpartyLabel}` : "",
    dueLabel(row.dueLocalDate),
    ...sources.map((s) => names[s])
  ]
    .filter(Boolean)
    .map((s) => `<span>${esc(s)}</span>`)
    .join("");
  return `<li class="commitments-row" data-candidate="${id}"${busy === row.id ? ' aria-busy="true"' : ""}>
    <div class="jds-rows__main"><span class="jds-rows__title">${esc(row.title)}</span>
      <span class="jds-rows__detail commitments-meta">${meta}</span></div>
    <div class="jds-rows__actions">
      <button type="button" class="jds-btn jds-btn--secondary jds-btn--sm" data-act="accepted"${disabled}>Accept</button>
      <div class="jds-menu"><button type="button" class="jds-btn jds-btn--quiet jds-btn--sm" data-menu-trigger aria-haspopup="menu" aria-expanded="false"${disabled}>Snooze</button>
        <div class="jds-menu__list" role="menu" aria-label="Snooze" hidden>
          <button type="button" role="menuitem" data-act="tomorrow">Tomorrow</button>
          <button type="button" role="menuitem" data-act="week">Next week</button>
          <button type="button" role="menuitem" data-act="pick">Pick a date</button></div></div>
      <button type="button" class="jds-btn jds-btn--quiet jds-btn--sm" data-act="rejected"${disabled}>Reject</button></div>
    ${
      picker === row.id
        ? `<form class="commitments-date" data-date-form><label class="jds-label" for="snooze-date">Snooze until</label>
      <input class="jds-input" id="snooze-date" type="date" required value="${esc(pickerDate)}" min="${esc(minimumDate)}"${disabled} />
      <button class="jds-btn jds-btn--secondary jds-btn--sm"${disabled}>Snooze</button>
      <button type="button" class="jds-btn jds-btn--quiet jds-btn--sm" data-act="cancel"${disabled}>Cancel</button></form>`
        : ""
    }</li>`;
}

export function sectionHtml({
  phase,
  rows = [],
  busy = "",
  error = "",
  notice = "",
  picker = "",
  pickerDate = "",
  minimumDate = ""
}) {
  if (phase === "ready" && rows.length === 0 && !error) return "";
  const count =
    phase === "ready" ? `<span class="jds-section-head__meta">${rows.length} to review</span>` : "";
  const open = `<section aria-labelledby="commitments-title"${phase === "loading" ? ' aria-busy="true"' : ""}>
    <div class="jds-section-head jds-section-head--center jds-section-head--rule"><h2 class="jds-section-head__title" id="commitments-title">Things you said you would do</h2>${count}</div>`;
  if (phase === "loading")
    return `${open}<div class="jds-load" role="status">Loading commitments</div></section>`;
  if (phase === "error")
    return `${open}<div class="jds-empty" role="alert" data-error-code="commitments_today_unavailable"><div class="jds-empty__title">Your commitments could not be loaded</div><div class="jds-empty__actions"><button type="button" class="jds-btn jds-btn--secondary" data-act="retry">Try again</button></div></div></section>`;
  const failure = error
    ? `<div class="commitments-feedback" role="alert" data-error-code="commitments_today_unavailable"><p class="jds-hint jds-hint--error">${esc(error)}</p><button type="button" class="jds-btn jds-btn--quiet jds-btn--sm" data-act="retry">Reload suggestions</button></div>`
    : "";
  return `${open}${failure}${notice ? `<p class="jds-hint" role="status">${esc(notice)}</p>` : ""}<ul class="jds-rows">${rows.map((r) => rowHtml(r, busy, picker, pickerDate, minimumDate)).join("")}</ul></section>`;
}
