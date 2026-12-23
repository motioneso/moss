import { safeHref, renderMarkdown } from "./markdown.mjs";
import {
  actionMeta,
  contributionFor,
  finalsLines,
  formatAge,
  monthDay,
  readGaps,
  receivedLabel,
  sinceLabel,
  sourceLabel,
  timeText,
  tonightLine
} from "./view.mjs";

export const esc = (s) =>
  String(s).replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]
  );

const REASON_LABEL = { waiting_on_them: "Waiting on them", important: "Important" };
const VISIBLE_LIMIT = 5;
const QUIET = "jds-btn jds-btn--sm jds-btn--quiet";

const replyButton = (id) =>
  typeof id === "string"
    ? `<button type="button" class="${QUIET}" data-reply="${esc(id)}">Reply</button>`
    : "";

function linkButton(href, label) {
  if (href.startsWith("/") && !href.startsWith("//")) {
    return `<button type="button" class="${QUIET}" data-go="${esc(href)}">${label}</button>`;
  }
  const safe = safeHref(href);
  return safe
    ? `<a class="${QUIET}" href="${esc(safe)}" target="_blank" rel="noopener noreferrer">${label}</a>`
    : "";
}

function actionButton(row) {
  const action = row.primaryAction;
  if (action?.kind === "reply") return replyButton(action.cacheMessageId);
  if (action?.kind === "view" && typeof action.href === "string") {
    return linkButton(action.href, "View");
  }
  return "";
}

/** One ruled section: a heading, an optional quiet count and an optional action at the right. */
function section(id, title, { meta = "", action = "" }, body) {
  const end = action
    ? `<div class="jds-section-head__actions">${action}</div>`
    : meta
      ? `<span class="jds-section-head__meta">${esc(meta)}</span>`
      : "";
  return `<section${id ? ` id="${id}"` : ""} aria-label="${esc(title)}">
    <div class="jds-section-head jds-section-head--center jds-section-head--rule"><h2 class="jds-section-head__title">${esc(title)}</h2>${end}</div>
    ${body}</section>`;
}

/** Suggested-task rows. Accepting and dismissing live on Today, so rows here are read only. */
export function actionRowsHtml(rows, now, locale) {
  if (!Array.isArray(rows) || rows.length === 0) return "";
  const items = rows.map(
    (row) => `<li><div class="jds-rows__main">
        <span class="jds-rows__title">${esc(row.title ?? "")}</span>
        <span class="jds-rows__detail">${esc(row.explanation ?? "")}</span>
        <span class="jds-rows__detail">${esc(actionMeta(row, now, locale))}</span></div>
        <div class="jds-rows__actions">${actionButton(row)}</div></li>`
  );
  return section(
    "",
    "Needs you",
    { meta: String(rows.length) },
    `<ul class="jds-rows">${items.join("")}</ul>`
  );
}

/** Email catch-up. Adding a task or dismissing an email lives on Today. */
export function catchUpHtml(catchUp, now, locale, expanded) {
  const entries = Array.isArray(catchUp?.entries) ? catchUp.entries : [];
  if (entries.length === 0) return "";
  const visible = expanded ? entries : entries.slice(0, VISIBLE_LIMIT);
  const hidden = entries.length - visible.length;
  const items = visible.map((entry) => {
    const badge = entry.reason
      ? `<span class="jds-badge jds-badge--${entry.reason === "important" ? "amber" : "neutral"}">${esc(REASON_LABEL[entry.reason] ?? entry.reason)}</span>`
      : "";
    const open = typeof entry.openHref === "string" ? linkButton(entry.openHref, "Open") : "";
    return `<li><div class="jds-rows__main">
        <span class="jds-rows__title briefing-sender">${esc(entry.senderName ?? "")}${badge}</span>
        <span class="jds-rows__detail">${esc(entry.summary ?? "")}</span>
        <span class="jds-rows__detail">${esc(receivedLabel(entry.receivedAt, now, locale))}</span></div>
        <div class="jds-rows__actions">${open}${replyButton(entry.cacheMessageId)}</div></li>`;
  });
  const foot = `${hidden > 0 ? `<button type="button" class="${QUIET}" id="catchup-more">Show ${hidden} more</button>` : ""}${
    catchUp.leftOutCount > 0
      ? `<span class="jds-hint">Left out ${catchUp.leftOutCount} newsletters, receipts and notifications</span>`
      : ""
  }`;
  const count = `${entries.length} ${entries.length === 1 ? "email" : "emails"} ${sinceLabel(catchUp.since, now, locale)}`;
  return section(
    "",
    "Catch-up",
    { meta: count },
    `<ul class="jds-rows">${items.join("")}</ul>${foot ? `<div class="briefing-foot">${foot}</div>` : ""}`
  );
}

function editorial(id, title, headline, photo, paragraphs, go) {
  const safePhoto = photo ? safeHref(photo) : null;
  return section(
    id,
    title,
    { action: `<button type="button" class="${QUIET}" data-go="${go}">Open ${title}</button>` },
    `<div class="briefing-story${safePhoto ? " briefing-story--art" : ""}">
      ${safePhoto ? `<span class="jds-story-art"><img class="jds-story-art__img" src="${esc(safePhoto)}" alt="" loading="lazy" referrerpolicy="no-referrer" /></span>` : ""}
      <div class="jds-prose">${headline ? `<h3>${esc(headline)}</h3>` : ""}${paragraphs.map((p) => `<p>${p}</p>`).join("")}</div></div>`
  );
}

export function newsBlock(news) {
  if (!news) return "";
  const first = news.stories[0];
  return editorial(
    "briefing-news",
    "News",
    first?.title ?? null,
    first?.imageUrl ?? null,
    news.stories.slice(0, 2).flatMap((s) => (s.summary ? [esc(s.summary)] : [])),
    "/news"
  );
}

export function sportsBlock(sports, locale) {
  if (!sports) return "";
  const games = Array.isArray(sports.games) ? sports.games : [];
  const first = sports.stories[0];
  const tonight = tonightLine(games, locale);
  const lines = finalsLines(games).map(
    (g) =>
      `${esc(g.away)} <strong>${esc(g.awayScore)}</strong>, ${esc(g.home)} <strong>${esc(g.homeScore)}</strong> final.`
  );
  if (tonight) lines.push(`${esc(tonight.heading)}: ${esc(tonight.paragraph)}`);
  return editorial(
    "briefing-sports",
    "Sports",
    first?.title ?? games[0]?.headline ?? null,
    first?.imageUrl ?? null,
    lines,
    "/sports"
  );
}

const row = (title, detail) =>
  `<li><div class="jds-rows__main"><span class="jds-rows__title">${esc(title)}</span></div><span class="jds-hint">${esc(detail)}</span></li>`;

/** What the report was written from, one line per source. */
export function sourcesHtml(freshness, metadata) {
  const gaps = readGaps(metadata);
  const lines = (freshness?.sources ?? []).map((entry) => {
    const contribution = contributionFor(entry.source, metadata);
    const age = formatAge(entry, freshness.capturedAt);
    return row(sourceLabel(entry.source), contribution ? `${contribution}, ${age}` : age);
  });
  const missing = gaps.map((gap) =>
    row(sourceLabel(gap.source), `Not available (${String(gap.reason).replaceAll("_", " ")})`)
  );
  const all = [...lines, ...missing];
  if (all.length === 0) return "";
  return section("", "Sources", {}, `<ul class="jds-rows jds-rows--inline">${all.join("")}</ul>`);
}

export function earlierHtml(runs, selectedId, locale) {
  if (runs.length < 2) return "";
  const items = runs.map((run) => {
    const open = run.id === selectedId;
    return `<li><div class="jds-rows__main"><span class="jds-rows__title">${esc(monthDay(run.createdAt, locale))}</span><span class="jds-rows__detail">${esc(timeText(run.createdAt, locale))}</span></div>
      <div class="jds-rows__actions">${open ? `<span class="jds-hint">Open now</span>` : `<button type="button" class="${QUIET}" data-run="${esc(run.id)}" aria-label="Open the briefing from ${esc(monthDay(run.createdAt, locale))}, ${esc(timeText(run.createdAt, locale))}">Open</button>`}</div></li>`;
  });
  return section(
    "",
    "Earlier briefings",
    {},
    `<ul class="jds-rows jds-rows--inline">${items.join("")}</ul>`
  );
}

export { renderMarkdown };
