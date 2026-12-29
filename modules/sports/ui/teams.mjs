import { TOURNAMENT_COMPETITIONS } from "./competitions.mjs";
import { h } from "./dom.mjs";
import { formatDate, formatTime, localDay } from "./locale.mjs";
import { crest, formPips, liveDot } from "./parts.mjs";
import { storyLink, storyMeta } from "./story-parts.mjs";

const resultWord = (label) => (label === "W" ? "Won" : label === "L" ? "Lost" : "Drew");

/** A standing line is hidden when it is nonsense, belongs to a knockout bracket, or is last season's. */
function standingIsSane(card) {
  if (!card.standing) return false;
  if (TOURNAMENT_COMPETITIONS.has(card.competitionKey)) return false;
  if (/·\s*(0 pts|0-0)$/.test(card.standing)) return false;
  return !card.standing.startsWith("#0") && !/·\s*-\d/.test(card.standing);
}

const IN_SEASON_WINDOW_MS = 10 * 24 * 60 * 60 * 1000;

function inSeason(card, now) {
  if (card.status === "live" || card.status === "today") return true;
  const last = card.lastMatchAt ? new Date(card.lastMatchAt).getTime() : null;
  if (last !== null && now - last <= IN_SEASON_WINDOW_MS) return true;
  const next = card.nextMatch ? new Date(card.nextMatch.startsAt).getTime() : null;
  return next !== null && next - now <= IN_SEASON_WINDOW_MS;
}

const tickerPriority = (card, now) => (card.status === "live" ? 0 : inSeason(card, now) ? 1 : 2);
const newsRecency = (card) =>
  card.stories[0] ? new Date(card.stories[0].publishedAt).getTime() : Number.NEGATIVE_INFINITY;

/** Live first, then teams whose season is in motion, then the rest. Fresher news wins within a tier. */
export function orderFollowedCards(cards, now) {
  return [...cards].sort(
    (a, b) => tickerPriority(a, now) - tickerPriority(b, now) || newsRecency(b) - newsRecency(a)
  );
}

function daysUntilLocal(startsAt, locale, now) {
  const keyToUTC = (key) => {
    const [y, m, d] = key.split("-").map(Number);
    return Date.UTC(y ?? 1970, (m ?? 1) - 1, d ?? 1);
  };
  return Math.round(
    (keyToUTC(localDay(startsAt, locale)) - keyToUTC(localDay(now, locale))) / 86_400_000
  );
}

export function nextMatchParts(next, locale, now = new Date()) {
  const at = next.startsAt;
  const time = formatTime(at, locale);
  const days = daysUntilLocal(at, locale, now);
  const date =
    days < 7
      ? formatDate(at, locale, { weekday: "short" })
      : formatDate(at, locale, { month: "short", day: "numeric" });
  return {
    opponent: `${next.homeAway === "home" ? "vs" : "at"} ${next.opponentName}`,
    when: `${date} ${time}`
  };
}

/** True when the fixture starts on the viewer's local calendar day. */
export function nextMatchIsToday(next, locale, now = new Date()) {
  return localDay(next.startsAt, locale) === localDay(now, locale);
}

const teamGame = (card, scoreboard) => {
  const mine = (game) =>
    game.competitionKey === card.competitionKey &&
    (game.home.teamKey === card.teamKey || game.away.teamKey === card.teamKey);
  return (scoreboard ?? []).flatMap((group) => group.games).filter(mine);
};

/** The next game from the card, or from the scoreboard when the card has none. */
export function nextGameOf(card, scoreboard, now = Date.now()) {
  if (card.nextMatch) return card.nextMatch;
  const next = teamGame(card, scoreboard)
    .filter((game) => game.state === "pre" && new Date(game.startsAt).getTime() > now)
    .sort((a, b) => new Date(a.startsAt) - new Date(b.startsAt))[0];
  if (!next) return null;
  const home = next.home.teamKey === card.teamKey;
  const opponent = home ? next.away : next.home;
  return {
    homeAway: home ? "home" : "away",
    opponentName: opponent.name,
    opponentCrestUrl: opponent.crestUrl,
    startsAt: next.startsAt
  };
}

/** The last result as one line, such as "Won 28–7 vs Miami Dolphins". */
export function lastResultOf(card) {
  if (card.resultMatch) {
    const match = card.resultMatch;
    const place = match.homeAway === "home" ? "vs" : "at";
    return `${resultWord(match.resultLabel)} ${match.homeScore}–${match.awayScore} ${place} ${match.opponentName}`;
  }
  const last = card.formDetail?.at(-1);
  if (!last) return null;
  return `${resultWord(last.result)} ${last.score} ${last.homeAway === "home" ? "vs" : "at"} ${last.opponentName}`;
}

const fact = (label, value, live = false) =>
  value
    ? h(
        "div",
        { class: `jds-teamcard__fact${live ? " jds-teamcard__fact--live" : ""}` },
        h("dt", {}, live ? liveDot() : null, label),
        h("dd", {}, value)
      )
    : null;

const storyLine = (story, locale) =>
  story
    ? h(
        "div",
        { class: "jds-teamcard__story" },
        h("p", { class: "jds-story-meta__text" }, storyMeta(story, locale)),
        h("p", { class: "jds-story-line__title" }, storyLink(story))
      )
    : null;

function cardHead({ name, crestUrl, detail }) {
  return h(
    "header",
    { class: "jds-teamcard__head" },
    crest({ name, crestUrl, size: "lg" }),
    h(
      "div",
      { class: "jds-teamcard__ident" },
      h("h3", { class: "jds-teamcard__name" }, name),
      detail ? h("p", { class: "jds-teamcard__detail" }, detail) : null
    )
  );
}

/** A followed team: how it stands, its last and next game, and its newest story. */
export function teamCard(card, ctx, scoreboard, story = card.stories[0]) {
  const next = nextGameOf(card, scoreboard);
  const parts = next ? nextMatchParts(next, ctx.locale) : null;
  const when =
    next && nextMatchIsToday(next, ctx.locale)
      ? `Today ${formatTime(next.startsAt, ctx.locale)}`
      : parts?.when;
  const live = card.status === "live";
  return h(
    "article",
    { class: "jds-teamcard" },
    cardHead({
      name: card.name,
      crestUrl: card.crestUrl,
      detail: standingIsSane(card) ? card.standing : card.competitionLabel
    }),
    h(
      "dl",
      { class: "jds-teamcard__facts" },
      live
        ? fact("Live", [card.primary, card.liveStatusText].filter(Boolean).join(" · "), true)
        : null,
      live ? null : fact("Last", lastResultOf(card)),
      live || !parts
        ? null
        : fact("Next", `${parts.opponent}, ${when.replaceAll(/\s/g, "\u00a0")}`),
      fact("Form", formPips(card.form, card.formDetail, ctx.locale))
    ),
    storyLine(story, ctx.locale)
  );
}

/** A followed league: its latest results and newest story. */
export function leagueCard(card, ctx, story = card.stories[0]) {
  return h(
    "article",
    { class: "jds-teamcard" },
    cardHead({
      name: card.competitionLabel,
      crestUrl: card.logoUrl,
      detail: card.kind === "tournament" ? "Tournament" : "League"
    }),
    card.results.length > 0
      ? h(
          "ul",
          { class: "jds-teamcard__facts", "aria-label": "Latest results" },
          card.results.slice(0, 2).map((result) =>
            h(
              "li",
              {
                class: `jds-teamcard__fact${result.state === "live" ? " jds-teamcard__fact--live" : ""}`
              },
              h("span", {}, result.state === "live" ? liveDot() : null, result.detail),
              h("span", {}, result.line)
            )
          )
        )
      : null,
    storyLine(story, ctx.locale)
  );
}

/** Followed teams in order, then followed leagues. Each card gets a story no other card shows. */
export function teamGrid({ teams, leagues = [], ctx, scoreboard }) {
  const used = new Set();
  const pick = (card) => {
    const story = card.stories.find((s) => !used.has(s.url)) ?? null;
    if (story) used.add(story.url);
    return story;
  };
  return h(
    "div",
    { class: "sp-teams" },
    orderFollowedCards(teams, Date.now()).map((card) =>
      teamCard(card, ctx, scoreboard, pick(card))
    ),
    leagues.map((card) => leagueCard(card, ctx, pick(card)))
  );
}
