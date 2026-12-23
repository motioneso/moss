/* global window, document */
import { scoreTile } from "./board.mjs";
import { button, clear, h } from "./dom.mjs";
import { hasLiveGame } from "./gameday.mjs";
import { createImages } from "./images.mjs";
import { emptyState, sectionHead } from "./parts.mjs";
import { followedTeamIndex } from "./ranking.mjs";
import { settingsLink } from "./settings-link.mjs";
import { splitStories, storyFront, storyPool } from "./stories.mjs";
import { teamGrid } from "./teams.mjs";
import { selectScoreRows, selectTonightRows } from "./today-desk.mjs";

const LIVE_REFETCH_INTERVAL_MS = 60000;
const TEAM_CARDS_MAX = 4;
const LEAGUE_CARDS_MAX = 3;

const gameSection = (title, rows, followed, ctx) =>
  rows.length > 0
    ? h(
        "section",
        { "aria-label": title },
        sectionHead(title),
        h(
          "ul",
          { class: "sp-scores" },
          rows.map((row) => scoreTile(row.game, followed, ctx.locale))
        )
      )
    : null;

/** Builds the desk for one overview response. Returns null when there is nothing worth showing. */
export function buildDesk(data, ctx, now = new Date()) {
  const { locale } = ctx;
  const followed = followedTeamIndex(data.followedTeams ?? []);
  const leagues = (data.followedLeagueCards ?? []).slice(0, LEAGUE_CARDS_MAX);
  const teams = data.followed.slice(0, TEAM_CARDS_MAX);
  const { followedRows, elsewhereRows } = selectScoreRows(data, followed, now, locale);
  const { tonightRows, postponedRows } = selectTonightRows(data, followed, now, locale);
  const scores = [...followedRows, ...elsewhereRows];
  const tonight = [...tonightRows, ...postponedRows];
  const stories = splitStories(
    storyPool({ topStories: data.topStories, leagueNews: data.leagueNews ?? [], followed })
  );
  if (![scores, tonight, teams, leagues].some((list) => list.length > 0) && !stories.lead)
    return null;
  return h(
    "div",
    { class: "sp-page" },
    teams.length + leagues.length > 0
      ? h(
          "section",
          { "aria-label": "Your teams" },
          sectionHead("Your teams"),
          teamGrid({ teams, leagues, ctx, scoreboard: data.scoreboard })
        )
      : null,
    gameSection("Tonight", tonight, followed, ctx),
    gameSection("Latest scores", scores, followed, ctx),
    storyFront(stories, ctx)
  );
}

/** Mounts the Sports desk into `root` and refreshes it while a game is live. */
export function mountTodayDesk({ root, api, ctx }) {
  const state = { data: null, error: false };
  let timer = null;
  let gone = false;
  let lastKey = "";

  const images = createImages(api, { onFail: (img) => img.dispatchEvent(new Event("error")) });
  const retry = (variant) => button("Try again", { variant, onClick: () => load() });

  function render() {
    clear(root);
    if (!state.data) {
      root.append(
        state.error
          ? emptyState({ title: "Sports could not be loaded", action: retry("secondary") })
          : h("div", { class: "jds-load", role: "status" }, "Loading Sports")
      );
      return;
    }
    if (state.error)
      root.append(
        h(
          "p",
          { class: "jds-note jds-note--practical sp-notice", role: "status" },
          "Scores and stories are from the last update. ",
          retry("link")
        )
      );
    root.append(
      buildDesk(state.data, ctx) ??
        emptyState({
          title: "Follow your teams",
          sub: "Scores, standings and stories for the teams you pick.",
          action: settingsLink(ctx, "Choose teams")
        })
    );
    images.hydrate(root);
  }

  async function load() {
    try {
      const next = await api.overview();
      if (gone) return;
      const key = JSON.stringify(next);
      const changed = key !== lastKey || state.error;
      lastKey = key;
      state.data = next;
      state.error = false;
      if (changed) render();
    } catch {
      if (gone) return;
      state.error = true;
      render();
    }
    window.clearTimeout(timer);
    if (!gone && !document.hidden && hasLiveGame(state.data))
      timer = window.setTimeout(load, LIVE_REFETCH_INTERVAL_MS);
  }

  const onVisible = () => {
    if (!document.hidden) load();
  };
  document.addEventListener("visibilitychange", onVisible);
  render();
  load();
  return () => {
    gone = true;
    window.clearTimeout(timer);
    document.removeEventListener("visibilitychange", onVisible);
  };
}
