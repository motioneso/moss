/* global window, document */
import { readOverview } from "./api.mjs";
import { scoresSection } from "./board.mjs";
import { button, clear, h } from "./dom.mjs";
import { gamedayHero, gamesOnNow, hasLiveGame } from "./gameday.mjs";
import { createImages } from "./images.mjs";
import { emptyState, sectionHead } from "./parts.mjs";
import { followedTeamIndex } from "./ranking.mjs";
import { settingsLink } from "./settings-link.mjs";
import { standingsRail } from "./standings.mjs";
import { moreStories, splitStories, storyFront, storyPool } from "./stories.mjs";
import { teamGrid } from "./teams.mjs";

const LIVE_REFETCH_INTERVAL_MS = 60000;

/** Mounts the Sports page into `root` and keeps it fresh. Returns a function that stops it. */
export function mountSportsPage({ root, api, ctx }) {
  const state = { data: null, error: false, activeGameId: null };
  let timer = null;
  let disposers = [];
  let lastKey = "";
  let gone = false;

  const cleanUp = () => {
    for (const fn of disposers) fn();
    disposers = [];
  };

  async function load() {
    try {
      const next = await readOverview(api);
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
    schedule();
  }

  function schedule() {
    window.clearTimeout(timer);
    timer = null;
    if (gone || document.hidden || !hasLiveGame(state.data)) return;
    timer = window.setTimeout(load, LIVE_REFETCH_INTERVAL_MS);
  }

  const onVisible = () => {
    if (!document.hidden) load();
  };
  document.addEventListener("visibilitychange", onVisible);

  const retry = (variant) => button("Try again", { variant, onClick: () => load() });
  const notice = (text, action) =>
    h(
      "p",
      { class: "jds-note jds-note--practical", role: "status" },
      text,
      action ? [" ", action] : null
    );

  function render() {
    cleanUp();
    const page = h("div", { class: "sp-page" });
    clear(root).append(page);
    const add = (...parts) => page.append(...parts.filter(Boolean));
    const data = state.data;

    if (!data) {
      add(
        state.error
          ? emptyState({ title: "Sports could not be loaded", action: retry("secondary") })
          : h("div", { class: "jds-load", role: "status" }, "Loading Sports")
      );
      return;
    }

    const followed = followedTeamIndex(data.followedTeams ?? []);
    const hasFollows = data.followed.length > 0 || data.followedLeagues.length > 0;
    const stories = splitStories(
      storyPool({ topStories: data.topStories, leagueNews: data.leagueNews, followed })
    );
    const games = gamesOnNow(data);

    if (state.error) add(notice("Scores and stories are from the last update.", retry("link")));
    else if (data.degraded) add(notice("Some scores and stories are missing right now."));
    add(ambiguousTeams(data.ambiguousFollows ?? []));
    if (!hasFollows)
      add(
        emptyState({
          title: "Follow your teams",
          sub: "Scores, standings and stories for the teams you pick.",
          action: settingsLink(ctx, "Choose teams"),
          page: true
        })
      );
    if (games.length > 0)
      add(
        gamedayHero({
          games,
          activeId: state.activeGameId,
          ctx,
          onActive: (game) => (state.activeGameId = game.id),
          onPaint: showPictures
        })
      );
    if (data.followed.length > 0)
      add(
        h(
          "section",
          { "aria-label": "Your teams" },
          sectionHead("Your teams"),
          teamGrid({ teams: data.followed, ctx, scoreboard: data.scoreboard })
        )
      );
    add(storyFront(stories, ctx));

    const scores = scoresSection(data.scoreboard, followed, ctx, showPictures);
    const standings =
      hasFollows || data.standings.length > 0
        ? standingsRail({
            groups: data.standings,
            followed,
            activeKeys: data.activeCompetitionKeys,
            api,
            ctx
          })
        : null;
    if (standings) disposers.push(() => standings.dispose());
    if (scores || standings)
      add(
        h(
          "div",
          { class: scores && standings ? "sp-split" : "sp-split sp-split--single" },
          scores,
          standings
        )
      );
    add(moreStories(stories.rest, ctx, showPictures, storyChoice));
    showPictures();
  }

  const storyChoice = {};
  const images = createImages(api, { onFail: (img) => img.dispatchEvent(new Event("error")) });
  const showPictures = () => images.hydrate(root);

  /** Saved teams that match more than one real team. Each one waits for a choice. */
  function ambiguousTeams(follows) {
    if (follows.length === 0) return null;
    return h(
      "section",
      { "aria-label": "Teams to confirm" },
      sectionHead("Which team did you mean?"),
      follows.map(ambiguousChoice)
    );
  }

  function ambiguousChoice(follow) {
    const savedName = follow.savedTeamKey.toUpperCase();
    const loaded = follow.teamListLoaded && follow.candidates.length > 0;
    const choices = h("div", { class: "sp-choice__teams" });
    const failed = h("p", { class: "jds-hint jds-hint--error", role: "alert" });
    failed.hidden = true;
    const paint = (saving = null) =>
      clear(choices).append(
        ...follow.candidates.map((candidate) =>
          button(candidate.name, {
            variant: "secondary",
            size: "sm",
            disabled: saving !== null,
            "aria-busy": saving === candidate.sourceTeamId ? "true" : null,
            onClick: async () => {
              paint(candidate.sourceTeamId);
              failed.hidden = true;
              try {
                await api.resolveFollowTeam(follow.followId, candidate.sourceTeamId);
                await load();
              } catch {
                failed.textContent = "That choice wasn't saved. Try again.";
                failed.hidden = false;
                paint();
              }
            }
          })
        )
      );
    if (loaded) paint();
    return h(
      "div",
      { class: "sp-choice" },
      h("span", { class: "sp-choice__name" }, `Saved as ${savedName}`),
      loaded ? choices : h("span", { class: "jds-hint" }, "The team list could not be loaded"),
      failed
    );
  }

  render();
  load();
  return () => {
    gone = true;
    window.clearTimeout(timer);
    document.removeEventListener("visibilitychange", onVisible);
    cleanUp();
  };
}
