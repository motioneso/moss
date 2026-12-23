import { h, icon, PATHS, sectionHead, button, linkButton } from "./dom.mjs";

const ICONS = {
  Activity: PATHS.activity,
  Sun: PATHS.sun,
  CloudRain: PATHS.cloudRain,
  NotebookPen: PATHS.notebookPen,
  Pill: PATHS.pill
};

/** Draws the Patterns section into `root`, or hides `root` when there are none to show.
 * `api.call(method, path, body)` returns the reply body. `onReviewNotes` runs when the person
 * follows an insight to their check-in notes. Returns `{ refresh }`. */
export function renderInsights(root, { api, onReviewNotes = () => {} }) {
  let run = 0;

  const show = (...content) => {
    root.hidden = content.length === 0;
    root.replaceChildren(...(content.length ? [sectionHead("Patterns"), ...content] : []));
  };

  const row = (item) =>
    h(
      "li",
      {},
      h(
        "span",
        { class: "wl-pattern__icon" },
        icon(Object.hasOwn(ICONS, item.icon) ? ICONS[item.icon] : PATHS.activity)
      ),
      h(
        "span",
        { class: "wl-pattern__text" },
        h("strong", {}, item.lead ?? ""),
        item.rest ?? "",
        item.action === "review-notes"
          ? [" ", linkButton("Review those notes", onReviewNotes)]
          : null
      )
    );

  async function refresh() {
    const mine = ++run;
    try {
      const reply = await api.call("GET", "/wellness/insights");
      if (mine !== run) return;
      const insights = Array.isArray(reply?.insights) ? reply.insights : [];
      if (insights.length) {
        show(h("ul", { class: "jds-rows wl-patterns" }, insights.map(row)));
      } else show();
    } catch {
      if (mine !== run) return;
      show(
        h(
          "p",
          { class: "wl-notice", role: "status" },
          h("span", {}, "Patterns could not be loaded"),
          button("Try again", { variant: "quiet", size: "sm", onclick: () => void refresh() })
        )
      );
    }
  }

  show();
  void refresh();
  return { refresh };
}
