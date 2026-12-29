/* global document */
import { moduleClient } from "./guest-bridge.mjs";
import { memoryApi } from "./api.mjs";
import { bindMenus } from "./menu.mjs";
import * as v from "./view.mjs";

const client = moduleClient();
const api = memoryApi(client);
const root = document.getElementById("root");

const state = {
  tab: "saved",
  phase: "loading",
  facts: [],
  counts: { saved: 0, active: 0, stale: 0, pinned: 0, pending: 0 },
  cursors: [null],
  page: 0,
  hasMore: false,
  nextCursor: null,
  filters: { q: "", status: "", recordKind: "", sourceKind: "" },
  selected: null,
  mode: "view",
  adding: false,
  candidates: [],
  candidateCursor: null,
  candidateMore: false,
  dismissed: [],
  note: "",
  admin: false,
  busy: false
};

const FAILURES = new Map([
  [404, "That memory is gone. The list has been refreshed."],
  [409, "That change conflicts with something already saved."]
]);

const selectedFact = () => state.facts.find((f) => f.id === state.selected) ?? null;

async function loadFacts() {
  const cursor = state.cursors[state.page];
  const params = { limit: 20, cursor, ...state.filters };
  if (state.tab === "history") {
    const [found, gone] = await Promise.all([
      api.facts({ ...params, view: "history", status: "", recordKind: "", sourceKind: "", q: "" }),
      api.candidates({ view: "history" })
    ]);
    Object.assign(state, {
      facts: found.items,
      counts: found.counts,
      hasMore: found.hasMore,
      nextCursor: found.nextCursor,
      dismissed: gone.items
    });
    return;
  }
  const found = await api.facts({ ...params, view: "saved" });
  Object.assign(state, {
    facts: found.items,
    counts: found.counts,
    hasMore: found.hasMore,
    nextCursor: found.nextCursor
  });
  if (!selectedFact()) state.selected = null;
}

async function loadCandidates(more) {
  const found = await api.candidates({
    view: "pending",
    cursor: more ? state.candidateCursor : undefined
  });
  state.candidates = more ? [...state.candidates, ...found.items] : found.items;
  state.candidateCursor = found.nextCursor;
  state.candidateMore = found.hasMore;
  state.counts = { ...state.counts, pending: found.total };
}

async function load({ keepPage = false } = {}) {
  state.phase = "loading";
  state.note = "";
  draw();
  try {
    if (!keepPage) {
      state.cursors = [null];
      state.page = 0;
    }
    if (state.tab === "review") {
      const found = await api.facts({ limit: 1, view: "saved" });
      state.counts = found.counts;
      await loadCandidates(false);
    } else {
      await loadFacts();
    }
    state.phase = "ready";
  } catch {
    state.phase = "broken";
  }
  draw();
}

const inDialog = () => state.adding || Boolean(selectedFact());

function content() {
  if (state.phase === "loading") return v.loading();
  if (state.phase === "broken") return v.broken();
  if (state.tab === "review") {
    if (!state.candidates.length) return v.nothingToReview();
    const more = state.candidateMore
      ? '<div class="memory-pager"><button type="button" class="jds-btn jds-btn--secondary jds-btn--sm" data-act="more">Show more</button></div>'
      : "";
    return `${v.reviewRows(state.candidates)}${more}`;
  }
  if (state.tab === "history") {
    return v.historyRows(state.facts, state.dismissed) || v.noHistory();
  }
  if (!state.facts.length) return filtered() ? v.noMatches() : v.empty();
  return `${v.factRows(state.facts)}${v.pager(
    state.page,
    state.facts.length,
    state.hasMore,
    filtered() ? null : state.counts.saved
  )}`;
}

const filtered = () => Object.values(state.filters).some(Boolean);

function body() {
  const bare = state.phase === "ready" && !state.facts.length && !filtered();
  const toolbar =
    state.tab === "saved" && state.phase !== "broken" && !bare
      ? v.filters(state.filters, state.counts)
      : "";
  const note =
    state.note && !inDialog()
      ? `<p class="jds-hint jds-hint--error" role="alert">${v.esc(state.note)}</p>`
      : "";
  const shown = { busy: state.busy, error: state.note };
  const open = state.adding
    ? v.addForm(shown)
    : selectedFact()
      ? v.detail(selectedFact(), state.mode, shown)
      : "";
  return `${v.tabs(state.tab, state.counts.pending, state.admin)}${toolbar}${note}<div>${content()}</div>${open}`;
}

let opened = "";
let returnTo = null;
let lastAct = "";
const FIELDS = ["text", "from", "to", "stale-from", "kind", "about"];

function draw() {
  const active = document.activeElement;
  const focus = active?.id;
  if (active?.dataset?.act) lastAct = active.dataset.act;
  const caret = focus === "q" ? active.selectionStart : null;
  const typed = FIELDS.map((id) => [id, document.getElementById(id)?.value]);
  const pinned = document.getElementById("pin")?.checked;
  root.innerHTML = body();
  const now = state.adding ? "add" : state.selected ? `${state.selected}:${state.mode}` : "";
  const box = root.querySelector(".jds-dialog");
  if (box && now === opened) {
    for (const [id, value] of typed) {
      const field = document.getElementById(id);
      if (field && value !== undefined) field.value = value;
    }
    const pin = document.getElementById("pin");
    if (pin && pinned !== undefined) pin.checked = pinned;
  }
  if (box && now !== opened) {
    if (!opened) returnTo = focus || null;
    (box.querySelector("textarea, input") ?? box.querySelector("button"))?.focus();
  } else if (!box && opened) {
    document.getElementById(returnTo)?.focus();
  } else if (focus) {
    const field = document.getElementById(focus);
    field?.focus();
    if (field && caret != null) field.setSelectionRange(caret, caret);
  }
  // The buttons a dialog redraws lose focus with their old elements, so it stays in the dialog.
  if (box && !box.contains(document.activeElement)) {
    const buttons = [...box.querySelectorAll("button:not(:disabled):not([role='menuitem'])")];
    (buttons.find((button) => button.dataset.act === lastAct) ?? buttons[0])?.focus();
  }
  opened = box ? now : "";
  void client.resize(document.documentElement.scrollHeight).catch(() => {});
}

function fail(error, gone) {
  state.note =
    error?.status === 409 && error.detail
      ? error.detail
      : error?.status === 404 && gone
        ? gone
        : (FAILURES.get(error?.status) ?? "That could not be saved. Try again.");
}

async function act(work, { reload = true, gone } = {}) {
  if (state.busy) return;
  state.busy = true;
  state.note = "";
  draw();
  try {
    await work();
    state.mode = "view";
    state.adding = false;
    state.busy = false;
    if (reload) await load({ keepPage: true });
  } catch (error) {
    if (error?.status === 404) await load({ keepPage: true });
    fail(error, gone);
    state.busy = false;
    draw();
  }
}

const value = (id) => document.getElementById(id)?.value.trim() ?? "";
const dateOrNull = (text) => {
  if (!text) return null;
  const date = new Date(text);
  return Number.isNaN(date.getTime()) ? undefined : date.toISOString();
};

const actions = {
  add: () => {
    state.note = "";
    state.adding = true;
    draw();
  },
  "cancel-add": () => {
    state.note = "";
    state.adding = false;
    draw();
  },
  cancel: () => {
    state.note = "";
    state.mode = "view";
    draw();
  },
  close: () => {
    state.note = "";
    state.selected = null;
    state.mode = "view";
    draw();
  },
  retry: () => void load({ keepPage: true }),
  "clear-filters": () => {
    state.filters = { q: "", status: "", recordKind: "", sourceKind: "" };
    void load();
  },
  "search-model": () => void client.navigate("/settings/memory/search-model").catch(() => {}),
  correct: () => ((state.mode = "correct"), draw()),
  stale: () => ((state.mode = "stale"), draw()),
  replace: () => ((state.mode = "replace"), draw()),
  forget: () => ((state.mode = "forget"), draw()),
  pin: () => {
    const fact = selectedFact();
    return act(() => api.pin(fact.id, !fact.pinned));
  },
  confirm: () => act(() => api.confirm(state.selected)),
  "save-forget": () =>
    act(async () => {
      await api.forget(state.selected);
      state.selected = null;
    }),
  "save-correct": () => {
    const text = value("text");
    const [from, to] = [dateOrNull(value("from")), dateOrNull(value("to"))];
    if (!text || from === undefined || to === undefined) {
      state.note = "Enter the memory.";
      return draw();
    }
    return act(async () => {
      const saved = await api.correct(state.selected, text);
      state.selected = null;
      if (from || to) await api.patch(saved.fact.id, { validFrom: from, validTo: to });
    });
  },
  "save-stale": () => {
    const at = dateOrNull(value("stale-from"));
    return act(async () => {
      await api.markStale(state.selected);
      if (at) await api.patch(state.selected, { staleAt: at });
    });
  },
  "save-replace": () => {
    const text = value("text");
    const old = selectedFact();
    if (!text) {
      state.note = "Enter the new memory.";
      return draw();
    }
    return act(async () => {
      await api.remember({
        subjectEntityId: old.subjectEntityId,
        predicate: old.predicate,
        objectText: text,
        recordKind: old.recordKind,
        confidence: 1,
        provenance: "confirmed",
        importance: old.importance,
        pinned: old.pinned,
        source: {
          sourceKind: "manual",
          sourceRef: "memory-screen",
          sourceLabel: "Added by you",
          excerpt: text
        }
      });
      await api.supersede(old.id, null);
      state.selected = null;
    });
  },
  "save-add": () => {
    const text = value("text");
    if (!text) {
      state.note = "Enter what Moss should remember.";
      return draw();
    }
    const kind = value("kind") || "fact";
    const about = value("about");
    const pinned = document.getElementById("pin")?.checked === true;
    state.tab = "saved";
    return act(async () => {
      await api.add({
        text,
        recordKind: kind,
        pinned,
        ...(about ? { about } : {})
      });
    });
  },
  prev: () => {
    state.page -= 1;
    return load({ keepPage: true });
  },
  next: () => {
    state.cursors[state.page + 1] = state.nextCursor;
    state.page += 1;
    return load({ keepPage: true });
  },
  more: () => void loadCandidates(true).then(draw)
};

root.addEventListener("click", (event) => {
  const target = event.target.closest("[data-act],[data-tab],[data-fact]");
  if (!target) return;
  if (target.dataset.tab) {
    state.tab = target.dataset.tab;
    state.adding = false;
    state.selected = null;
    void load();
  } else if (target.dataset.fact) {
    state.selected = target.dataset.fact;
    state.mode = "view";
    state.note = "";
    draw();
  } else if (["accept", "reject", "suppress"].includes(target.dataset.act)) {
    const id = target.closest("[data-candidate]")?.dataset.candidate;
    if (id) void decide(id, target.dataset.act);
  } else if (target.dataset.act in actions) {
    void actions[target.dataset.act]();
  }
});

async function decide(id, action) {
  await act(() => api.decide(id, action, {}), {
    reload: false,
    gone: "That suggestion was already handled. The list has been refreshed."
  });
  if (state.note) return;
  if (action === "accept") await load({ keepPage: true });
  else decideDone(id);
}

function decideDone(id) {
  state.candidates = state.candidates.filter((c) => c.id !== id);
  state.counts = { ...state.counts, pending: Math.max(0, state.counts.pending - 1) };
  draw();
}

let timer = null;
root.addEventListener("input", (event) => {
  if (event.target.id === "q") {
    clearTimeout(timer);
    timer = setTimeout(() => {
      state.filters.q = event.target.value.trim();
      void load();
    }, 300);
  }
});
root.addEventListener("change", (event) => {
  const map = { "f-status": "status", "f-kind": "recordKind", "f-source": "sourceKind" };
  if (map[event.target.id]) {
    state.filters[map[event.target.id]] = event.target.value;
    void load();
  }
});
// The menu hears Escape first, so it closes before the dialog around it does.
bindMenus(root);
root.addEventListener("keydown", (event) => {
  const box = root.querySelector(".jds-dialog");
  if (!box || event.defaultPrevented) return;
  if (event.key === "Escape") {
    if (state.busy) return;
    actions[state.adding ? "cancel-add" : state.mode === "view" ? "close" : "cancel"]();
  } else if (event.key === "Tab") {
    const stops = [
      ...box.querySelectorAll("button:not(:disabled), input, select, textarea")
    ].filter((item) => item.tabIndex >= 0 && !item.closest("[hidden]"));
    const edge = event.shiftKey ? stops[0] : stops.at(-1);
    if (document.activeElement !== edge) return;
    event.preventDefault();
    (event.shiftKey ? stops.at(-1) : stops[0]).focus();
  }
});

async function loadAdmin() {
  try {
    state.admin = (await client.theme()).isAdmin === true;
  } catch {
    return;
  }
  if (state.admin) draw();
}
void load().then(loadAdmin);
