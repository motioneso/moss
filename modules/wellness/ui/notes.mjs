import { h, icon, PATHS, sectionHead, button, loading } from "./dom.mjs";

const label = (core) => core.charAt(0).toUpperCase() + core.slice(1);
const CORES = /^[a-z]{1,20}$/;

/** Note dates show as a short month and day, or "Today" when the note has none yet. */
export function noteDate(iso, locale = {}) {
  if (!iso) return "Today";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "Today";
  try {
    return new Intl.DateTimeFormat(locale.locale, {
      month: "short",
      day: "numeric",
      timeZone: locale.timezone
    }).format(date);
  } catch {
    return new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" }).format(date);
  }
}

/** Draws "For your next session" into `root`. Note text stays in the page and never leaves
 * through logs or errors. Returns `{ refresh }`. */
export function renderTherapyNotes(root, { api, locale = {} }) {
  let run = 0;
  let saving = false;
  const textarea = h("textarea", {
    class: "jds-textarea",
    rows: 2,
    "aria-label": "Note for your next session",
    placeholder: "Something to talk through"
  });
  const add = button("Add", { variant: "secondary", disabled: true });
  const problem = h("p", { class: "jds-hint jds-hint--error", role: "alert", hidden: true });
  const list = h("div", {});

  const sync = () => {
    add.disabled = saving || textarea.value.trim() === "";
  };

  async function save() {
    const text = textarea.value.trim();
    if (!text || saving) return;
    saving = true;
    sync();
    problem.hidden = true;
    try {
      await api.call("POST", "/wellness/therapy-notes", { body: text });
      if (textarea.value.trim() === text) textarea.value = "";
      await refresh();
    } catch {
      problem.textContent = "Couldn't save that note. Try again.";
      problem.hidden = false;
    } finally {
      saving = false;
      sync();
    }
  }

  async function remove(id) {
    problem.hidden = true;
    try {
      await api.call("DELETE", `/wellness/therapy-notes/${encodeURIComponent(id)}`);
      await refresh();
    } catch {
      problem.textContent = "Couldn't remove that note. Try again.";
      problem.hidden = false;
    }
  }

  textarea.addEventListener("input", sync);
  textarea.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) void save();
  });
  add.addEventListener("click", () => void save());

  root.replaceChildren(
    sectionHead("For your next session"),
    h("div", { class: "wl-noteform" }, textarea, add),
    problem,
    list
  );

  function noteRow(note) {
    const core =
      typeof note.linkedEmotion === "string" && CORES.test(note.linkedEmotion)
        ? note.linkedEmotion
        : null;
    return h(
      "li",
      {},
      h(
        "span",
        { class: "jds-rows__main" },
        h("span", { class: "wl-note__text" }, note.body ?? ""),
        h(
          "span",
          { class: "jds-rows__detail" },
          noteDate(note.createdAt, locale),
          core ? `, ${label(core)} check-in` : null
        )
      ),
      h(
        "button",
        {
          type: "button",
          class: "jds-iconbtn",
          "aria-label": "Remove",
          onclick: () => void remove(note.id)
        },
        icon(PATHS.trash, { size: 16, stroke: 1.8 })
      )
    );
  }

  async function refresh() {
    const mine = ++run;
    if (list.childElementCount === 0) list.replaceChildren(loading("Loading notes"));
    try {
      const reply = await api.call("GET", "/wellness/therapy-notes");
      if (mine !== run) return;
      const notes = Array.isArray(reply?.notes) ? reply.notes : [];
      list.replaceChildren(
        notes.length ? h("ul", { class: "jds-rows" }, notes.map(noteRow)) : h("span", {})
      );
    } catch {
      if (mine !== run) return;
      list.replaceChildren(
        h(
          "p",
          { class: "wl-notice", role: "status" },
          h("span", {}, "Notes could not be loaded"),
          button("Try again", { variant: "quiet", size: "sm", onclick: () => void refresh() })
        )
      );
    }
  }

  void refresh();
  return { refresh };
}
