import { esc } from "./format.mjs";

/** Small markup helpers for the shared Park Press components. */
export const chevron =
  '<svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6"><path d="m6 9 6 6 6-6"/></svg>';
const cross =
  '<svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6"><path d="M6 6l12 12M18 6 6 18"/></svg>';
const tick =
  '<svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4"><path d="m5 12 5 5 9-10"/></svg>';

export function btn(label, act, opts = {}) {
  const {
    variant = "primary",
    sm = false,
    disabled = false,
    data = "",
    id = "",
    start = false
  } = opts;
  return `<button type="button" class="jds-btn jds-btn--${variant}${sm ? " jds-btn--sm" : ""}${start ? " jds-dialog__foot-start" : ""}" data-act="${act}"${id ? ` id="${id}"` : ""}${data ? ` ${data}` : ""}${disabled ? " disabled" : ""}>${label}</button>`;
}

export const caption = (text, attrs = "") => `<p class="jds-caption"${attrs}>${text}</p>`;

export const badge = (text, { tone = "", outline = false } = {}) =>
  `<span class="jds-badge ${outline ? "jds-badge--outline" : `jds-badge--${tone || "neutral"}`}">${text}</span>`;

export function indicator(status, label, live = false) {
  return `<span class="jds-indicator jds-indicator--${status}${live ? " jds-indicator--live" : ""}"><span class="jds-indicator__dot"></span><span>${label}</span></span>`;
}

export function sectionHead(title, { meta, actions, level = 2 } = {}) {
  return `<div class="jds-section-head jds-section-head--center jds-section-head--rule"><h${level} class="jds-section-head__title">${title}</h${level}>${
    meta ? `<span class="jds-section-head__meta">${meta}</span>` : ""
  }${actions ? `<span class="mls-head-actions">${actions}</span>` : ""}</div>`;
}

export function masthead({ eyebrow, title, lede, aside }) {
  return `<header class="jds-masthead jds-masthead--field jds-masthead--compact"><div class="jds-masthead__row"><div class="jds-masthead__main">${
    eyebrow ? `<p class="jds-masthead__eyebrow">${eyebrow}</p>` : ""
  }<h1 class="jds-masthead__title"><span>${title}</span></h1>${
    lede ? `<p class="jds-masthead__lede">${lede}</p>` : ""
  }</div>${aside ? `<div class="jds-masthead__aside">${aside}</div>` : ""}</div></header>`;
}

/** Underline tabs that switch the areas, with the area's own actions on the same row. */
export function tabBar(label, options, value, actions = "") {
  return `<div class="jds-tabbar"><nav class="jds-tabs__list" aria-label="${esc(label)}">${options
    .map(
      ([v, text]) =>
        `<button type="button" class="jds-tabs__tab" data-act="tab" data-tab="${v}"${v === value ? ' aria-current="page"' : ""}>${text}</button>`
    )
    .join("")}</nav>${actions ? `<div class="jds-tabbar__actions">${actions}</div>` : ""}</div>`;
}

export const loading = (text) => `<div class="jds-load" role="status">${text}</div>`;

/** Controls behind one button. The id keeps the panel open across redraws. */
export function popover(
  id,
  label,
  panel,
  { menu = false, start = false, hint: name = label } = {}
) {
  return `<details class="jds-popover${start ? " jds-popover--start" : ""}" data-keep="${esc(id)}"><summary class="jds-btn jds-btn--quiet jds-btn--sm" aria-label="${esc(name)}">${label}</summary><div class="jds-popover__panel${menu ? " jds-popover__panel--menu" : ""}">${panel}</div></details>`;
}

const arrow = (d) =>
  `<svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6"><path d="${d}"/></svg>`;

export function stepper(label, { prev, next, prevName, nextName, nextOff = false }) {
  return `<div class="jds-stepper"><button type="button" class="jds-iconbtn" data-act="${prev}" aria-label="${prevName}">${arrow("m15 6-6 6 6 6")}</button><span class="jds-stepper__label" aria-live="polite">${esc(label)}</span><button type="button" class="jds-iconbtn" data-act="${next}" aria-label="${nextName}"${nextOff ? " disabled" : ""}>${arrow("m9 6 6 6-6 6")}</button></div>`;
}

export function segmented(label, options, value, { act, data = "", disabled = false }) {
  return `<div class="jds-segmented" role="group" aria-label="${esc(label)}">${options
    .map(
      ([v, text]) =>
        `<button type="button" class="jds-segmented__opt" aria-pressed="${v === value}" data-act="${act}" data-to="${v}"${data ? ` ${data}` : ""}${disabled ? " disabled" : ""}>${text}</button>`
    )
    .join("")}</div>`;
}

export function recovery(title, message, action = "", role = "alert") {
  return `<div class="jds-recovery" role="${role}"><div><div class="jds-recovery__title">${title}</div>${
    message ? `<div class="jds-recovery__msg">${message}</div>` : ""
  }${action ? `<div class="jds-recovery__actions">${action}</div>` : ""}</div></div>`;
}

/** `page` is for a screen with nothing else on it. */
export function empty(title, sub, actions = "", page = false) {
  return `<div class="jds-empty${page ? " jds-empty--page" : ""}"><div class="jds-empty__title">${title}</div>${
    sub ? `<div class="jds-empty__sub">${sub}</div>` : ""
  }${actions ? `<div class="jds-empty__actions">${actions}</div>` : ""}</div>`;
}

export function field(id, label, control) {
  return `<div class="jds-field"><label class="jds-label" for="${id}">${label}</label>${control}</div>`;
}

export function input(id, value, opts = {}) {
  const { type = "text", label = "", placeholder = "", extra = "", cls = "" } = opts;
  return `<input id="${id}" type="${type}" class="jds-input${cls ? ` ${cls}` : ""}" data-in="${id}" value="${esc(value)}"${
    label ? ` aria-label="${esc(label)}"` : ""
  }${placeholder ? ` placeholder="${esc(placeholder)}"` : ""}${extra ? ` ${extra}` : ""} />`;
}

export function select(id, options, value, opts = {}) {
  const { label = "", disabled = false, model = id } = opts;
  return `<span class="jds-selectwrap"><select id="${id}" class="jds-select" data-in="${model}"${
    label ? ` aria-label="${esc(label)}"` : ""
  }${disabled ? " disabled" : ""}>${options
    .map(
      ([v, text]) =>
        `<option value="${esc(v)}"${String(v) === String(value) ? " selected" : ""}>${esc(text)}</option>`
    )
    .join("")}</select></span>`;
}

export function checkbox(label, checked, act, data = "", disabled = false, text = "") {
  return `<label class="jds-check jds-checkbox"><input type="checkbox" aria-label="${esc(label)}" data-act="${act}"${
    data ? ` ${data}` : ""
  }${checked ? " checked" : ""}${disabled ? " disabled" : ""} /><span class="jds-check__box" aria-hidden="true">${tick}</span>${text ? `<span>${text}</span>` : ""}</label>`;
}

/** A confirm is a question with two answers, so it has no close button. */
export function dialog({ id, title, body, footer, closeAct = "dialog-close", confirm = false }) {
  return `<div class="jds-dialog-scrim" data-scrim="${closeAct}"><div class="jds-dialog" role="dialog" aria-modal="true" aria-labelledby="${id}-title" tabindex="-1" id="${id}"><div class="jds-dialog__head"><div class="jds-dialog__heading"><div class="jds-dialog__title" id="${id}-title">${title}</div>${confirm ? "" : `<button type="button" class="jds-iconbtn" aria-label="Close" data-act="${closeAct}">${cross}</button>`}</div></div><div class="jds-dialog__body">${body}</div>${
    footer ? `<div class="jds-dialog__foot">${footer}</div>` : ""
  }</div></div>`;
}

export const avatar = (name) => {
  const initials = name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((part) => part[0].toUpperCase())
    .join("");
  return `<span class="jds-avatar" aria-hidden="true">${esc(initials || "?")}</span>`;
};

export const eyebrow = (text) => `<span class="jds-eyebrow jds-eyebrow--strong">${text}</span>`;

export const hint = (text) => `<p class="jds-hint jds-hint--error" role="alert">${esc(text)}</p>`;

export const backLink = `<button type="button" class="jds-btn jds-btn--quiet jds-btn--sm mls-back" data-act="back">${arrow("m15 6-6 6 6 6")}Plan</button>`;

/** The row above a page that opens from the plan: the way back, then the page's own action. */
export const subBar = (action = "") => `<div class="mls-subbar">${backLink}${action}</div>`;

const starPath = "m12 3.6 2.6 5.3 5.8.8-4.2 4.1 1 5.8-5.2-2.8-5.2 2.8 1-5.8L3.6 9.7l5.8-.8z";
export const star = (on) =>
  `<svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="${on ? "currentColor" : "none"}" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"><path d="${starPath}"/></svg>`;
export const heart = (on) =>
  `<svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="${on ? "currentColor" : "none"}" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"><path d="M12 20s-7.5-4.6-7.5-10.2A4.3 4.3 0 0 1 12 7.2a4.3 4.3 0 0 1 7.5 2.6C19.5 15.4 12 20 12 20z"/></svg>`;

/** A button that shows only a picture. */
export function iconBtn(icon, act, { name, pressed, disabled = false, data = "" }) {
  return `<button type="button" class="jds-iconbtn" data-act="${act}" aria-label="${esc(name)}"${pressed === undefined ? "" : ` aria-pressed="${pressed}"`}${data ? ` ${data}` : ""}${disabled ? " disabled" : ""}>${icon}</button>`;
}
