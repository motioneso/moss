import { h, button, fill } from "./dom.mjs";
import { failure, field, formActions, row, rows, section, status } from "./parts.mjs";

const stamp = (iso, locale) => {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "Date unavailable";
  return new Intl.DateTimeFormat(locale, {
    weekday: "short",
    month: "short",
    day: "numeric"
  }).format(date);
};

/** The stories the person marked more or less like this. Hidden until there is something to manage. */
export function storyPreferences({ api, refreshOverview, locale }) {
  const root = h("div", {});
  let items = [];
  let loadFailed = false;
  let loading = false;
  let notice = null;
  let editingId = null;
  let editText = "";
  let busy = null; // { id, kind: "save" | "remove" }
  let rowError = null; // { id, kind }

  async function load() {
    loading = true;
    paint();
    try {
      items = (await api.feedback()).feedback ?? [];
      loadFailed = false;
    } catch {
      loadFailed = true;
    }
    loading = false;
    paint();
  }

  async function save(item) {
    const reason = editText.trim();
    if (!reason || busy) return;
    notice = null;
    rowError = null;
    busy = { id: item.id, kind: "save" };
    paint();
    try {
      const { feedback } = await api.updateFeedback(item.id, reason);
      items = items.map((entry) => (entry.id === item.id ? feedback : entry));
      editingId = null;
      notice = `Reason saved.`;
      void refreshOverview();
    } catch {
      rowError = { id: item.id, kind: "save" };
    }
    busy = null;
    paint();
  }

  async function remove(item) {
    if (busy) return;
    notice = null;
    rowError = null;
    busy = { id: item.id, kind: "remove" };
    paint();
    try {
      await api.removeFeedback(item.id);
      items = items.filter((entry) => entry.id !== item.id);
      notice = `Preference removed.`;
      void refreshOverview();
    } catch {
      rowError = { id: item.id, kind: "remove" };
    }
    busy = null;
    paint();
  }

  const headline = (item) => item.headline ?? "News story";

  function itemRow(item) {
    const mine = busy?.id === item.id;
    const less = item.kind === "less_like_this";
    const editing = less && editingId === item.id;
    const failed = rowError?.id === item.id ? rowError.kind : null;
    return row({
      title: headline(item),
      detail: [
        less ? "Less like this" : "More like this",
        item.sourceLabel ?? "Unknown source",
        stamp(item.updatedAt, locale)
      ].join(" · "),
      below: [
        less && !editing && item.reason
          ? h("span", { class: "jds-rows__detail" }, item.reason)
          : null,
        editing
          ? h(
              "form",
              {
                class: "nw-form",
                onSubmit: (event) => {
                  event.preventDefault();
                  void save(item);
                }
              },
              field({
                id: `news-feedback-${item.id}`,
                label: "Reason",
                value: editText,
                multiline: true,
                disabled: mine,
                onInput: (value) => {
                  editText = value;
                }
              }),
              formActions(
                button("Cancel", {
                  variant: "quiet",
                  size: "sm",
                  disabled: mine,
                  onClick: () => {
                    editingId = null;
                    paint();
                  }
                }),
                button(mine ? "Saving…" : "Save", { size: "sm", type: "submit", disabled: mine })
              )
            )
          : null,
        failed === "save" ? failure("That reason could not be saved. Try again.") : null,
        failed === "remove" ? failure("That could not be removed. Try again.") : null
      ],
      actions: editing
        ? []
        : [
            less
              ? button("Edit", {
                  variant: "quiet",
                  size: "sm",
                  "aria-label": `Edit the reason for ${headline(item)}`,
                  disabled: mine,
                  onClick: () => {
                    notice = null;
                    rowError = null;
                    editingId = item.id;
                    editText = item.reason ?? "";
                    paint();
                  }
                })
              : null,
            button(mine && busy.kind === "remove" ? "Removing…" : "Remove", {
              variant: "quiet",
              size: "sm",
              "aria-label": `Remove the preference for ${headline(item)}`,
              disabled: mine,
              onClick: () => void remove(item)
            })
          ]
    });
  }

  function paint() {
    if (items.length === 0 && !notice && !loadFailed) {
      fill(root);
      return;
    }
    fill(
      root,
      section(
        "Story preferences",
        null,
        items.length > 0 ? rows(items.map(itemRow)) : null,
        loadFailed
          ? failure(
              "Story preferences could not be loaded. ",
              button("Try again", {
                variant: "link",
                disabled: loading,
                onClick: () => void load()
              })
            )
          : null,
        notice ? status(notice) : null
      )
    );
  }

  return { el: root, load };
}
