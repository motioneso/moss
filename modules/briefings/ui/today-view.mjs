import { safeHref } from "./markdown.mjs";
import { actionMeta, receivedLabel, sinceLabel } from "./view.mjs";

const esc = (value) =>
  String(value ?? "").replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]
  );

const BUTTON = "jds-btn jds-btn--sm";

/** Reply or View, taken from the row's own saved action. Row text is never used as a link. */
function primaryControl(row, busy) {
  const action = row.primaryAction;
  if (action?.kind === "reply" && typeof action.cacheMessageId === "string") {
    return `<button type="button" class="${BUTTON} jds-btn--secondary" data-reply="${esc(action.cacheMessageId)}"${busy}>Reply</button>`;
  }
  const href = action?.kind === "view" ? safeHref(action.href) : null;
  return href
    ? `<a class="${BUTTON} jds-btn--quiet" href="${esc(href)}" target="_blank" rel="noopener noreferrer">View</a>`
    : "";
}

function rowHtml(row, pending, locale) {
  const busy = pending ? " disabled" : "";
  const controls =
    row.status === "suggested"
      ? `${primaryControl(row, busy)}
        <button type="button" class="${BUTTON} jds-btn--secondary" data-act="accept"${busy}>Accept</button>
        <button type="button" class="${BUTTON} jds-btn--quiet" data-act="dismiss"${busy}>Dismiss</button>`
      : row.status === "accepted" || row.status === "dismissed"
        ? `<span class="jds-hint">${row.status === "accepted" ? "Accepted" : "Dismissed"}</span>`
        : primaryControl(row, busy);
  return `<li data-task="${esc(row.taskId)}">
    <div class="jds-rows__main">
      <span class="jds-rows__title">${esc(row.title)}</span>
      <span class="jds-rows__detail">${esc(row.explanation)}</span>
      <span class="jds-rows__detail">${esc(actionMeta(row, Date.now(), locale))}</span></div>
    <div class="jds-rows__actions">${controls}</div></li>`;
}

const sectionHead = (title, meta = "", level = 2) =>
  `<div class="jds-section-head jds-section-head--center jds-section-head--rule"><h${level} class="jds-section-head__title">${esc(title)}</h${level}>${meta ? `<span class="jds-section-head__meta">${esc(meta)}</span>` : ""}</div>`;

const VISIBLE_LIMIT = 5;
const REASON_LABEL = { important: "Important", waiting_on_them: "Waiting on them" };
export const CATCH_UP_FAILED = "That could not be saved. Try again.";

/** One catch-up email. `mark` is its in-memory handled state, if any. */
function entryHtml(entry, mark, pending, now, locale) {
  const busy = pending ? " disabled" : "";
  const sender = entry.senderName ?? "";
  const badge = entry.reason
    ? `<span class="jds-badge jds-badge--${entry.reason === "important" ? "amber" : "neutral"}">${esc(REASON_LABEL[entry.reason] ?? entry.reason)}</span>`
    : "";
  const href = typeof entry.openHref === "string" ? safeHref(entry.openHref) : null;
  const open = href
    ? `<a class="${BUTTON} jds-btn--quiet" href="${esc(href)}" target="_blank" rel="noopener noreferrer">Open</a>`
    : "";
  const reply =
    typeof entry.cacheMessageId === "string"
      ? `<button type="button" class="${BUTTON} jds-btn--quiet" data-reply="${esc(entry.cacheMessageId)}"${busy}>Reply</button>`
      : "";
  const received = Number.isNaN(Date.parse(entry.receivedAt))
    ? ""
    : receivedLabel(entry.receivedAt, now, locale);
  const handled = mark?.status === "added" || mark?.status === "dismissed";
  const controls = handled
    ? `<span class="jds-hint">${mark.status === "added" ? "Added to your tasks" : "Dismissed"}</span>
       <button type="button" class="${BUTTON} jds-btn--quiet" data-catch="undo"${busy}>Undo</button>`
    : `${open}${reply}
       <button type="button" class="${BUTTON} jds-btn--secondary" data-catch="add"${busy}>Add task</button>
       <button type="button" class="${BUTTON} jds-btn--quiet" data-catch="dismiss" aria-label="Dismiss email from ${esc(sender)}"${busy}>Dismiss</button>`;
  return `<li data-entry="${esc(entry.id)}">
    <div class="jds-rows__main">
      <span class="jds-rows__title catchup-sender">${esc(sender)}${badge}</span>
      <span class="jds-rows__detail">${esc(entry.summary ?? "")}</span>
      ${received ? `<span class="jds-rows__detail">${esc(received)}</span>` : ""}</div>
    <div class="jds-rows__actions">${controls}</div></li>`;
}

/** The catch-up block. Empty text when no entries remain. */
export function catchUpHtml(
  catchUp,
  { marks = {}, expanded = false, pending = false, failed = "" },
  now,
  locale
) {
  const entries = Array.isArray(catchUp?.entries) ? catchUp.entries : [];
  if (entries.length === 0) return "";
  const shown = expanded ? entries : entries.slice(0, VISIBLE_LIMIT);
  const more = entries.length - shown.length;
  const count = `${entries.length} ${entries.length === 1 ? "email" : "emails"} ${sinceLabel(catchUp.since, now, locale)}`;
  const error = failed ? `<p class="jds-hint jds-hint--error" role="alert">${esc(failed)}</p>` : "";
  const foot = [
    more > 0
      ? `<button type="button" class="${BUTTON} jds-btn--quiet" data-catch="more">Show ${more} more</button>`
      : "",
    catchUp.leftOutCount > 0
      ? `<span class="jds-hint">Left out ${catchUp.leftOutCount} newsletters, receipts and notifications</span>`
      : ""
  ].join("");
  return `<section class="catchup" aria-label="Catch-up">${sectionHead("Catch-up", count)}
    ${error}
    <ul class="jds-rows">${shown.map((e) => entryHtml(e, marks[e.id], pending, now, locale)).join("")}</ul>
    ${foot ? `<div class="catchup__foot">${foot}</div>` : ""}</section>`;
}

/** The whole section. Empty text hides the frame. */
export function sectionHtml(
  { phase, data, busy = "", error = "", catchState = {} },
  locale,
  now = Date.now()
) {
  const catchUp =
    phase === "ready"
      ? catchUpHtml(data.catchUp, { ...catchState, pending: busy !== "" }, now, locale)
      : "";
  if (phase === "ready" && data.state === "none" && !error && !catchUp) return "";
  const rows = data?.rows ?? [];
  const waiting = rows.filter((r) => r.status === "suggested").length;
  if (phase === "loading") {
    return `<section aria-label="Needs you" aria-busy="true">${sectionHead("Needs you")}<div class="jds-load" role="status">Checking what needs you</div></section>`;
  }
  if (phase === "error") {
    return `<section aria-label="Needs you">${sectionHead("Needs you")}<div class="jds-empty" role="alert"><div class="jds-empty__title">What needs you could not be loaded</div><div class="jds-empty__actions"><button type="button" class="jds-btn jds-btn--secondary" data-act="retry">Try again</button></div></div></section>`;
  }
  if (rows.length === 0 && catchUp && !error) return catchUp;
  const failure = error ? `<p class="jds-hint jds-hint--error" role="alert">${esc(error)}</p>` : "";
  const body = rows.length
    ? `<ul class="jds-rows">${rows.map((r) => rowHtml(r, busy !== "", locale)).join("")}</ul>`
    : catchUp
      ? ""
      : `<p class="jds-hint">No suggestions right now</p>`;
  const meta = rows.length ? `${waiting} ${waiting === 1 ? "needs" : "need"} you` : "";
  return `<section class="needs-you" aria-label="Needs you">${sectionHead("Needs you", meta)}${failure}${body}</section>${catchUp}`;
}
