// Pure helpers and markup for the News screen and the Today widget. No DOM access here, so
// every function can run under node:test.

export const TOP_CAP = 5;
const CARDS_CAP = 6;
const BRIEFS_CAP = 12;
const SOURCE_ITEMS_CAP = 5;
export const WIDGET_CAP = 4;
export const SETTINGS_PATH = "/settings/news";

export function esc(value) {
  return String(value ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

const safeUrl = (url) => (/^https?:\/\//i.test(String(url ?? "")) ? String(url) : "#");

/* ------------------------------------------------------------- Story ordering */

export function featureEligible(headline) {
  return Boolean(headline.imageUrl) && (headline.summary ?? "").length > 0;
}

// Round-robin over the source groups so one source cannot own the top of the page.
export function interleaveGroups(groups) {
  const out = [];
  const deepest = groups.reduce((max, group) => Math.max(max, group.headlines.length), 0);
  for (let i = 0; i < deepest; i += 1) {
    for (const group of groups) {
      if (group.headlines[i]) out.push(group.headlines[i]);
    }
  }
  return out;
}

// A topic chip carries a key ("us") while a story carries labels ("U.S."), so a filter
// matches either one, ignoring case.
export function matchesTopic(headline, filter, labelFor = (key) => key) {
  if (filter === null || filter === undefined) return true;
  const wanted = new Set([filter, labelFor(filter)].map((value) => String(value).toLowerCase()));
  const candidates = [...(headline.topicLabels ?? []), headline.topicKey, headline.topicLabel];
  return candidates.some((value) => value != null && wanted.has(String(value).toLowerCase()));
}

// Every story appears once. The lead is the first top story with a picture, pictured stories
// become cards, and the rest run as short lists.
export function composePage({ topStories, ranked, groups }) {
  const top = topStories.slice(0, TOP_CAP);
  const lead = top.find(featureEligible) ?? top.find((h) => h.imageUrl) ?? top[0] ?? null;
  const shown = new Set(top.map((headline) => headline.id));
  const rest = ranked.filter((headline) => !shown.has(headline.id));
  const cards = rest.filter((headline) => headline.imageUrl).slice(0, CARDS_CAP);
  for (const headline of cards) shown.add(headline.id);
  const briefs = rest.filter((headline) => !shown.has(headline.id)).slice(0, BRIEFS_CAP);
  for (const headline of briefs) shown.add(headline.id);
  const sources = groups
    .map((group) => ({
      ...group,
      headlines: group.headlines.filter((h) => !shown.has(h.id)).slice(0, SOURCE_ITEMS_CAP)
    }))
    .filter((group) => group.headlines.length > 0);
  const left = sources.reduce((sum, group) => sum + group.headlines.length, 0);
  return {
    lead,
    top: top.filter((headline) => headline !== lead),
    cards,
    briefs,
    // One or two leftovers do not fill a section.
    sources: lead && left < 3 ? [] : sources
  };
}

// Drops dismissed stories everywhere and tops the lead stories back up from the ranked list.
export function withoutStories(data, dismissed) {
  if (dismissed.size === 0) return data;
  const keep = (headline) => !dismissed.has(headline.id);
  const topStories = data.topStories.filter(keep);
  const rankedStories = data.rankedStories?.filter(keep);
  if (topStories.length < TOP_CAP && rankedStories) {
    const present = new Set(topStories.map((headline) => headline.id));
    for (const candidate of rankedStories) {
      if (topStories.length >= TOP_CAP) break;
      if (present.has(candidate.id)) continue;
      topStories.push(candidate);
      present.add(candidate.id);
    }
  }
  return {
    ...data,
    topStories,
    rankedStories,
    sourceGroups: data.sourceGroups
      .map((group) => ({ ...group, headlines: group.headlines.filter(keep) }))
      .filter((group) => group.headlines.length > 0)
  };
}

export function kicker(headline) {
  const topics = headline.topicLabels?.length
    ? headline.topicLabels
    : headline.topicLabel
      ? [headline.topicLabel]
      : [];
  return topics.length > 0
    ? `${headline.sourceLabel} · ${topics.join(" · ")}`
    : headline.sourceLabel;
}

// "12m ago", "3h ago", "2d ago". Empty when the source gave no usable time.
export function ago(publishedAt, now = Date.now()) {
  const minutes = Math.floor((now - Date.parse(publishedAt ?? "")) / 60_000);
  if (!Number.isFinite(minutes)) return "";
  if (minutes < 1) return "Just now";
  if (minutes < 60) return `${minutes}m ago`;
  if (minutes < 1440) return `${Math.floor(minutes / 60)}h ago`;
  return `${Math.floor(minutes / 1440)}d ago`;
}

/* ----------------------------------------------------------------- Pieces */

const svg = (inner, size = 16) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${inner}</svg>`;

export const ICONS = {
  more: svg(
    '<circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/>',
    15
  ),
  up: svg(
    '<path d="M7 10v12"/><path d="M15 5.88 14 10h5.83a2 2 0 0 1 1.92 2.56l-2.33 8A2 2 0 0 1 17.5 22H4a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2h2.76a2 2 0 0 0 1.79-1.11L12 2a3.13 3.13 0 0 1 3 3.88Z"/>',
    13
  ),
  down: svg(
    '<path d="M17 14V2"/><path d="M9 18.12 10 14H4.17a2 2 0 0 1-1.92-2.56l2.33-8A2 2 0 0 1 6.5 2H20a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-2.76a2 2 0 0 0-1.79 1.11L12 22a3.13 3.13 0 0 1-3-3.88Z"/>',
    13
  ),
  paper: svg(
    '<path d="M4 22h16a2 2 0 0 0 2-2V4a2 2 0 0 0-2-2H8a2 2 0 0 0-2 2v16a2 2 0 0 1-2 2Zm0 0a2 2 0 0 1-2-2v-9c0-1.1.9-2 2-2h2"/><path d="M18 14h-8"/><path d="M15 18h-5"/><path d="M10 6h8v4h-8V6Z"/>',
    28
  )
};

// External links carry data-ext so the screen can hand them to the host to open.
const extLink = (headline, className, inner, extra = "") =>
  `<a class="${className}" href="${esc(safeUrl(headline.url))}" data-ext="1" rel="noreferrer"${extra}>${inner}</a>`;

// Pictures load through the host, so every img starts empty and the screen fills it in. The
// headline beside the picture carries the link, so the picture link stays out of the tab order.
const art = (headline, className) =>
  headline.imageUrl
    ? extLink(
        headline,
        `jds-story-art ${className}`,
        `<img class="jds-story-art__img" data-img="${esc(headline.imageUrl)}" alt="">`,
        ' tabindex="-1" aria-hidden="true"'
      )
    : "";

const meta = (headline, feedbackHtml, label = kicker(headline)) => {
  const parts = [label, ago(headline.publishedAt)].filter(Boolean);
  return `<div class="jds-story-meta"><span class="jds-story-meta__text">${esc(parts.join(" · "))}</span>${feedbackHtml(headline)}</div>`;
};

const titleLink = (headline) => extLink(headline, "jds-story-title", esc(headline.title));

export function emptyState({ title, sub, actions, page = true }) {
  return (
    `<div class="jds-empty${page ? " jds-empty--page" : ""}">` +
    `<div class="jds-empty__title">${title}</div>` +
    (sub ? `<div class="jds-empty__sub">${esc(sub)}</div>` : "") +
    (actions ? `<div class="jds-empty__actions">${actions}</div>` : "") +
    `</div>`
  );
}

export function note(text, { variant = "practical", role = "status", id = "" } = {}) {
  return `<div class="jds-note jds-note--${variant}"><span role="${role}"${id}>${esc(text)}</span></div>`;
}

/* ----------------------------------------------------------------- Topics */

export function topicBar({ activeTopics, filter, labelFor }) {
  if (activeTopics.length === 0) return "";
  const chip = (key, label, active) =>
    `<button type="button" class="jds-btn jds-btn--chip jds-btn--sm${active ? " jds-btn--active" : ""}" data-filter="${esc(key ?? "")}" aria-pressed="${active}">${esc(label)}</button>`;
  return `<nav class="nw-topics" aria-label="Filter by topic">${chip(null, "All", filter === null)}${activeTopics
    .map((key) => chip(key, labelFor(key), filter === key))
    .join("")}</nav>`;
}

/* ---------------------------------------------------------------- Sections */

export function front({ lead, top }, feedbackHtml) {
  if (!lead) return "";
  const item = (headline) =>
    `<li class="jds-story-top__item nw-story"><div class="jds-story-top__text">${meta(headline, feedbackHtml)}` +
    `<h3 class="jds-story-top__title">${titleLink(headline)}</h3>` +
    (headline.summary ? `<p class="jds-story-top__summary">${esc(headline.summary)}</p>` : "") +
    `</div>${art(headline, "jds-story-top__art")}</li>`;
  return (
    `<section class="jds-story-front${top.length === 0 ? " jds-story-front--single" : ""}" aria-label="Top stories">` +
    `<article class="jds-story-lead nw-story">${art(lead, "jds-story-lead__art")}${meta(lead, feedbackHtml)}` +
    `<h2 class="jds-story-lead__title">${titleLink(lead)}</h2>` +
    (lead.summary ? `<p class="jds-story-lead__summary">${esc(lead.summary)}</p>` : "") +
    `</article>` +
    (top.length > 0 ? `<ul class="jds-story-top">${top.map(item).join("")}</ul>` : "") +
    `</section>`
  );
}

const section = (title, body) =>
  `<section class="jds-story-section"><div class="jds-section-head"><h2 class="jds-section-head__title">${esc(title)}</h2></div>${body}</section>`;

export function cards(list, feedbackHtml) {
  if (list.length === 0) return "";
  const card = (headline) =>
    `<article class="jds-story-card nw-story">${art(headline, "jds-story-card__art")}${meta(headline, feedbackHtml)}` +
    `<h3 class="jds-story-card__title">${titleLink(headline)}</h3>` +
    (headline.summary ? `<p class="jds-story-card__summary">${esc(headline.summary)}</p>` : "") +
    `</article>`;
  return section("More stories", `<div class="jds-story-cards">${list.map(card).join("")}</div>`);
}

const lines = (list, feedbackHtml, labelOf) =>
  `<ul class="jds-story-lines">${list
    .map(
      (headline) =>
        `<li class="jds-story-line nw-story">${meta(headline, feedbackHtml, labelOf(headline))}<h3 class="jds-story-line__title">${titleLink(headline)}</h3></li>`
    )
    .join("")}</ul>`;

export function briefs(list, feedbackHtml) {
  if (list.length === 0) return "";
  return section(
    "In brief",
    `<div class="jds-story-shorts">${lines(list, feedbackHtml, kicker)}</div>`
  );
}

export function sourceLists(groups, feedbackHtml) {
  if (groups.length === 0) return "";
  const topics = (headline) =>
    (headline.topicLabels?.length ? headline.topicLabels : [headline.topicLabel])
      .filter(Boolean)
      .join(" · ");
  return section(
    "From your sources",
    `<div class="jds-story-sources">${groups
      .map(
        (group) =>
          `<div class="jds-story-source"><a class="jds-story-source__name" href="${esc(safeUrl(group.homepageUrl))}" data-ext="1" rel="noreferrer">${esc(group.sourceLabel)}</a>` +
          `${lines(group.headlines, feedbackHtml, topics)}</div>`
      )
      .join("")}</div>`
  );
}

/* ------------------------------------------------------------ Page states */

export function loadingLine() {
  return `<div class="jds-load" role="status">Loading news</div>`;
}

const RETRY = `<button type="button" class="jds-btn jds-btn--secondary" data-retry="1">Try again</button>`;

export function failureState() {
  return emptyState({ title: "<h2>News could not be loaded</h2>", actions: RETRY, page: false });
}

export const staleLine = () =>
  `<p class="jds-hint nw-notice" role="status">News could not be refreshed. <button type="button" class="jds-btn jds-btn--link" data-retry="1">Try again</button></p>`;

export const degradedLine = () =>
  `<p class="jds-hint nw-notice" role="status">Some sources did not respond.</p>`;

/* No story has been stored yet, though sources are on. */
export const awaitingFirstFetch = (data) =>
  data.degraded && data.enabledSources.length > 0 && data.sourceGroups.length === 0;

export function emptyPage({ data, filter, labelFor }) {
  if (filter !== null) {
    return emptyState({
      title: `<h2>No stories for ${esc(labelFor(filter))}</h2>`,
      sub: data.degraded ? "Some sources did not respond." : "",
      actions: `<button type="button" class="jds-btn jds-btn--secondary" data-filter="">Show all stories</button>`
    });
  }
  const choose = `<a class="jds-btn jds-btn--secondary" href="${SETTINGS_PATH}" data-nav="${SETTINGS_PATH}">Choose sources</a>`;
  if (data.enabledSources.length === 0) {
    return emptyState({
      title: "<h2>No sources yet</h2>",
      sub: "Pick the publications you read.",
      actions: choose
    });
  }
  return emptyState({
    title: data.degraded ? "<h2>Your sources did not respond</h2>" : "<h2>No stories yet</h2>",
    actions: RETRY
  });
}

/* Everything the page shows for one loaded overview. */
export function pageHtml({ data, filter, labelFor, feedbackHtml, receipt, failed }) {
  const matches = (headline) => matchesTopic(headline, filter, labelFor);
  const topStories = data.topStories.filter(matches);
  const groups = data.sourceGroups
    .map((group) => ({ ...group, headlines: group.headlines.filter(matches) }))
    .filter((group) => group.headlines.length > 0);
  const ranked = (data.rankedStories ?? interleaveGroups(groups)).filter(matches);
  const plan = composePage({
    topStories: topStories.length > 0 ? topStories : ranked,
    ranked,
    groups
  });
  return (
    topicBar({ activeTopics: data.activeTopics, filter, labelFor }) +
    receipt +
    (failed ? staleLine() : "") +
    (plan.lead || plan.sources.length > 0
      ? (data.degraded ? degradedLine() : "") +
        front(plan, feedbackHtml) +
        cards(plan.cards, feedbackHtml) +
        briefs(plan.briefs, feedbackHtml) +
        sourceLists(plan.sources, feedbackHtml)
      : emptyPage({ data, filter, labelFor }))
  );
}

/* ------------------------------------------------------------ Today widget */

// The lead story with a picture (or drawn art when there is none) beside three headlines.
export function widgetHtml(data, feedbackHtml, leadArt) {
  const stories = data.topStories.slice(0, WIDGET_CAP);
  const lead = stories[0];
  if (!lead) return "";
  const rest = stories.slice(1);
  const picture = lead.imageUrl
    ? `<img class="jds-story-art__img" data-img="${esc(lead.imageUrl)}" data-art="1" alt="">`
    : leadArt({
        topic: lead.topicLabel ?? lead.topicKey ?? "",
        headline: lead.title,
        publisher: lead.sourceLabel
      });
  const item = (headline) =>
    `<li class="jds-story-top__item nw-story"><div class="jds-story-top__text">${meta(headline, feedbackHtml)}` +
    `<h4 class="jds-story-top__title">${titleLink(headline)}</h4>` +
    (headline.summary ? `<p class="jds-story-top__summary">${esc(headline.summary)}</p>` : "") +
    `</div></li>`;
  return (
    `<section class="nw-desk" aria-label="News desk">` +
    `<div class="jds-section-head jds-section-head--rule"><span class="jds-section-head__number">02</span>` +
    `<h2 class="jds-section-head__title">The wider world</h2><span class="jds-section-head__meta">News desk</span></div>` +
    `<div class="jds-story-front${rest.length === 0 ? " jds-story-front--single" : ""}"><article class="jds-story-lead nw-story">` +
    extLink(
      lead,
      "jds-story-art jds-story-lead__art",
      picture,
      ' tabindex="-1" aria-hidden="true"'
    ) +
    `${meta(lead, feedbackHtml)}<h3 class="jds-story-lead__title">${titleLink(lead)}</h3>` +
    (lead.summary ? `<p class="jds-story-lead__summary">${esc(lead.summary)}</p>` : "") +
    `</article>${rest.length > 0 ? `<ul class="jds-story-top">${rest.map(item).join("")}</ul>` : ""}</div></section>`
  );
}
