/* global document, Option */
import { filterTasks } from "./model.mjs";

const $ = (id) => document.getElementById(id);

// Lists carry no colour of their own, so the position in the list picks one.
const LIST_COLOURS = [
  "var(--accent-fg)",
  "var(--steel)",
  "var(--amber)",
  "var(--red)",
  "var(--ink-3)",
  "var(--accent-fg-hover)"
];
export const listColours = (lists) =>
  new Map(lists.map((list, index) => [list.id, LIST_COLOURS[index % LIST_COLOURS.length]]));

// A removable filter. The whole chip is the button, so it stays easy to hit on a phone.
export function filterChip(label, ariaLabel, remove) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "jds-chip jds-chip--toggle";
  button.textContent = `${label} ×`;
  button.setAttribute("aria-label", ariaLabel);
  button.addEventListener("click", remove);
  return button;
}

// A control inside the closed Filter panel cannot take focus, so its opener does.
function focusFilter(id) {
  $(id).focus();
  if (document.activeElement !== $(id)) $("list-options").querySelector("summary").focus();
}

// Account data stays in the package frame. These controls only filter loaded rows.
export function taskFilters(changed, searchIntent = () => null) {
  let listStates = {};
  let tagFilter = [];
  $("focus-filter").addEventListener("change", () => {
    // A preset overrides status, as in the legacy Today links. Choosing a
    // status explicitly leaves the preset; clearing it returns to open tasks.
    $("status-filter").value = $("focus-filter").value ? "" : "todo";
    changed();
  });
  $("status-filter").addEventListener("input", () => {
    $("focus-filter").value = "";
    changed();
  });
  $("list-filter").addEventListener("change", () => {
    const id = $("list-filter").value;
    listStates = id ? { [id]: "solo" } : {};
    changed();
  });
  $("tag-filter").addEventListener("change", () => {
    const name = $("tag-filter").value;
    if (name && !tagFilter.includes(name)) tagFilter.push(name);
    changed();
  });

  function selectList(id) {
    listStates = id ? { [id]: "solo" } : {};
    changed();
    $("list-index").querySelector(`[data-list="${id}"]`)?.focus();
  }
  function indexItem(id, name, count, selected) {
    const row = document.createElement("li");
    row.className = "jds-navindex__row";
    const button = document.createElement("button");
    button.type = "button";
    button.className = "jds-navindex__item";
    button.dataset.list = id;
    button.setAttribute("aria-pressed", String(selected));
    button.setAttribute("aria-label", `${name}, ${count} ${count === 1 ? "task" : "tasks"}`);
    for (const [part, value] of [
      ["name", name],
      ["count", count]
    ]) {
      const span = document.createElement("span");
      span.className = `jds-navindex__${part}`;
      span.textContent = value;
      button.append(span);
    }
    button.addEventListener("click", () => selectList(id));
    row.append(button);
    return row;
  }

  function render(lists, result) {
    const focus = $("focus-filter");
    $("active-focus").replaceChildren();
    if (focus.value)
      $("active-focus").append(
        filterChip(focus.selectedOptions[0].textContent, "Clear focus", () => {
          focus.value = "";
          $("status-filter").value = "todo";
          changed();
          focusFilter("focus-filter");
        })
      );
    const changedLists = lists.filter(
      (list) => listStates[list.id] && listStates[list.id] !== "included"
    );
    const single = changedLists.length === 1 && listStates[changedLists[0].id] === "solo";
    const custom = changedLists.length > 0 && !single;
    const picker = $("list-filter");
    picker.replaceChildren(new Option(`All lists (${result.listCountTotal})`, ""));
    for (const list of lists)
      picker.add(new Option(`${list.name} (${result.listCounts[list.id]})`, list.id));
    if (custom) {
      const option = new Option("Custom lists", "__custom");
      option.disabled = true;
      picker.add(option);
    }
    $("list-index").replaceChildren(
      indexItem("", "All lists", result.listCountTotal, !custom && !single),
      ...lists.map((list) =>
        indexItem(
          list.id,
          list.name,
          result.listCounts[list.id],
          single && changedLists[0].id === list.id
        )
      )
    );
    picker.value = custom ? "__custom" : single ? changedLists[0].id : "";
    const activeId = document.activeElement?.id;
    $("list-selection").replaceChildren(
      ...lists.map((list) => {
        const field = document.createElement("div");
        field.className = "tasks-list-choice";
        const label = document.createElement("label");
        label.className = "jds-label";
        label.htmlFor = `list-state-${list.id}`;
        label.textContent = list.name;
        const select = document.createElement("select");
        select.id = label.htmlFor;
        select.className = "jds-select";
        for (const [value, text] of [
          ["included", "Include"],
          ["solo", "Show only"],
          ["excluded", "Hide"]
        ])
          select.add(new Option(text, value));
        select.value = listStates[list.id] ?? "included";
        select.addEventListener("change", () => {
          listStates[list.id] = select.value;
          changed();
        });
        const wrap = document.createElement("span");
        wrap.className = "jds-selectwrap";
        wrap.append(select);
        field.append(label, wrap);
        return field;
      })
    );
    if (activeId?.startsWith("list-state-")) $(activeId)?.focus();
    const tags = $("tag-filter");
    tags.replaceChildren(new Option("Add a tag", ""));
    for (const name of result.allTags.filter((name) => !tagFilter.includes(name)))
      tags.add(new Option(name, name));
    $("active-tags").replaceChildren(
      ...tagFilter.map((name) =>
        filterChip(`#${name}`, `Remove tag filter ${name}`, () => {
          tagFilter = tagFilter.filter((tag) => tag !== name);
          changed();
          focusFilter("tag-filter");
        })
      )
    );
  }
  function captureListId(lists) {
    const solo = lists.filter((list) => listStates[list.id] === "solo");
    return solo.length === 1 ? solo[0].id : undefined;
  }
  return {
    captureListId,
    active: () =>
      $("status-filter").value !== "todo" ||
      Boolean($("focus-filter").value || $("search").value.trim()) ||
      tagFilter.length > 0 ||
      Object.values(listStates).some((choice) => choice !== "included"),
    defaultListId(lists) {
      // Details falls back to the first list; quick capture lets the route choose Personal.
      return captureListId(lists) ?? lists[0]?.id ?? "";
    },
    apply(tasks, lists, timeZone = "UTC") {
      const result = filterTasks(tasks, {
        lists,
        timeZone,
        listStates,
        tagFilter,
        status: $("status-filter").value,
        focus: $("focus-filter").value || null,
        search: $("search").value,
        searchIntent: searchIntent()
      });
      render(lists, result);
      return result.visibleTasks;
    },
    clear() {
      listStates = {};
      tagFilter = [];
      $("status-filter").value = "todo";
      $("focus-filter").value = "";
      $("search").value = "";
      changed();
    }
  };
}
