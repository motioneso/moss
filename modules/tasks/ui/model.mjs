import { localDay, localNoon } from "./local-date.mjs";
import { matchesSearchIntent } from "./search.mjs";
import { matchesFocus } from "./focus.mjs";

// Keep unchanged timestamps and recurrence rules byte-for-byte on unrelated edits.
export function taskFields(form, previous = null, today = undefined, timeZone = "UTC") {
  const fields = {
    title: form.title.trim(),
    description: form.description || null,
    listId: form.listId,
    priority: form.priority ? Number(form.priority) : null,
    effort: form.effort || null
  };
  if (!previous || previous.status !== form.status) fields.status = form.status;
  for (const name of ["dueAt", "doAt"]) {
    if (!previous || form[name] !== localDay(previous[name], timeZone)) {
      fields[name] = form[name] ? localNoon(form[name], timeZone) : null;
    }
  }
  if (!previous || form.repeat !== (previous.recurrence?.freq ?? "never")) {
    fields.recurrence =
      form.repeat === "never"
        ? null
        : {
            freq: form.repeat,
            interval: 1,
            occurrence_date: form.dueAt || today || localDay(new Date(), timeZone)
          };
  }
  return fields;
}

export function filterTasks(
  tasks,
  {
    lists = [],
    listStates = {},
    status = "todo",
    focus = null,
    tagFilter = [],
    search = "",
    searchIntent = null,
    timeZone = "UTC"
  }
) {
  const needle = (searchIntent ? (searchIntent.text ?? "") : search).trim().toLowerCase();
  const soloIds = lists.filter((list) => listStates[list.id] === "solo").map((list) => list.id);
  const listCounts = Object.fromEntries(lists.map((list) => [list.id, 0]));
  const allTags = new Set();
  const visible = [];
  for (const task of tasks) {
    for (const tag of task.tags) allTags.add(tag.name);
    if (task.parentTaskId !== null) continue;
    if (focus ? !matchesFocus(task, focus, timeZone) : status !== "all" && task.status !== status)
      continue;
    // Manual tags are alternatives, matching the legacy screen's tag set.
    if (tagFilter.length && !task.tags.some((tag) => tagFilter.includes(tag.name))) continue;
    if (Object.hasOwn(listCounts, task.listId)) listCounts[task.listId]++;
    if (listStates[task.listId] === "excluded") continue;
    if (soloIds.length && !soloIds.includes(task.listId)) continue;
    if (
      needle &&
      !task.title.toLowerCase().includes(needle) &&
      !task.description?.toLowerCase().includes(needle)
    )
      continue;
    if (searchIntent && !matchesSearchIntent(task, searchIntent, quadrant(task), timeZone))
      continue;
    visible.push(task);
  }
  return {
    visibleTasks: visible,
    soloIds,
    listCounts,
    listCountTotal: Object.values(listCounts).reduce((sum, count) => sum + count, 0),
    allTags: [...allTags].sort((a, b) => a.localeCompare(b))
  };
}

// Retain the original single-picker interface for callers while sharing one filter model.
export function visibleTasks(tasks, { listId = "", tag = "", ...filters }) {
  return filterTasks(tasks, {
    ...filters,
    ...(listId ? { lists: [{ id: listId }], listStates: { [listId]: "solo" } } : {}),
    ...(tag ? { tagFilter: [tag] } : {})
  }).visibleTasks;
}

export function quadrant(task, now = Date.now()) {
  const important = task.priority !== null && task.priority >= 4;
  const urgent = task.dueAt !== null && Date.parse(task.dueAt) <= now + 48 * 3600 * 1000;
  return important ? (urgent ? "do" : "schedule") : urgent ? "delegate" : "eliminate";
}

export const quadrants = [
  ["do", "Do First", "Important & urgent"],
  ["schedule", "Schedule", "Important, not urgent"],
  ["delegate", "Delegate", "Urgent, not important"],
  ["eliminate", "Later", "Neither"]
];

// Match the existing persisted preference contract.
export const viewMode = (value) => (value === "matrix" ? "matrix" : "priority");

// Preserve the legacy screen's priority buckets and due-time/title ordering.
// Filter creates new arrays: changing a view must not reorder saved state.
function byDueThenTitle(a, b) {
  const left = a.dueAt ? Date.parse(a.dueAt) : Number.MAX_SAFE_INTEGER;
  const right = b.dueAt ? Date.parse(b.dueAt) : Number.MAX_SAFE_INTEGER;
  return left - right || a.title.localeCompare(b.title);
}

export const priorities = [
  [5, "Critical"],
  [4, "High"],
  [3, "Medium"],
  [2, "Low"],
  [1, "Someday"],
  [null, "No priority"]
];

export function taskGroups(tasks, view, now = Date.now()) {
  if (view === "matrix") {
    return quadrants.map(([key, title, subtitle]) => ({
      key,
      title,
      subtitle,
      tasks: tasks.filter((task) => quadrant(task, now) === key).sort(byDueThenTitle)
    }));
  }
  return priorities
    .map(([key, title]) => ({
      key,
      title,
      subtitle: "",
      tasks: tasks.filter((task) => task.priority === key).sort(byDueThenTitle)
    }))
    .filter((group) => group.tasks.length);
}

// The band states the most pressing fact first and the remaining counts under it.
export function overviewFacts(tasks, now = new Date(), timeZone = "UTC") {
  const own = tasks.filter((task) => task.parentTaskId === null);
  const open = own.filter((task) => task.status === "todo");
  const suggested = own.filter((task) => task.status === "suggested").length;
  const today = localDay(now, timeZone);
  const days = open.filter((task) => task.dueAt).map((task) => localDay(task.dueAt, timeZone));
  const overdue = days.filter((day) => day < today).length;
  const dueToday = days.filter((day) => day === today).length;
  const pressing = [overdue && `${overdue} overdue`, dueToday && `${dueToday} due today`].filter(
    Boolean
  );
  const openText = open.length ? `${open.length} open ${open.length === 1 ? "task" : "tasks"}` : "";
  const headline = pressing.join(", ") || openText || "All clear";
  const detail = [pressing.length && openText, suggested && `${suggested} suggested`]
    .filter(Boolean)
    .join(", ");
  return { headline, detail };
}
