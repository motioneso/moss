import { button, clear, h } from "./dom.mjs";
import { sectionHead } from "./parts.mjs";
import { rankStories, storyKey } from "./ranking.mjs";
import { storyArt, storyLink, storyMeta } from "./story-parts.mjs";

const TOP_CAP = 4;
const CARDS_CAP = 6;
const BRIEFS_CAP = 9;

/** ESPN draws a badge-against-badge graphic for a preview. It is art, not a photo of anything. */
export const hasPhoto = (story) =>
  Boolean(story.imageUrl) && !story.imageUrl.includes("/stitcher/");

/** Top stories first, then the ranked rest, each story once. */
export function storyPool({ topStories, leagueNews, followed }) {
  const seen = new Set();
  const all = [...topStories, ...rankStories(leagueNews, followed).map((s) => s.headline)];
  return all.filter((story) => {
    const keys = [storyKey(story), `${story.competitionKey}:${story.title.toLowerCase()}`];
    if (keys.some((key) => seen.has(key))) return false;
    for (const key of keys) seen.add(key);
    return true;
  });
}

/** The lead is the first story with a real photo. */
export function splitStories(pool) {
  const lead = pool.find(hasPhoto) ?? pool[0] ?? null;
  const top = pool.filter((story) => story !== lead).slice(0, TOP_CAP);
  const front = new Set([lead, ...top]);
  return { lead, top, rest: pool.filter((story) => !front.has(story)) };
}

/** The summary under a title. ESPN sometimes repeats the title there, which says nothing new. */
export function storySummary(story) {
  const text = story.summary?.trim() ?? "";
  return text.toLowerCase() === story.title.trim().toLowerCase() ? "" : text;
}

const summary = (story, cls) => {
  const text = storySummary(story);
  return text ? h("p", { class: cls }, text) : null;
};

const meta = (story, ctx) =>
  h(
    "div",
    { class: "jds-story-meta" },
    h("span", { class: "jds-story-meta__text" }, storyMeta(story, ctx.locale))
  );

/** The lead story beside a short list. */
export function storyFront({ lead, top }, ctx) {
  if (!lead) return null;
  return h(
    "section",
    {
      class: top.length > 0 ? "jds-story-front" : "jds-story-front jds-story-front--single",
      "aria-label": "Top stories"
    },
    h(
      "article",
      { class: "jds-story-lead" },
      storyArt(lead, "jds-story-lead__art"),
      meta(lead, ctx),
      h("h2", { class: "jds-story-lead__title" }, storyLink(lead)),
      summary(lead, "jds-story-lead__summary")
    ),
    top.length > 0
      ? h(
          "ul",
          { class: "jds-story-top" },
          top.map((story) =>
            h(
              "li",
              { class: "jds-story-top__item" },
              h(
                "div",
                { class: "jds-story-top__text" },
                meta(story, ctx),
                h("h3", { class: "jds-story-top__title" }, storyLink(story))
              ),
              storyArt(story, "jds-story-top__art")
            )
          )
        )
      : null
  );
}

/** Everything else, with a league filter once there is more than one league. */
export function moreStories(stories, ctx, onPaint = () => {}, choice = {}) {
  if (stories.length === 0) return null;
  const leagues = [
    ...new Map(stories.map((s) => [s.competitionLabel, s.competitionLabel])).values()
  ].filter(Boolean);
  // `choice` belongs to the page, so the chosen league survives a refresh.
  if (!leagues.includes(choice.league)) choice.league = null;
  const chips = h("div", { class: "sp-chips", role: "group", "aria-label": "League" });
  const body = h("div", { class: "sp-more" });
  const root = h(
    "section",
    { "aria-label": "More stories" },
    sectionHead("More stories"),
    leagues.length > 1 ? chips : null,
    body
  );

  function paint() {
    clear(chips).append(
      ...[null, ...leagues].map((label) =>
        button(label ?? "All", {
          variant: "chip",
          class: choice.league === label ? "jds-btn--active" : null,
          "aria-pressed": String(choice.league === label),
          onClick: () => {
            choice.league = label;
            paint();
          }
        })
      )
    );
    const shown = stories.filter(
      (s) => choice.league === null || s.competitionLabel === choice.league
    );
    const cards = shown.filter((s) => s.imageUrl).slice(0, CARDS_CAP);
    const briefs = shown.filter((s) => !cards.includes(s)).slice(0, BRIEFS_CAP);
    clear(body);
    if (cards.length > 0)
      body.append(
        h(
          "div",
          { class: "jds-story-cards" },
          cards.map((story) =>
            h(
              "article",
              { class: "jds-story-card" },
              storyArt(story, "jds-story-card__art"),
              meta(story, ctx),
              h("h3", { class: "jds-story-card__title" }, storyLink(story)),
              summary(story, "jds-story-card__summary")
            )
          )
        )
      );
    if (briefs.length > 0)
      body.append(
        h(
          "div",
          { class: "jds-story-shorts" },
          h(
            "ul",
            { class: "jds-story-lines" },
            briefs.map((story) =>
              h(
                "li",
                { class: "jds-story-line" },
                meta(story, ctx),
                h("h3", { class: "jds-story-line__title" }, storyLink(story))
              )
            )
          )
        )
      );
    onPaint();
  }
  paint();
  return root;
}
