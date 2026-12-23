/** Pure rendering for the Memory screen. Every value from the server is escaped here. */
const ESC = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
export const esc = (value) => String(value ?? "").replace(/[&<>"']/g, (c) => ESC[c]);

const SOURCES = {
  chat: "Chat",
  note: "Note",
  task: "Task",
  email: "Email",
  calendar: "Calendar",
  manual: "Added by you"
};
export const KINDS = {
  fact: "Fact",
  preference: "Preference",
  goal: "Goal",
  decision: "Decision",
  constraint: "Constraint",
  relationship: "Relationship"
};
const STATUS = {
  active: ["Active", "forest"],
  stale: ["Stale", "amber"],
  conflicting: ["Conflicting", "amber"],
  superseded: ["Replaced", "neutral"],
  expired: ["Expired", "neutral"],
  rejected: ["Rejected", "neutral"]
};
const icon = (path, size = 16) =>
  `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${path}</svg>`;
const PIN = icon('<path d="M12 17v5M9 3h6l-1 7 3 3H7l3-3z"/>', 14);
const CROSS = icon('<path d="M18 6 6 18M6 6l12 12"/>');
const TICK =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m5 13 4 4L19 7"/></svg>';

/** "Nov 1", with the year when it is not this one. A `day` is a calendar date, so it never shifts. */
export function shortDate(iso, { day = false, now = new Date() } = {}) {
  const date = new Date(iso);
  if (!iso || Number.isNaN(date.getTime())) return "";
  return date.toLocaleDateString("en-US", {
    day: "numeric",
    month: "short",
    ...(date.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }),
    ...(day ? { timeZone: "UTC" } : {})
  });
}
const badge = (text, tone) => `<span class="jds-badge jds-badge--${tone}">${esc(text)}</span>`;
export const sourceName = (fact) => SOURCES[fact.sources?.[0]?.sourceKind] ?? "Unknown";
export const kindName = (fact) => KINDS[fact.recordKind] ?? fact.recordKind;
export const factTitle = (fact) => fact.objectText || fact.predicate || "Memory";
const isLive = (fact) => ["active", "stale", "conflicting"].includes(fact.status);
const isSure = (fact) => fact.confidenceTier === "confirmed";
const line = (...parts) => parts.filter(Boolean).map(esc).join(" · ");

const btn = (label, act, tone = "secondary", { size = "sm", id = "", disabled = false } = {}) =>
  `<button type="button" class="jds-btn jds-btn--${tone}${size ? ` jds-btn--${size}` : ""}" data-act="${act}"${
    id ? ` id="${id}"` : ""
  }${disabled ? " disabled" : ""}>${label}</button>`;
const menuItem = (label, act) =>
  `<button type="button" role="menuitem" tabindex="-1" data-act="${act}">${label}</button>`;
const row = (title, detail, end, attrs = "") =>
  `<li${attrs}><div class="jds-rows__main"><span class="jds-rows__title">${title}</span><span class="jds-rows__detail">${detail}</span></div>${end}</li>`;

/** A row carries a mark only when the memory is not plain, active and confirmed. */
function rowMarks(fact) {
  const [label, tone] = STATUS[fact.status] ?? [fact.status, "neutral"];
  const pin = fact.pinned
    ? `<span class="memory-pin" role="img" aria-label="Pinned" title="Pinned">${PIN}</span>`
    : "";
  const mark =
    fact.status !== "active"
      ? badge(label, tone)
      : isSure(fact)
        ? ""
        : badge("Unconfirmed", "outline");
  return pin || mark ? `<div class="jds-rows__actions">${pin}${mark}</div>` : "";
}

export function factRows(facts) {
  return `<ul class="jds-rows jds-rows--inline">${facts
    .map(
      (fact) =>
        `<li><button type="button" class="jds-rows__main" aria-haspopup="dialog" id="fact-${esc(
          fact.id
        )}" data-fact="${esc(fact.id)}"><span class="jds-rows__title">${esc(
          factTitle(fact)
        )}</span><span class="jds-rows__detail">${line(
          kindName(fact),
          sourceName(fact),
          shortDate(fact.createdAt)
        )}</span></button>${rowMarks(fact)}</li>`
    )
    .join("")}</ul>`;
}

export function historyRows(facts, dismissed) {
  const end = (label, tone) => `<div class="jds-rows__actions">${badge(label, tone)}</div>`;
  const rows = [
    ...facts.map((fact) =>
      row(
        esc(factTitle(fact)),
        line(kindName(fact), shortDate(fact.updatedAt)),
        end(...(STATUS[fact.status] ?? [fact.status, "neutral"]))
      )
    ),
    ...dismissed.map((item) =>
      row(
        esc(item.title),
        line("Suggestion", shortDate(item.createdAt)),
        end(item.status === "suppressed" ? "Never suggest" : "Dismissed", "neutral")
      )
    )
  ];
  return rows.length ? `<ul class="jds-rows jds-rows--inline">${rows.join("")}</ul>` : "";
}

export function reviewRows(items) {
  return `<ul class="jds-rows">${items
    .map((item) =>
      row(
        `${esc(item.title)}${item.titleTruncated ? "&hellip;" : ""}`,
        line(
          KINDS[item.recordKind] ?? "Memory",
          item.provenance === "volunteered" ? "You said this" : "Moss noticed this",
          shortDate(item.createdAt)
        ),
        `<div class="jds-rows__actions">${btn("Never suggest", "suppress", "quiet")}${btn(
          "Dismiss",
          "reject",
          "quiet"
        )}${btn("Accept", "accept")}</div>`,
        ` data-candidate="${esc(item.id)}"`
      )
    )
    .join("")}</ul>`;
}

const field = (id, label, control) =>
  `<label class="jds-field" for="${id}"><span class="jds-label">${label}</span>${control}</label>`;
const input = (id, label, { value = "", type = "text", placeholder = "" } = {}) =>
  field(
    id,
    label,
    `<input class="jds-input" id="${id}" type="${type}" value="${esc(value)}" placeholder="${placeholder}" autocomplete="off">`
  );
const area = (id, label, value = "") =>
  field(id, label, `<textarea class="jds-textarea" id="${id}" rows="3">${esc(value)}</textarea>`);

function dialog({ title, body, foot, error, close = false }) {
  return `<div class="jds-dialog-scrim"><div class="jds-dialog" role="dialog" aria-modal="true" aria-labelledby="memory-dialog-title"><div class="jds-dialog__head"><div class="jds-dialog__heading"><h2 class="jds-dialog__title" id="memory-dialog-title">${title}</h2>${
    close
      ? `<button type="button" class="jds-iconbtn" data-act="close" aria-label="Close">${CROSS}</button>`
      : ""
  }</div></div><div class="jds-dialog__body">${body}${
    error ? `<p class="jds-hint jds-hint--error" role="alert">${esc(error)}</p>` : ""
  }</div><div class="jds-dialog__foot">${foot}</div></div></div>`;
}
const feet = (busy, label, act, tone = "primary", back = "cancel") =>
  `${btn("Cancel", back, "quiet", { size: "", disabled: busy })}${btn(label, act, tone, { size: "", disabled: busy })}`;

function facts(fact) {
  const item = (name, value) => (value ? `<div><dt>${name}</dt><dd>${esc(value)}</dd></div>` : "");
  const [label] = STATUS[fact.status] ?? [fact.status];
  return `<dl class="memory-facts">${item("Kind", kindName(fact))}${item(
    "Source",
    sourceName(fact)
  )}${item("Saved", shortDate(fact.createdAt))}${item(
    "Status",
    isLive(fact) ? `${label}, ${isSure(fact) ? "Confirmed" : "Unconfirmed"}` : label
  )}${item("Valid from", shortDate(fact.validFrom, { day: true }))}${item(
    "Valid to",
    shortDate(fact.validTo, { day: true })
  )}</dl>`;
}

/** The dialog for one memory. `mode` is what the person is doing to it. */
export function detail(fact, mode, { busy = false, error = "" } = {}) {
  if (mode === "correct") {
    return dialog({
      title: "Correct this memory",
      body: `<div class="jds-form">${area("text", "Memory", factTitle(fact))}<div class="memory-pair">${input(
        "from",
        "Valid from",
        { type: "date" }
      )}${input("to", "Valid to", { type: "date" })}</div></div>`,
      foot: feet(busy, "Save", "save-correct"),
      error
    });
  }
  if (mode === "stale") {
    return dialog({
      title: "Mark this memory stale?",
      body: `<div class="jds-form"><p>${esc(factTitle(fact))}</p>${input(
        "stale-from",
        "Stale from",
        {
          type: "date"
        }
      )}</div>`,
      foot: feet(busy, "Mark stale", "save-stale"),
      error
    });
  }
  if (mode === "replace") {
    return dialog({
      title: "Replace this memory",
      body: `<div class="jds-form"><p><s>${esc(factTitle(fact))}</s></p>${area("text", "New memory")}</div>`,
      foot: feet(busy, "Replace", "save-replace"),
      error
    });
  }
  if (mode === "forget") {
    return dialog({
      title: "Forget this memory?",
      body: `<p>${esc(factTitle(fact))}</p>`,
      foot: feet(busy, "Forget", "save-forget", "danger"),
      error
    });
  }
  const more = `<div class="jds-menu jds-menu--chip memory-more"><button type="button" class="jds-btn jds-btn--quiet" data-menu-trigger aria-haspopup="menu" aria-expanded="false">More</button><div class="jds-menu__list jds-menu__list--top" role="menu" aria-label="More" hidden>${menuItem(
    fact.pinned ? "Unpin" : "Pin",
    "pin"
  )}${menuItem(
    "Replace",
    "replace"
  )}${menuItem("Mark stale", "stale")}${menuItem("Forget", "forget")}</div></div>`;
  const size = { size: "", disabled: busy };
  return dialog({
    title: esc(factTitle(fact)),
    body: facts(fact),
    foot: `${more}${
      isSure(fact) ? "" : btn("Confirm", "confirm", "secondary", size)
    }${btn("Correct", "correct", "primary", size)}`,
    error,
    close: true
  });
}

export function addForm({ busy = false, error = "" } = {}) {
  const kinds = Object.entries(KINDS)
    .map(([value, label]) => `<option value="${value}">${label}</option>`)
    .join("");
  return dialog({
    title: "Add a memory",
    body: `<div class="jds-form">${area("text", "What should Moss remember?")}<div class="memory-pair">${field(
      "kind",
      "Kind",
      `<select class="jds-select" id="kind">${kinds}</select>`
    )}${input("about", "About", { placeholder: "Person or thing" })}</div><label class="jds-check"><input type="checkbox" id="pin"><span class="jds-check__box">${TICK}</span>Pin it</label></div>`,
    foot: feet(busy, "Save", "save-add", "primary", "cancel-add"),
    error
  });
}

export const loading = () => '<div class="jds-load" role="status">Loading memories</div>';

const blank = (title, sub, action, role = "") =>
  `<div class="jds-empty"${role}><div class="jds-empty__title">${title}</div>${
    sub ? `<div class="jds-empty__sub">${sub}</div>` : ""
  }${action ? `<div class="jds-empty__actions">${action}</div>` : ""}</div>`;
export const empty = () =>
  blank("No memories yet", "", btn("Add a memory", "add", "primary", { size: "" }));
export const noMatches = () =>
  blank("No matches", "", btn("Clear filters", "clear-filters", "secondary", { size: "" }));
export const nothingToReview = () => blank("Nothing to review");
export const noHistory = () => blank("No history yet");
export const broken = () =>
  blank(
    "Memories could not be loaded",
    "",
    btn("Try again", "retry", "secondary", { size: "" }),
    ' role="alert"'
  );

export function counts(c) {
  const n = (value, label) => (Number(value) > 0 ? `${Number(value)} ${label}` : "");
  return line(`${Number(c.saved) || 0} saved`, n(c.pinned, "pinned"), n(c.stale, "stale"));
}

export function filters(f, c) {
  const pick = (id, label, map, current) =>
    `<select class="jds-select" id="${id}" aria-label="${label}"><option value="">${label}</option>${Object.entries(
      map
    )
      .map(([v, l]) => `<option value="${v}"${v === current ? " selected" : ""}>${l}</option>`)
      .join("")}</select>`;
  return `<div class="jds-toolbar memory-toolbar"><input class="jds-input" id="q" type="search" placeholder="Search memories" aria-label="Search memories" value="${esc(
    f.q
  )}">${pick("f-status", "Status", { active: "Active", stale: "Stale" }, f.status)}${pick(
    "f-kind",
    "Kind",
    KINDS,
    f.recordKind
  )}${pick("f-source", "Source", SOURCES, f.sourceKind)}<div class="jds-toolbar__end"><span class="jds-hint memory-counts">${counts(
    c
  )}</span></div></div>`;
}

export function tabs(tab, pending, admin) {
  const label = { review: "To review", saved: "Saved memories", history: "History" };
  return `<div class="jds-tabbar"><div class="jds-tabs__list" role="tablist" aria-label="Memory">${[
    "review",
    "saved",
    "history"
  ]
    .map(
      (key) =>
        `<button type="button" class="jds-tabs__tab" role="tab" id="tab-${key}" data-tab="${key}" aria-selected="${
          tab === key
        }">${label[key]}${key === "review" && pending > 0 ? ` (${Number(pending)})` : ""}</button>`
    )
    .join("")}</div><div class="jds-tabbar__actions">${
    admin ? btn("Search model", "search-model", "quiet") : ""
  }${btn("Add a memory", "add", "primary", { id: "memory-add" })}</div></div>`;
}

export function pager(page, count, hasMore, total) {
  if (page === 0 && !hasMore) return "";
  const range = `${count ? page * 20 + 1 : 0} to ${page * 20 + count}${total != null ? ` of ${total}` : ""}`;
  return `<div class="jds-stepper memory-pager">${btn("Previous", "prev", "quiet", {
    disabled: page === 0
  })}<span class="jds-stepper__label">${range}</span>${btn("Next", "next", "quiet", {
    disabled: !hasMore
  })}</div>`;
}
