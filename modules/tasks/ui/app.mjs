/* global document, window, Option */
import { moduleClient, momentText } from "./guest-bridge.mjs";
import { localDay } from "./local-date.mjs";
import { overviewFacts, taskFields, taskGroups, viewMode } from "./model.mjs";
import {
  assistantTrackedCount,
  driftMark,
  dueMark,
  effortLabel,
  isAssistantSource,
  trackingNote,
  assigneeLabel
} from "./row-marks.mjs";
import { segmentedChoice } from "./choice.mjs";
import { filterChip, listColours, taskFilters } from "./filters.mjs";
import { launchFocus } from "./focus.mjs";
import { tagManager } from "./tags.mjs";
import { listDeletion } from "./delete-list.mjs";
import { captureDraft } from "./capture.mjs";
import { findOrCreateTag } from "./task-tags.mjs";
import { interpretedSearch } from "./search.mjs";
import { nameRow } from "./name-row.mjs";
import { quickCapture } from "./quick-add.mjs";
import { taskActivity } from "./activity.mjs";
import { taskDetails } from "./details.mjs";

const client = moduleClient();
const $ = (id) => document.getElementById(id);
const state = {
  assistantName: "",
  tasks: [],
  timeZone: null,
  editorTimeZone: null,
  lists: [],
  editing: null,
  busy: false,
  returnFocus: null,
  pendingTag: null,
  baseline: "",
  leave: null,
  focusAfter: null,
  listDrafts: new Map()
};
const capture = captureDraft({
  api,
  run,
  text,
  button,
  focus: (node) => {
    state.focusAfter = node;
  },
  today: () => localDay(new Date(), state.editorTimeZone)
});
const activity = taskActivity({
  api,
  run,
  bindForm,
  saved: savedExtra,
  text,
  when: (stamp) => momentText(stamp, { timeZone: state.timeZone }),
  focus: (node) => {
    state.focusAfter = node;
  }
});
const details = taskDetails({
  api,
  run,
  taskRow,
  isBusy: () => state.busy,
  focus: (node) => {
    state.focusAfter = node;
  },
  tagButton: (tag, assigned) => {
    const node = button(
      `#${tag.name}`,
      async () => {
        if (assigned) await api("DELETE", `/tasks/${state.editing.id}/tags/${tag.id}`);
        else await api("POST", `/tasks/${state.editing.id}/tags`, { tagId: tag.id });
        await refreshDetails();
      },
      { pressed: assigned }
    );
    node.className = "jds-chip jds-chip--toggle";
    return node;
  }
});
const labels = { done: "Done", suggested: "Suggested", archived: "Archived" };
const priorityColours = {
  5: "var(--priority-urgent)",
  4: "var(--priority-high)",
  3: "var(--priority-medium)",
  2: "var(--priority-low)",
  1: "var(--priority-minimal)"
};
const quadrantColours = {
  do: priorityColours[5],
  schedule: priorityColours[4],
  delegate: priorityColours[3],
  eliminate: priorityColours[1]
};
const checkIcon =
  '<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 6 9 17l-5-5"/></svg>';
segmentedChoice("status-filter", "input");
segmentedChoice("view", "change");
const search = interpretedSearch({
  api,
  run,
  changed: render,
  chip: filterChip,
  focus: (node) => {
    state.focusAfter = node;
  }
});
const filters = taskFilters(render, search.intent);
const quick = quickCapture({
  api,
  run,
  load,
  bindForm,
  defaultListId: () => filters.captureListId(state.lists),
  openDetails: (title) => openEditor(null, title),
  focus: (node) => {
    state.focusAfter = node;
  }
});
const deleting = listDeletion({
  api,
  lists: () => state.lists,
  changed: async () => {
    await load();
    manageLists();
  },
  focus: (node) => {
    state.focusAfter = node;
  }
});
const tags = tagManager({
  api,
  run,
  changed: load,
  bindForm,
  focus: (node) => {
    state.focusAfter = node;
  }
});
const show = (id, visible) => {
  $(id).hidden = !visible;
  // The band, Layout and New task belong to the overview.
  if (id === "overview") {
    $("overview-actions").hidden = !visible;
    showBand();
  }
};
function showBand() {
  document.querySelector(".jds-masthead").hidden = !state.timeZone || $("overview").hidden;
}
function text(tag, content, className = "") {
  const node = document.createElement(tag);
  node.textContent = content;
  node.className = className;
  return node;
}
function button(label, action, { variant = "secondary", pressed } = {}) {
  const node = text("button", label, `jds-btn jds-btn--${variant}`);
  node.type = "button";
  if (pressed !== undefined) node.setAttribute("aria-pressed", String(pressed));
  node.addEventListener("click", () => run(action));
  return node;
}
function options(id, items, first) {
  const select = $(id);
  const previous = select.value;
  select.replaceChildren();
  if (first !== undefined) select.add(new Option(first, ""));
  for (const item of items) select.add(new Option(item.name, item.id));
  if ([...select.options].some((option) => option.value === previous)) select.value = previous;
}
async function api(method, path, body = null) {
  return client.request(method, path, body);
}
async function run(action) {
  if (state.busy) return;
  state.busy = true;
  state.actionFocus = document.activeElement;
  const controls = [...document.querySelectorAll("button, input, select, textarea")];
  const disabled = controls.map((node) => node.disabled);
  controls.forEach((node) => {
    node.disabled = true;
  });
  $("tasks-app").setAttribute("aria-busy", "true");
  try {
    await action();
  } catch {
    const message = $("tags-editor").hidden
      ? "That did not work. Your changes are kept. Try again."
      : "The tags could not be saved. Each name must be unique in its list.";
    $("notice").textContent = $("page-error").hidden ? message : "";
    if (!$("editor").hidden) {
      $("edit-error").textContent = message;
      show("edit-error", true);
    }
    if (!$("tags-editor").hidden) {
      $("tags-error").textContent = message;
      show("tags-error", true);
    }
  } finally {
    state.busy = false;
    controls.forEach((node, index) => {
      node.disabled = disabled[index];
    });
    document.querySelectorAll("button, input, select, textarea").forEach((node) => {
      if (!controls.includes(node)) node.disabled = false;
    });
    capture.lock();
    quick.sync();
    search.sync();
    activity.sync();
    details.sync();
    $("tasks-app").removeAttribute("aria-busy");
    state.focusAfter?.focus();
    state.focusAfter = null;
    void client.resize(document.documentElement.scrollHeight).catch(() => {});
  }
}
async function load() {
  show("page-error", false);
  showBand();
  if (!state.timeZone) {
    $("notice").className = "jds-load";
    $("notice").textContent = "Loading tasks";
  }
  try {
    const [tasks, lists, preferences, calendar] = await Promise.all([
      api("GET", "/tasks"),
      api("GET", "/tasks/lists"),
      api("GET", "/tasks/preferences"),
      api("GET", "/tasks/local-day")
    ]);
    // Do not enable date edits without the confirmed account timezone.
    if (typeof calendar.timezone !== "string" || !calendar.timezone)
      throw new Error("Account timezone unavailable");
    localDay(new Date(), calendar.timezone);
    state.timeZone = calendar.timezone;
    state.tasks = tasks.tasks;
    state.lists = lists.lists;
    options("task-list", state.lists);
    $("view").value = viewMode(preferences.preferences.defaultView);
    if (!state.launchApplied) {
      state.launchApplied = true;
      const focus = launchFocus(window.location.search);
      if (focus) {
        $("focus-filter").value = focus;
        $("status-filter").value = "";
      }
    }
    show("overview", $("editor").hidden && $("lists-editor").hidden && $("tags-editor").hidden);
    render();
    $("notice").textContent = "";
  } catch (error) {
    // A failed refresh keeps the tasks already on screen.
    show("page-error", !state.timeZone);
    throw error;
  } finally {
    $("notice").className = "jds-hint";
  }
}
function swatch(className, colour) {
  const dot = text("span", "", className);
  dot.style.setProperty("--tk-swatch", colour);
  return dot;
}
function taskRow(task) {
  const finished = task.status === "done";
  const row = text("div", "", `tk-task${finished ? " tk-task--done" : ""}`);
  const check = text("label", "", "jds-check tk-task__check");
  const done = text("input", "");
  done.type = "checkbox";
  done.checked = finished;
  done.setAttribute("aria-label", `${finished ? "Reopen" : "Complete"} ${task.title}`);
  done.addEventListener("change", () => {
    done.checked = finished;
    void run(async () => {
      await api("PATCH", `/tasks/${task.id}`, { status: finished ? "todo" : "done" });
      if (state.editing) await refreshDetails();
      else await load();
    });
  });
  const box = text("span", "", "jds-check__box");
  box.innerHTML = checkIcon;
  check.append(done, box);

  const content = text("div", "", "tk-task__main tasks-row-title");
  const open = text("button", task.title, "jds-rowbtn tk-task__title");
  open.type = "button";
  open.addEventListener("click", () => run(() => openEditor(task.id)));
  const meta = text("div", "", "tk-task__meta");
  const due = dueMark(task, new Date(), state.timeZone);
  const drift = driftMark(task, new Date(), state.timeZone);
  if (due) {
    const label = text(
      "span",
      due.label,
      `tk-meta-due${due.tone ? ` tk-meta-due--${due.tone}` : ""}`
    );
    label.title = `Due ${due.day}`;
    meta.append(label);
  }
  if (drift) {
    const pill = text("span", "", `jds-drift jds-drift--${drift.kind}`);
    pill.append(text("span", "", "jds-drift__dot"), drift.label);
    meta.append(pill);
  }
  const list = state.lists.find((item) => item.id === task.listId);
  if (list) {
    const chip = text("span", "", "tk-listchip");
    chip.append(swatch("tk-listchip__dot", listColours(state.lists).get(list.id)), list.name);
    meta.append(chip);
  }
  for (const tag of task.tags) meta.append(text("span", `#${tag.name}`, "tk-metatag"));
  for (const mark of [
    labels[task.status],
    effortLabel(task.effort) && `${effortLabel(task.effort)} effort`,
    task.recurrence && `Repeats ${task.recurrence.freq}`,
    isAssistantSource(task.source) && `From ${task.source}`
  ])
    if (mark) meta.append(text("span", mark, "tk-metamini"));
  content.append(open, meta);
  row.append(check, content);
  if (task.status === "suggested") {
    const actions = text("div", "", "tk-task__right");
    for (const [label, status, variant] of [
      ["Dismiss", "archived", "quiet"],
      ["Accept", "todo", "secondary"]
    ]) {
      const control = button(
        label,
        async () => {
          await api("PATCH", `/tasks/${task.id}`, { status });
          await load();
        },
        { variant }
      );
      control.classList.add("jds-btn--sm");
      actions.append(control);
    }
    row.append(actions);
  }
  return row;
}
function sectionHead(title, count, colour) {
  const head = text("div", "", "jds-section-head jds-section-head--rule");
  const marker = text("span", "", "jds-section-head__marker");
  marker.append(swatch("tk-panel__dot", colour));
  head.append(
    marker,
    text("h2", title, "jds-section-head__title"),
    text("span", `${count} ${count === 1 ? "task" : "tasks"}`, "jds-section-head__meta")
  );
  return head;
}
function renderBand() {
  const { headline, detail } = overviewFacts(state.tasks, new Date(), state.timeZone);
  document.querySelector(".jds-masthead__title span").textContent = headline;
  const lede = document.querySelector(".jds-masthead__lede");
  lede.textContent = detail;
  lede.hidden = !detail;
  showBand();
}
function render() {
  const tasks = filters.apply(state.tasks, state.lists, state.timeZone);
  if (state.timeZone) renderBand();
  search.render(state.lists);
  const result = $("task-results");
  const grid = $("view").value === "matrix";
  result.replaceChildren();
  result.className = grid ? "tasks-matrix" : "tasks-groups";
  show("empty", tasks.length === 0);
  const narrowed = filters.active() && state.tasks.length > 0;
  document.querySelector("#empty .jds-empty__title").textContent = narrowed
    ? "No tasks match"
    : "Nothing on your plate";
  document.querySelector("#empty .jds-empty__actions").hidden = !narrowed;
  document.querySelector("#empty .jds-empty").classList.toggle("jds-empty--page", !narrowed);
  const tracked = trackingNote(assistantTrackedCount(tasks), state.assistantName);
  $("tracking-note").textContent = tracked;
  show("tracking-note", tracked !== "");
  const groups = tasks.length ? taskGroups(tasks, $("view").value) : [];
  for (const { key, title, tasks: grouped } of groups) {
    const section = text("section", "", "tasks-section");
    const colour = (grid ? quadrantColours : priorityColours)[key] ?? "var(--priority-none)";
    section.append(sectionHead(title, grouped.length, colour));
    for (const task of grouped) section.append(taskRow(task));
    if (!grouped.length) section.append(text("p", "Nothing here", "tasks-section__empty"));
    result.append(section);
  }
  void client.resize(document.documentElement.scrollHeight).catch(() => {});
}
function draftSnapshot() {
  return JSON.stringify(
    // Rendered subtask checkboxes are saved actions, not editor draft fields.
    // Capture's editable subtask rows are tracked in its own snapshot below.
    [...document.querySelectorAll("#editor input[id], #editor select[id], #editor textarea[id]")]
      .map((node) => [node.id, node.value])
      .concat([["capture-draft", capture.snapshot()]])
  );
}
function markSaved() {
  state.baseline = draftSnapshot();
}
function savedExtra(id) {
  state.baseline = JSON.stringify(
    JSON.parse(state.baseline).map(([key, value]) => [key, key === id ? "" : value])
  );
}
function hasDraft() {
  return (
    (!$("editor").hidden && state.baseline !== draftSnapshot()) ||
    (!$("lists-editor").hidden && (state.listDrafts.size > 0 || $("list-name").value !== "")) ||
    tags.hasDraft()
  );
}
function leaveEditor(action) {
  if (hasDraft()) {
    state.leave = action;
    show("discard-draft", true);
    state.focusAfter = $("keep-editing").querySelector("button");
  } else return action();
}
async function openEditor(id = null, title = "") {
  if (!state.timeZone) throw new Error("Reload Tasks to load the saved timezone");
  return leaveEditor(() => editTask(id, title));
}
async function editTask(id, title) {
  state.editorTimeZone = state.timeZone;
  const task = id ? (await api("GET", `/tasks/${id}`)).task : null;
  if ($("editor").hidden) state.returnFocus = state.actionFocus;
  state.editing = task;
  state.pendingTag = null;
  activity.reset(task?.id ?? null);
  details.reset(task);
  $("task-form").reset();
  capture.reset();
  show("new-task-extras", !task);
  for (const [name, value] of Object.entries(editorValues(task)))
    $("task-form").elements.namedItem(name).value = value;
  $("editor-heading").textContent = task ? "Task" : "New task";
  show("overview", false);
  show("editor", true);
  show("edit-error", false);
  show("task-extras", false);
  for (const name of ["subtask-title", "tag-name", "comment"]) $(name).value = "";
  markSaved();
  if (!task) $("title").value = title;
  state.focusAfter = $("title");
  if (task) await extras();
  else await capture.loadTags($("task-list").value);
}
function closeEditor() {
  state.editing = null;
  capture.reset();
  show("editor", false);
  show("overview", true);
  render();
  if (state.returnFocus?.isConnected) state.focusAfter = state.returnFocus;
}
async function extras() {
  show("task-extras", true);
  await Promise.all([details.load(state.editing), activity.load()]);
}
function editorValues(task) {
  return {
    title: task?.title ?? "",
    description: task?.description ?? "",
    status: task?.status ?? "todo",
    priority: String(task?.priority ?? ""),
    effort: task?.effort ?? "",
    listId: task?.listId ?? filters.defaultListId(state.lists),
    dueAt: localDay(task?.dueAt, state.editorTimeZone),
    doAt: localDay(task?.doAt, state.editorTimeZone),
    repeat: task?.recurrence?.freq ?? "never"
  };
}
function reconcileEditor(task) {
  const values = editorValues(task);
  const baseline = new Map(JSON.parse(state.baseline));
  for (const [name, value] of Object.entries(values)) {
    const control = $("task-form").elements.namedItem(name);
    // Only untouched controls follow server changes. Keep the latest server value
    // as the baseline even when a local draft wins, so discard detection stays true.
    if (control.value === baseline.get(control.id)) control.value = value;
    baseline.set(control.id, value);
  }
  state.baseline = JSON.stringify([...baseline]);
  state.editing = task;
}
async function refreshDetails() {
  // A child completion can also complete its parent. Re-read it before updating
  // panels; a later form save must not write an obsolete status back over it.
  const current = await Promise.allSettled([api("GET", `/tasks/${state.editing.id}`)]);
  if (current[0].status === "fulfilled") reconcileEditor(current[0].value.task);
  // Even a failed task/overview refresh must not hide independently loaded panels.
  const results = await Promise.allSettled([load(), extras()]);
  const failed = [...current, ...results].find((result) => result.status === "rejected");
  if (failed) throw failed.reason;
}
function manageLists() {
  deleting.close();
  show("overview", false);
  show("lists-editor", true);
  $("list-names").replaceChildren(
    ...state.lists.map((list) =>
      nameRow({
        id: `rename-${list.id}`,
        label: `Rename ${list.name}`,
        value: list.name,
        draft: state.listDrafts.get(list.id),
        colour: listColours(state.lists).get(list.id),
        drafted: (value) =>
          value === null ? state.listDrafts.delete(list.id) : state.listDrafts.set(list.id, value),
        save: async (value) => {
          await api("PATCH", `/tasks/lists/${list.id}`, { name: value });
          state.listDrafts.delete(list.id);
          await load();
          manageLists();
        },
        actions: [
          ["Tags", `Manage tags in ${list.name}`, () => leaveEditor(() => tags.open(list))],
          // The last list always stays.
          ...(state.lists.length > 1
            ? [
                [
                  "Delete",
                  `Delete ${list.name}`,
                  () => leaveEditor(() => deleting.open(list)),
                  `delete-list-${list.id}`
                ]
              ]
            : [])
        ],
        run,
        bindForm
      })
    )
  );
  state.focusAfter = $("list-name");
}
const actions = {
  "retry-new-tags": () => capture.loadTags($("task-list").value),
  "clear-filters": () => {
    search.clear();
    filters.clear();
  },
  "confirm-delete-list": () => deleting.confirm(),
  "keep-list": () => deleting.close(),
  reload: load,
  new: () => openEditor(),
  "close-editor": () => leaveEditor(closeEditor),
  "keep-editing": () => {
    show("discard-draft", false);
    state.leave = null;
    state.focusAfter = !$("tags-editor").hidden
      ? $("manage-tag-name")
      : $("editor").hidden
        ? $("list-name")
        : $("title");
  },
  "discard-changes": async () => {
    // A failed child write may already have persisted the parent and some parts.
    if (capture.started()) await load();
    const leave = state.leave;
    state.leave = null;
    show("discard-draft", false);
    state.listDrafts.clear();
    $("list-name").value = "";
    for (const list of state.lists) {
      const input = $(`rename-${list.id}`);
      if (input) input.value = list.name;
    }
    tags.discard();
    if (leave) await leave();
  },
  "manage-lists": manageLists,
  "close-tags": () =>
    leaveEditor(() => {
      tags.close();
      manageLists();
    }),
  "close-lists": () =>
    leaveEditor(() => {
      show("lists-editor", false);
      show("overview", true);
    }),
  chat: () =>
    client.chat(
      state.editing
        ? `Help me with task ${state.editing.id}: ${state.editing.title}`
        : "Help me plan my tasks"
    )
};
document.querySelectorAll("[data-action]").forEach((node) => {
  const action = actions[node.dataset.action];
  if (action) node.addEventListener("click", () => run(action));
});
$("task-list").addEventListener("change", () => {
  if (!state.editing) void run(() => capture.loadTags($("task-list").value));
});
const popover = $("list-options");
document.addEventListener("click", (event) => {
  // A choice inside the panel can redraw its own row, so test the path and not the live tree.
  if (popover.open && !event.composedPath().includes(popover)) popover.open = false;
});
popover.addEventListener("keydown", (event) => {
  if (event.key !== "Escape" || !popover.open) return;
  popover.open = false;
  popover.querySelector("summary").focus();
});
// Questions keep the keyboard until they are answered. Escape takes the safe answer.
for (const scrim of document.querySelectorAll(".jds-dialog-scrim"))
  scrim.addEventListener("keydown", (event) => {
    const buttons = [...scrim.querySelectorAll("button, select")].filter((node) => !node.disabled);
    if (event.key === "Escape") {
      event.preventDefault();
      scrim.querySelector(".jds-dialog__foot button").click();
    } else if (event.key === "Tab") {
      const edge = event.shiftKey ? buttons[0] : buttons.at(-1);
      if (document.activeElement !== edge) return;
      event.preventDefault();
      (event.shiftKey ? buttons.at(-1) : buttons[0]).focus();
    }
  });
$("view").addEventListener("change", () =>
  run(async () => {
    await api("PATCH", "/tasks/preferences", { defaultView: $("view").value });
    await load();
  })
);
function bindForm(form, action) {
  const save = (event) => {
    event.preventDefault();
    if (form.reportValidity()) void run(action);
  };
  // The opaque package sandbox blocks native form submission before its submit
  // event. Handle submit-button activation (including implicit Enter clicks)
  // directly; all writes still use the authenticated public host bridge.
  form.querySelector('button[type="submit"]').addEventListener("click", save);
  form.addEventListener("submit", save);
}
function submit(id, action) {
  bindForm($(id), action);
}
submit("task-form", async () => {
  const form = Object.fromEntries(new FormData($("task-form")));
  // run() disables controls; FormData omits them, so read the named controls explicitly.
  for (const control of $("task-form").elements)
    if (control.name) form[control.name] = control.value;
  const previous = state.editing;
  const fields = taskFields(
    form,
    previous,
    previous ? undefined : capture.today(),
    state.editorTimeZone
  );
  const response = previous
    ? await api("PATCH", `/tasks/${previous.id}`, fields)
    : await capture.save(fields);
  state.editing = response.task;
  await load();
  closeEditor();
});
submit("subtask-form", async () => {
  await api("POST", "/tasks", {
    title: $("subtask-title").value,
    parentTaskId: state.editing.id,
    listId: state.editing.listId
  });
  $("subtask-title").value = "";
  savedExtra("subtask-title");
  await refreshDetails();
});
submit("tag-form", async () => {
  const name = $("tag-name").value.trim().replace(/^#/, "").toLowerCase();
  if (!state.pendingTag || state.pendingTag.name !== name) {
    state.pendingTag = await findOrCreateTag(api, state.editing.listId, name);
  }
  await api("POST", `/tasks/${state.editing.id}/tags`, { tagId: state.pendingTag.id });
  state.pendingTag = null;
  $("tag-name").value = "";
  savedExtra("tag-name");
  await refreshDetails();
});
submit("list-form", async () => {
  await api("POST", "/tasks/lists", { name: $("list-name").value });
  $("list-name").value = "";
  await load();
  manageLists();
});
void client
  .theme()
  .then((theme) => {
    if (typeof theme?.theme === "string") document.documentElement.dataset.theme = theme.theme;
    if (typeof theme?.colorMode === "string")
      document.documentElement.dataset.colorMode = theme.colorMode;
    // The host passes the signed-in name and the assistant's name along with the theme.
    $("task-assignee").textContent = assigneeLabel(theme?.displayName);
    if (typeof theme?.assistantName === "string") {
      state.assistantName = theme.assistantName;
      if (state.tasks) render();
    }
  })
  .catch(() => {});
window.addEventListener("beforeunload", (event) => {
  if (hasDraft()) {
    event.preventDefault();
    event.returnValue = "";
  }
});
window.addEventListener("pagehide", () => client.dispose(), { once: true });
void run(load);
