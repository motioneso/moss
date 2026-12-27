import { SOCCER_COMPETITIONS } from "./competitions.mjs";
import { button, clear, h } from "./dom.mjs";
import { orderGameSides } from "./board.mjs";
import { formatTime } from "./locale.mjs";
import { crest, liveDot } from "./parts.mjs";
import { teamBarColor } from "./team-colors.mjs";

const GAMEDAY_HERO_LEAD_MS = 15 * 60 * 1000;

const stillInWindow = (game) =>
  game.state === "live" ||
  (game.state === "pre" && new Date(game.startsAt).getTime() - Date.now() <= GAMEDAY_HERO_LEAD_MS);

/** Followed games worth the score bar: live now, or within 15 minutes of the start. */
export function gamesOnNow(data) {
  return data.hero.mode === "gameday"
    ? data.hero.games.filter((entry) => stillInWindow(entry.game))
    : [];
}

export function hasLiveGame(data) {
  if (!data) return false;
  if (data.hero.mode === "gameday" && data.hero.games.some((e) => e.game.state === "live"))
    return true;
  if (data.followed.some((card) => card.status === "live")) return true;
  return data.scoreboard.some((group) => group.games.some((game) => game.state === "live"));
}

const sidesOf = (game) => orderGameSides(game, SOCCER_COMPETITIONS.has(game.competitionKey));

function scoreBarSide(side, competitionKey, end) {
  const color = teamBarColor(competitionKey, side.teamKey);
  return h(
    "div",
    {
      role: "group",
      "aria-label": `${side.name} ${side.score ?? ""}`.trim(),
      class: `jds-scorebar__side${end ? " jds-scorebar__side--end" : ""}`,
      style: color ? { "--team-ground": color.bg, "--team-ink": color.fg } : undefined
    },
    crest({ name: side.name, shortName: side.shortName, crestUrl: side.crestUrl, size: "xl" }),
    h("span", { class: "jds-scorebar__team" }, side.shortName),
    h("span", { class: "jds-scorebar__score" }, String(side.score ?? ""))
  );
}

function scoreBar({ game, competitionLabel }, ctx) {
  const [first, second] = sidesOf(game);
  const live = game.state === "live";
  return h(
    "div",
    {
      class: "jds-scorebar",
      "aria-live": live ? "polite" : null,
      "aria-atomic": live ? "true" : null
    },
    scoreBarSide(first, game.competitionKey, false),
    h(
      "div",
      { class: "jds-scorebar__mid" },
      h(
        "span",
        { class: "jds-scorebar__clock" },
        live ? liveDot() : null,
        game.state === "pre" ? formatTime(game.startsAt, ctx.locale) : game.statusDetail
      ),
      h("span", { class: "jds-scorebar__league" }, competitionLabel)
    ),
    scoreBarSide(second, game.competitionKey, true)
  );
}

const gameName = (game) => {
  const [first, second] = sidesOf(game);
  const score = game.state === "pre" ? "" : ` ${first.score ?? 0}–${second.score ?? 0}`;
  return `${first.shortName} ${SOCCER_COMPETITIONS.has(game.competitionKey) ? "v" : "at"} ${second.shortName}${score}`;
};

/** The followed games that are on now. With several, buttons switch between them. */
export function gamedayHero({ games, activeId, onActive, ctx, onPaint = () => {} }) {
  let active = games.find((entry) => entry.game.id === activeId) ?? games[0];
  const picks = h("div", { class: "sp-chips", role: "group", "aria-label": "Today's games" });
  const stage = h("div", {});
  const paint = () => {
    clear(stage).append(scoreBar(active, ctx));
    clear(picks).append(
      ...games.map((entry) =>
        button([entry.game.state === "live" ? liveDot() : null, gameName(entry.game)], {
          variant: "chip",
          class: entry === active ? "jds-btn--active" : null,
          "aria-pressed": String(entry === active),
          onClick: () => {
            active = entry;
            onActive?.(entry.game);
            paint();
            onPaint();
          }
        })
      )
    );
  };
  paint();
  return h(
    "section",
    { class: "sp-gameday", "aria-label": "Games on now" },
    stage,
    games.length > 1 ? picks : null
  );
}
