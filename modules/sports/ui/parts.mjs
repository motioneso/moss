import { h, svg } from "./dom.mjs";
import { formatDate } from "./locale.mjs";

export function initials(name, shortName) {
  if (shortName && shortName.trim().length > 0) return shortName.slice(0, 3).toUpperCase();
  const parts = name.trim().split(/\s+/).filter(Boolean);
  const first = parts[0] ?? name;
  const last = parts[parts.length - 1] ?? name;
  const letters = parts.length >= 2 ? (first[0] ?? "") + (last[0] ?? "") : name.slice(0, 2);
  return letters.toUpperCase();
}

/** ESPN's badge at the size shown, because the originals are 500 pixels wide. */
export function badgeUrl(url) {
  const match = /^https:\/\/a\.espncdn\.com(\/i\/(?:teamlogos|leaguelogos)\/[\w./-]+)$/.exec(url);
  return match ? `https://a.espncdn.com/combiner/i?img=${match[1]}&w=96&h=96` : url;
}

/** A picture that loads through the module's own route. See images.mjs. */
export const picture = (key, attrs) => h("img", { "data-img": key, alt: "", ...attrs });

/** A team or league mark. Falls back to initials when the image is missing or fails to load. */
export function crest({ name, shortName, crestUrl, size = "sm" }) {
  const cls = `jds-crest jds-crest--${size}`;
  const letters = () =>
    h("span", { class: `${cls} jds-crest--letters` }, initials(name, shortName));
  if (!crestUrl) return letters();
  const img = picture(badgeUrl(crestUrl), { class: "jds-crest__img" });
  const wrap = h("span", { class: cls }, img);
  img.addEventListener("error", () => wrap.replaceWith(letters()));
  return wrap;
}

export const liveDot = () => h("span", { class: "jds-livedot", "aria-hidden": "true" });

const FORM_WORD = { W: "Won", D: "Drew", L: "Lost" };

/** The last few results, oldest first. */
export function formPips(form, detail, locale) {
  if (!form || form.length === 0) return null;
  return h(
    "ol",
    { class: "jds-formpips", "aria-label": "Recent form" },
    form.map((result, index) => {
      const game = detail?.[index];
      const label = game
        ? `${FORM_WORD[result]} ${game.score} ${game.homeAway === "home" ? "vs" : "at"} ${game.opponentName}, ${formatDate(game.playedAt, locale, { month: "short", day: "numeric" })}`
        : FORM_WORD[result];
      return h(
        "li",
        { class: `jds-formpip jds-formpip--${result.toLowerCase()}`, title: label },
        h("span", { "aria-hidden": "true" }, result),
        h("span", { class: "jds-sr-only" }, label)
      );
    })
  );
}

/** An empty or failed state in the shared shape. `action` is a button or link. */
export function emptyState({ title, sub, action }) {
  return h(
    "div",
    { class: "jds-empty", role: "status" },
    h("span", { class: "jds-empty__mark" }, trophyIcon()),
    h("h2", { class: "jds-empty__title" }, title),
    sub ? h("p", { class: "jds-empty__sub" }, sub) : null,
    action ? h("div", { class: "jds-empty__actions" }, action) : null
  );
}

/** A section title with an optional control at its right end. */
export const sectionHead = (title, end) =>
  h(
    "div",
    { class: "jds-section-head jds-section-head--rule jds-section-head--center" },
    h("h2", { class: "jds-section-head__title" }, title),
    end ? h("div", { class: "jds-section-head__meta" }, end) : null
  );

export const trophyIcon = () =>
  svg(
    {
      viewBox: "0 0 24 24",
      width: 22,
      height: 22,
      fill: "none",
      stroke: "currentColor",
      "stroke-width": 2,
      "stroke-linecap": "round",
      "stroke-linejoin": "round",
      "aria-hidden": "true"
    },
    "M8 21h8M12 17v4M7 4h10v5a5 5 0 0 1-10 0zM7 4H4v2a3 3 0 0 0 3 3M17 4h3v2a3 3 0 0 1-3 3"
  );
