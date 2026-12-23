import { LEAGUE_LOGOS, SOCCER_COMPETITIONS } from "./competitions.mjs";
import { button, clear, h } from "./dom.mjs";
import { formatDate, formatTime, localDay } from "./locale.mjs";
import { crest, liveDot, sectionHead } from "./parts.mjs";
import { isFollowed } from "./ranking.mjs";

const NEAR_GAME_WINDOW_MS = 12 * 60 * 60 * 1000;
const STATE_ORDER = { live: 0, final: 1, pre: 2 };
const byLiveness = (a, b) => STATE_ORDER[a.state] - STATE_ORDER[b.state];
const startMs = (game) => new Date(game.startsAt).getTime();

/** The slate worth showing for a league: live games and games near now, or whichever side of now is closer. */
export function nearNow(games) {
  const sorted = [...games].sort(byLiveness);
  const now = Date.now();
  if (sorted.some((g) => g.state === "live")) {
    return sorted.filter(
      (g) => g.state === "live" || Math.abs(startMs(g) - now) <= NEAR_GAME_WINDOW_MS
    );
  }
  const finals = sorted.filter((g) => g.state === "final");
  const pres = sorted.filter((g) => g.state === "pre");
  if (finals.length === 0 || pres.length === 0) return sorted;
  const sincePrev = now - Math.max(...finals.map(startMs));
  const untilNext = Math.min(...pres.map(startMs)) - now;
  return sincePrev <= untilNext ? finals : pres;
}

/** Soccer reads home first, every other competition visitor first. */
export const orderGameSides = (game, soccer) =>
  soccer ? [game.home, game.away] : [game.away, game.home];

function winnerKey(game) {
  if (game.state !== "final") return null;
  const home = Number(game.home.score);
  const away = Number(game.away.score);
  if (!Number.isFinite(home) || !Number.isFinite(away) || home === away) return null;
  return home > away ? game.home.teamKey : game.away.teamKey;
}

/** "7:00 PM" today, "Fri 7:00 PM" otherwise. */
export function gameStatus(game, locale, now = new Date()) {
  if (game.state !== "pre" || /postpon|ppd|cancel/i.test(game.statusDetail ?? ""))
    return game.statusDetail;
  const time = formatTime(game.startsAt, locale);
  return localDay(game.startsAt, locale) === localDay(now, locale)
    ? time
    : `${formatDate(game.startsAt, locale, { weekday: "short" })} ${time}`;
}

/** One game: its status, then a line for each side. */
export function scoreTile(game, followed, locale) {
  const winner = winnerKey(game);
  const pre = game.state === "pre";
  const sides = orderGameSides(game, SOCCER_COMPETITIONS.has(game.competitionKey));
  return h(
    "li",
    { class: "jds-scoretile" },
    h(
      "p",
      {
        class: `jds-scoretile__status${game.state === "live" ? " jds-scoretile__status--live" : ""}`
      },
      game.state === "live" ? liveDot() : null,
      gameStatus(game, locale)
    ),
    sides.map((side) =>
      h(
        "div",
        {
          class: [
            "jds-scoretile__side",
            winner !== null && winner !== side.teamKey ? "jds-scoretile__side--lost" : null
          ]
            .filter(Boolean)
            .join(" ")
        },
        crest({ name: side.name, crestUrl: side.crestUrl }),
        h(
          "span",
          {
            class: isFollowed(followed, game.competitionKey, side.sourceTeamId)
              ? "jds-scoretile__team jds-scoretile__team--mine"
              : "jds-scoretile__team",
            title: side.name
          },
          side.shortName
        ),
        h(
          "span",
          { class: pre ? "jds-scoretile__record" : "jds-scoretile__score" },
          pre ? (side.record ?? "") : String(side.score ?? "–")
        )
      )
    )
  );
}

const SCORES_CAP = 9;

/** Followed games first. The rest keep their order. */
export const followedGamesFirst = (games, followed) => {
  const mine = (game) =>
    [game.home, game.away].some((side) =>
      isFollowed(followed, game.competitionKey, side.sourceTeamId)
    );
  return [...games.filter(mine), ...games.filter((game) => !mine(game))];
};

/** Scores for each league, as tiles that wrap down the page. */
export function scoresSection(groups, followed, ctx, onPaint = () => {}) {
  const leagues = groups.filter((group) => group.games.length > 0);
  if (leagues.length === 0) return null;
  return h(
    "section",
    { "aria-label": "Scores" },
    sectionHead("Scores"),
    leagues.map((group) => leagueScores(group, followed, ctx, onPaint))
  );
}

function leagueScores(group, followed, ctx, onPaint) {
  const games = followedGamesFirst(nearNow(group.games), followed);
  const list = h("ul", { class: "sp-scores", "aria-label": `${group.competitionLabel} scores` });
  const foot = h("div", { class: "sp-foot" });
  let all = games.length <= SCORES_CAP + 1;
  const paint = () => {
    clear(list).append(
      ...(all ? games : games.slice(0, SCORES_CAP)).map((game) =>
        scoreTile(game, followed, ctx.locale)
      )
    );
    clear(foot);
    if (!all)
      foot.append(
        button(`Show all ${games.length}`, {
          variant: "secondary",
          size: "sm",
          "aria-label": `Show all ${games.length} ${group.competitionLabel} games`,
          onClick: () => {
            all = true;
            paint();
            onPaint();
          }
        })
      );
  };
  paint();
  return h(
    "div",
    { class: "sp-league" },
    h(
      "h3",
      { class: "jds-leaguename" },
      crest({
        name: group.competitionLabel,
        crestUrl: LEAGUE_LOGOS[group.competitionKey],
        size: "xs"
      }),
      group.competitionLabel
    ),
    list,
    foot
  );
}
