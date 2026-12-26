import { esc, meetingDate, meetingLength } from "./format.mjs";
import { btn, empty, input, load, select } from "./kit.mjs";
import { randomKey } from "./format.mjs";

const PAGE_SIZE = 30;

/** Meetings home: search box, type filter and the table of meetings. */
export function homeScreen(ctx) {
  const { api, draw, go } = ctx;
  const s = {
    query: "",
    typeId: "",
    types: { state: "loading", list: [] },
    list: { phase: "loading", items: [], next: null, moreBusy: false },
    searching: false,
    mac: "loading",
    creating: "idle",
    createKey: null
  };
  let timer = null;
  let seq = 0;

  async function loadTypes() {
    s.types = { state: "loading", list: [] };
    try {
      const reply = await api.recordingTypes();
      s.types = { state: "ready", list: reply.types ?? [] };
    } catch {
      s.types = { state: "failed", list: [] };
    }
    draw();
  }

  async function search(more = false) {
    const mine = ++seq;
    s.moreFailed = false;
    if (more) s.list.moreBusy = true;
    else {
      s.list = { ...s.list, phase: s.list.items.length ? "ready" : "loading" };
      s.searching = true;
    }
    draw();
    try {
      const body = { query: s.query.trim(), filter: "all", limit: PAGE_SIZE };
      if (s.typeId) body.typeId = s.typeId;
      if (more && s.list.next) body.before = s.list.next;
      const page = await api.search(body);
      if (mine !== seq) return;
      s.list = {
        phase: "ready",
        items: more ? [...s.list.items, ...page.meetings] : page.meetings,
        next: page.nextCursor ?? null,
        moreBusy: false
      };
    } catch (error) {
      if (mine !== seq) return;
      const phase =
        error?.status === 401 || error?.status === 403
          ? "denied"
          : error?.status === 400
            ? "toolong"
            : "failed";
      if (more && s.list.items.length) {
        // Keep the rows already loaded and let the person try the next page again.
        s.list = { ...s.list, moreBusy: false };
        s.moreFailed = true;
      } else {
        s.list = { phase, items: [], next: null, moreBusy: false };
      }
    }
    s.searching = false;
    draw();
  }

  // A Mac counts as linked only when the host lists at least one paired device.
  async function loadLink() {
    try {
      const reply = await api.devices();
      s.macLinked = Array.isArray(reply?.devices) && reply.devices.length > 0;
      s.mac = "ready";
    } catch (error) {
      s.mac = error?.status === 401 || error?.status === 403 ? "denied" : "unavailable";
      // Only a refusal means no Mac. Any other failure leaves History visible.
      s.macLinked = error?.status === 401 || error?.status === 403 ? false : undefined;
    }
    draw();
  }

  async function create() {
    if (s.creating === "creating") return;
    s.createKey ??= randomKey();
    s.creating = "creating";
    draw();
    try {
      const reply = await api.createRecord({ requestKey: s.createKey, title: "Untitled meeting" });
      s.creating = "idle";
      s.createKey = null;
      go({ view: "record", id: reply.meeting.id });
    } catch {
      s.creating = "failed";
      draw();
    }
  }

  function toolbar(filters) {
    const { types } = s;
    const opening = s.creating === "creating";
    return `<div class="jds-toolbar">${
      filters
        ? `<div class="meetings-search">${input("meeting-history-search", s.query, { type: "search", max: 256, placeholder: "Search meetings", label: "Search meetings", model: "query" })}</div><div class="meetings-type">${select("meeting-history-type", [["", "All types"], ...types.list.map((t) => [t.id, t.name])], s.typeId, { model: "typeId", label: "Recording type", disabled: types.state !== "ready" })}</div>`
        : ""
    }<div class="jds-toolbar__end">${
      s.macLinked
        ? `${filters ? btn("Add recording", "add", { variant: "secondary" }) : ""}${btn(opening ? "Opening" : "New meeting", "new", { disabled: opening })}`
        : btn("Add recording", "add")
    }</div></div>`;
  }

  function notices() {
    const line = (text, action, label) =>
      `<p role="alert" class="jds-hint jds-hint--error">${text} ${btn(label, action, { variant: "link" })}</p>`;
    return [
      s.mac === "unavailable"
        ? line("Your Mac could not be reached.", "mac-retry", "Try again")
        : "",
      s.creating === "failed"
        ? line("The new meeting could not be opened.", "new", "Try again")
        : "",
      s.types.state === "failed"
        ? line("Recording types could not be loaded.", "types-retry", "Try again")
        : ""
    ].join("");
  }

  function table(items) {
    const { types } = s;
    const typeOf = (m) => {
      const id = m.recording?.typeId;
      return id ? (types.list.find((t) => t.id === id)?.name ?? id) : "";
    };
    const sideOf = (m) =>
      m.recording?.side ? (m.recording.side === "personal" ? "Personal" : "Work") : "";
    const lengthOf = (m) =>
      m.capture?.durationMs == null ? "" : meetingLength(m.capture.durationMs);
    const typed = items.some((m) => typeOf(m) || sideOf(m));
    const timed = items.some((m) => lengthOf(m));
    const rows = items
      .map((m) => {
        const date = meetingDate(m.date.at);
        const kind = [typeOf(m), sideOf(m)].filter(Boolean);
        const detail = [date, ...kind, lengthOf(m)].filter(Boolean).map(esc).join(" · ");
        return `<tr><td><button type="button" class="jds-table__rowlink" data-act="open" data-id="${esc(m.id)}">${esc(m.title)}</button><p class="jds-table__sub meetings-table__detail">${detail}</p></td>${
          typed
            ? `<td class="meetings-table__type">${kind.map((k) => `<span class="jds-badge jds-badge--neutral">${esc(k)}</span>`).join("")}</td>`
            : ""
        }${timed ? `<td class="jds-table__num">${lengthOf(m)}</td>` : ""}<td class="jds-table__num">${esc(date)}</td></tr>`;
      })
      .join("");
    return `<table class="jds-table meetings-table"><thead><tr><th scope="col">Meeting</th>${
      typed ? '<th scope="col" class="meetings-table__type">Type</th>' : ""
    }${timed ? '<th scope="col" class="jds-table__num">Length</th>' : ""}<th scope="col" class="jds-table__num">Date</th></tr></thead><tbody>${rows}</tbody></table>`;
  }

  function content() {
    const { list } = s;
    if (list.phase === "loading" || s.searching) return load("Loading meetings");
    if (list.phase !== "ready")
      return empty(
        list.phase === "toolong" ? "That search is too long" : "Meetings could not be loaded",
        "",
        btn("Try again", "history-retry", { variant: "secondary" }),
        "alert"
      );
    if (!list.items.length)
      return s.query.trim() || s.typeId
        ? empty("No meetings match")
        : empty(
            "Nothing on the record yet",
            "",
            `${btn("Add recording", "add")}${s.macLinked ? "" : btn("Link a device", "devices", { variant: "secondary" })}`,
            "",
            true
          );
    return `${table(list.items)}${
      s.moreFailed
        ? '<p role="alert" class="jds-hint jds-hint--error">Older meetings could not be loaded.</p>'
        : ""
    }${
      list.next
        ? `<div class="meetings-more">${btn(list.moreBusy ? "Loading" : "Show older", "more", { variant: "secondary", disabled: list.moreBusy })}</div>`
        : ""
    }`;
  }

  function render() {
    const { list } = s;
    const filters =
      list.phase !== "ready" || s.searching || list.items.length || !!s.query.trim() || !!s.typeId;
    const bar = filters || s.macLinked ? toolbar(filters) : "";
    return `${bar}${list.phase === "ready" ? notices() : ""}<section class="meetings-section" aria-label="Your meetings">${content()}</section>`;
  }

  return {
    start() {
      void loadLink();
      if (s.types.state !== "ready") void loadTypes();
      void search();
    },
    render,
    input(name, value) {
      if (name === "query") {
        s.query = value;
        clearTimeout(timer);
        timer = setTimeout(() => void search(), 250);
      } else if (name === "typeId") {
        s.typeId = value;
        void search();
      }
    },
    acts: {
      add: () => go({ view: "manual" }),
      new: () => void create(),
      "mac-retry": () => void loadLink(),
      devices: () => ctx.navigate("/settings/meetings"),
      open: (el) => go({ view: "record", id: el.dataset.id }),
      more: () => void search(true),
      "history-retry": () => void search(),
      "types-retry": () => void loadTypes()
    }
  };
}
