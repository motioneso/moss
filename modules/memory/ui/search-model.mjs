/** Pure rendering for the Search model page. Every value from the server is escaped here. */
import { esc } from "./view.mjs";
import { describe } from "./reembed.mjs";

const CHOICES = [
  ["device", "This server"],
  ["endpoint", "Another address"],
  ["off", "Off"]
];
const TICK =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m5 13 4 4L19 7"/></svg>';

const btn = (label, act, tone, { disabled = false, id = "" } = {}) =>
  `<button type="button" class="jds-btn jds-btn--${tone} jds-btn--sm" data-act="${act}"${
    id ? ` id="${id}"` : ""
  }${disabled ? " disabled" : ""}>${label}</button>`;
const setting = (label, detail, control) =>
  `<div class="jds-setting"><span class="jds-setting__label">${label}${
    detail ? `<span class="jds-setting__detail" role="status">${esc(detail)}</span>` : ""
  }</span>${control ? `<div class="jds-setting__control">${control}</div>` : ""}</div>`;
const hint = (text) =>
  text ? `<p class="jds-hint jds-hint--error" role="alert">${esc(text)}</p>` : "";
const input = (id, label, value, extra = "") =>
  `<label class="jds-field" for="${id}"><span class="jds-label">${label}</span><input class="jds-input" id="${id}" value="${esc(
    value
  )}" autocomplete="off" ${extra}></label>`;

export const saved = (view) => (view.provider === "none" ? "off" : (view.provider ?? "device"));

/** What the model on this server is doing, and the one thing to press about it. */
export function deviceState(device) {
  switch (device?.state) {
    case "ready":
      return { text: "Ready" };
    case "downloading":
      return {
        text: device.waiting
          ? "Waiting to download"
          : `Downloading, ${Number(device.percent) || 0}%`
      };
    case "failed":
      return { text: "The download stopped", button: "Try again" };
    default:
      return { text: "Not downloaded, about 550 MB", button: "Download" };
  }
}

/** The settings request for what is on screen. */
export function change({ choice, form }) {
  if (choice === "device") return { onDevice: true };
  if (choice === "off") return { url: "", model: "" };
  return {
    url: form.url.trim(),
    model: form.model.trim(),
    ...(form.key ? { apiKey: form.key } : {}),
    confirmOffDevice: form.confirm === true
  };
}

/** Saving needs a change and, for an address, the agreement that note text goes there. */
export function canSave({ view, choice, form, busy }) {
  if (busy) return false;
  if (choice !== "endpoint") return choice !== saved(view);
  return Boolean(form.url.trim() && form.model.trim() && form.confirm);
}

function endpoint({ view, form }) {
  return `<div class="jds-form memory-endpoint">${input("url", "Address", form.url, 'type="text" inputmode="url" spellcheck="false"')}${input(
    "model",
    "Model name",
    form.model,
    'type="text" spellcheck="false"'
  )}${input(
    "key",
    "Key",
    form.key,
    `type="password" autocomplete="new-password" placeholder="${view.hasCredential ? "Saved" : "Optional"}"`
  )}<label class="jds-check"><input type="checkbox" id="confirm"${
    form.confirm ? " checked" : ""
  }><span class="jds-check__box">${TICK}</span>Send the text of every account's notes to this address</label></div>`;
}

export function screen(state) {
  const { view, choice, busy } = state;
  const options = CHOICES.map(
    ([key, label]) =>
      `<button type="button" class="jds-segmented__opt${
        choice === key ? " is-active" : ""
      }" id="choice-${key}" data-choice="${key}" aria-pressed="${choice === key}">${label}</button>`
  ).join("");
  const device = deviceState(view.device);
  const onServer = choice === "device" && saved(view) === "device";
  const model = onServer
    ? setting(
        "Model",
        device.text,
        device.button ? btn(device.button, "download", "secondary", { disabled: busy }) : ""
      )
    : "";
  const dirty = choice === "endpoint" || choice !== saved(view);
  const foot = dirty
    ? `<div class="memory-save${choice === "endpoint" ? " memory-save--form" : ""}">${btn(
        busy ? "Saving" : "Save",
        "save",
        "primary",
        {
          id: "save",
          disabled: !canSave(state)
        }
      )}</div>`
    : "";
  const run = describe(state.reembed);
  const notes =
    run || state.reembedError
      ? `<section class="jds-setting-section"><div class="jds-setting-section__head"><h2 class="jds-setting-section__title">Search data</h2></div>${
          run
            ? setting(
                "Saved notes",
                run.text,
                btn(run.button, run.act, "secondary", { disabled: busy })
              )
            : ""
        }${hint(state.reembedError)}</section>`
      : "";
  return `<section class="jds-setting-section">${setting(
    "Runs on",
    "",
    `<div class="jds-segmented" role="group" aria-label="Runs on">${options}</div>`
  )}${model}${choice === "endpoint" ? endpoint(state) : ""}${hint(state.error)}${foot}</section>${notes}`;
}

export const loading = () => '<div class="jds-load" role="status">Loading the search model</div>';
export const unavailable = () =>
  '<div class="jds-empty" role="alert"><div class="jds-empty__title">The search model could not be loaded</div><div class="jds-empty__actions"><button type="button" class="jds-btn jds-btn--secondary" data-act="retry">Try again</button></div></div>';
