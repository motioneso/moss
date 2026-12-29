import { h } from "./dom.mjs";
import { formatDate } from "./locale.mjs";
import { picture } from "./parts.mjs";

const HOUR_MS = 3_600_000;

/** "Just now", "3h ago", "2d ago", then a short date. */
export function storyAge(publishedAt, locale, now = Date.now()) {
  const at = new Date(publishedAt ?? NaN).getTime();
  if (Number.isNaN(at)) return "";
  const hours = Math.floor((now - at) / HOUR_MS);
  if (hours < 1) return "Just now";
  if (hours < 24) return `${hours}h ago`;
  if (hours < 24 * 7) return `${Math.floor(hours / 24)}d ago`;
  return formatDate(publishedAt, locale, { month: "short", day: "numeric" });
}

export const storyMeta = (story, locale) =>
  [story.competitionLabel, story.publisherLabel, storyAge(story.publishedAt, locale)]
    .filter(Boolean)
    .join(" · ");

export const storyLink = (story) =>
  h(
    "a",
    { class: "jds-story-title", href: story.url, target: "_blank", rel: "noreferrer" },
    story.title
  );

/** An added source's photo is kept by Moss and asked for by story, any other by its address. */
export function photoKey(story) {
  if (!story.imageUrl) return null;
  return /^[0-9a-f-]{36}:/.test(story.id ?? "") ? `headline:${story.id}` : story.imageUrl;
}

/** A story photo. The frame goes away when the photo cannot be loaded. */
export function storyArt(story, cls) {
  const key = photoKey(story);
  if (!key) return null;
  const img = picture(key, { class: "jds-story-art__img" });
  const frame = h(
    "a",
    {
      class: `jds-story-art ${cls}`,
      href: story.url,
      target: "_blank",
      rel: "noreferrer",
      tabindex: "-1",
      "aria-hidden": "true"
    },
    img
  );
  img.addEventListener("error", () => frame.remove());
  return frame;
}
