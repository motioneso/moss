import { esc } from "./format.mjs";

/** Small markup helpers for the shared Park Press components. */
export const chevron =
  '<svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6"><path d="m6 9 6 6 6-6"/></svg>';

export function btn(label, act, opts = {}) {
  const {
    variant = "primary",
    sm = false,
    disabled = false,
    data = "",
    id = "",
    type = "button"
  } = opts;
  return `<button type="${type}" class="jds-btn jds-btn--${variant}${sm ? " jds-btn--sm" : ""}" data-act="${act}"${id ? ` id="${id}"` : ""}${data ? ` ${data}` : ""}${disabled ? " disabled" : ""}>${label}</button>`;
}

export const hint = (text, extra = "") => `<p class="jds-hint"${extra}>${text}</p>`;
export const status = (text) => `<p role="status" class="jds-hint">${text}</p>`;
export const alertHint = (text) => `<p role="alert" class="jds-hint jds-hint--error">${text}</p>`;
/** What is on its way, where the content will appear. */
export const load = (text = "Loading") => `<div class="jds-load" role="status">${text}</div>`;
export const note = (text) => `<div class="jds-note jds-note--practical">${text}</div>`;

export function sectionHead(title, action = "") {
  return `<div class="jds-section-head jds-section-head--center jds-section-head--rule"><h2 class="jds-section-head__title">${title}</h2>${action}</div>`;
}

/** A page title with the way back in front of it and its actions at the end. */
export function pageHead(title, { back, action = "", end = "", disabled = false } = {}) {
  return `<header class="meetings-head"><button type="button" class="jds-iconbtn meetings-head__back" aria-label="${back}" data-act="back"${disabled ? " disabled" : ""}><svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M19 12H5m7 7-7-7 7-7"/></svg></button><div class="meetings-head__main">${title}</div>${action ? `<div class="meetings-head__action">${action}</div>` : ""}${end}</header>`;
}

export function field(id, label, control, extra = "") {
  return `<div class="jds-field"><label class="jds-label" for="${id}">${label}</label>${control}${extra}</div>`;
}

export function input(id, value, opts = {}) {
  const {
    type = "text",
    max,
    placeholder = "",
    label = "",
    model = id,
    described = "",
    disabled = false
  } = opts;
  return `<input id="${id}" type="${type}" class="jds-input meetings-input" data-in="${model}" value="${esc(value)}"${
    max ? ` maxlength="${max}"` : ""
  }${placeholder ? ` placeholder="${esc(placeholder)}"` : ""}${label ? ` aria-label="${esc(label)}"` : ""}${
    described ? ` aria-describedby="${described}"` : ""
  }${disabled ? " disabled" : ""} />`;
}

export function textarea(id, value, opts = {}) {
  const {
    rows,
    max,
    placeholder = "",
    label = "",
    readonly = false,
    cls = "",
    model = id,
    disabled = false
  } = opts;
  return `<textarea id="${id}" class="jds-textarea meetings-input${cls ? ` ${cls}` : ""}" data-in="${model}"${
    rows ? ` rows="${rows}"` : ""
  }${max ? ` maxlength="${max}"` : ""}${placeholder ? ` placeholder="${esc(placeholder)}"` : ""}${
    label ? ` aria-label="${esc(label)}"` : ""
  }${readonly ? " readonly" : ""}${disabled ? " disabled" : ""}>${esc(value)}</textarea>`;
}

export function select(id, options, value, opts = {}) {
  const { model = id, disabled = false, label = "" } = opts;
  return `<span class="jds-selectwrap"><select id="${id}" class="jds-select" data-in="${model}"${
    label ? ` aria-label="${esc(label)}"` : ""
  }${disabled ? " disabled" : ""}>${options
    .map(
      ([v, label]) =>
        `<option value="${esc(v)}"${String(v) === String(value) ? " selected" : ""}>${esc(label)}</option>`
    )
    .join("")}</select></span>`;
}

/** `page` is for a screen with nothing else on it. */
export function empty(title, sub, actions = "", role = "", page = false) {
  return `<div class="jds-empty${page ? " jds-empty--page" : ""}"${role ? ` role="${role}"` : ""}><p class="jds-empty__title">${title}</p>${
    sub ? `<p class="jds-empty__sub">${sub}</p>` : ""
  }${actions ? `<div class="jds-empty__actions">${actions}</div>` : ""}</div>`;
}

/** A popup menu. Open state lives in the caller's state, so it survives a redraw. */
export function menu(id, triggerLabel, triggerContent, items, open, { chip = false } = {}) {
  const trigger = `<button type="button" id="${id}-trigger" class="${
    chip ? `jds-btn jds-btn--chip${open ? " jds-btn--active" : ""}` : "jds-menu__trigger"
  }" aria-label="${esc(triggerLabel)}" aria-expanded="${open}" aria-haspopup="menu"${
    open ? ` aria-controls="${id}-list"` : ""
  } data-act="menu-toggle" data-menu="${id}">${triggerContent}${chip ? chevron : ""}</button>`;
  const list = open
    ? `<div id="${id}-list" class="jds-menu__list" role="menu" aria-label="${esc(triggerLabel)}">${items
        .map(
          (i) =>
            `<button type="button" role="${i.checked === undefined ? "menuitem" : "menuitemcheckbox"}"${
              i.checked === undefined ? "" : ` aria-checked="${i.checked}"`
            } tabindex="-1" data-act="${i.act}" data-menu="${id}"${i.data ? ` ${i.data}` : ""}${
              i.disabled ? " disabled" : ""
            }>${i.label}</button>`
        )
        .join("")}</div>`
    : "";
  return `<div class="jds-menu${chip ? " jds-menu--chip" : ""}" data-menu-root="${id}">${trigger}${list}</div>`;
}
