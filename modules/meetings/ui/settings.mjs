/* global document */
import { moduleClient } from "./guest-bridge.mjs";
import { meetingsApi } from "./api.mjs";
import { esc } from "./format.mjs";
import { btn, load, select, status, textarea } from "./kit.mjs";
import { devicesSection } from "./devices.mjs";
import { audioOptions, checkVocabulary, languageOptions, savedMode } from "./settings-logic.mjs";

const root = document.getElementById("root");
const client = moduleClient();
const api = meetingsApi(client);
const names = new Intl.DisplayNames(["en"], { type: "language" });
const languages = languageOptions((code) => names.of(code));

const s = {
  prefs: null,
  phase: "loading",
  vocab: "",
  vocabDirty: false,
  busy: false,
  error: "",
  vocabMessage: "",
  vocabError: ""
};

const linked = new URLSearchParams(document.location?.search).get("focus") === "linked";
const devices = devicesSection({ api, draw: () => draw(), linked });

const failedAccess = (error) => error?.status === 401 || error?.status === 403;

async function loadPrefs() {
  s.phase = "loading";
  draw();
  try {
    s.prefs = await api.preferences();
    if (!s.vocabDirty) s.vocab = (s.prefs.transcriptVocabulary ?? []).join("\n");
    s.phase = "ready";
  } catch (error) {
    s.phase = failedAccess(error) ? "denied" : "failed";
  }
  draw();
}

async function save(changes, { vocabulary = false } = {}) {
  if (s.busy) return;
  s.busy = true;
  s.error = "";
  if (vocabulary) {
    s.vocabError = "";
    s.vocabMessage = "";
  }
  draw();
  try {
    s.prefs = await api.putPreferences(changes);
    if (vocabulary) {
      s.vocab = (s.prefs.transcriptVocabulary ?? []).join("\n");
      s.vocabDirty = false;
      s.vocabMessage = changes.transcriptVocabulary.length ? "Saved" : "Cleared";
    }
  } catch {
    const text = "That could not be saved.";
    if (vocabulary) s.vocabError = text;
    else s.error = text;
    s.retry = () => save(changes, { vocabulary });
  }
  s.busy = false;
  draw();
}

function vocabularyProblem() {
  if (!s.prefs) return "";
  try {
    checkVocabulary(s.prefs.transcriptLanguage, s.vocab);
    return "";
  } catch (error) {
    return error.message;
  }
}

const failed = (text) =>
  `<p role="alert" class="jds-hint jds-hint--error">${text} ${btn("Try again", "retry", { variant: "link" })}</p>`;

const row = (id, label, control, { detail = "", stack = true } = {}) =>
  `<div class="jds-setting${stack ? " jds-setting--stack" : ""}"><label class="jds-setting__label" for="${id}">${label}${
    detail ? `<span class="jds-setting__detail">${detail}</span>` : ""
  }</label><div class="jds-setting__control">${control}</div></div>`;

function prefsSection() {
  if (s.phase === "loading")
    return `<section class="jds-setting-section"><div class="jds-setting-section__head"><h2 class="jds-setting-section__title">Recording</h2></div>${load("Loading settings")}</section>`;
  if (s.phase !== "ready")
    return `<section class="jds-setting-section"><div class="jds-setting-section__head"><h2 class="jds-setting-section__title">Recording</h2></div><p role="alert" class="jds-hint jds-hint--error">${
      s.phase === "denied"
        ? "Recording settings are unavailable"
        : `Settings could not be loaded. ${btn("Try again", "reload", { variant: "link" })}`
    }</p></section>`;
  const p = s.prefs;
  const problem = vocabularyProblem();
  const language = [["", "Automatic"], ...languages];
  return `<section class="jds-setting-section"><div class="jds-setting-section__head"><h2 class="jds-setting-section__title">Recording</h2></div>
${row("meeting-settings-audio", "Audio source", select("meeting-settings-audio", audioOptions(p), savedMode(p), { model: "mode", disabled: s.busy }))}
${row("meeting-settings-language", "Transcript language", select("meeting-settings-language", language, p.transcriptLanguage ?? "", { model: "language", disabled: s.busy }))}
<div class="jds-setting"><label class="jds-setting__label" for="meeting-settings-summarize">Summarize when a recording ends</label><label class="jds-setting__control jds-switch"><input type="checkbox" data-in="summarize" id="meeting-settings-summarize"${p.summarizeOnStop ? " checked" : ""}${s.busy ? " disabled" : ""} /><span class="jds-switch__track"><span class="jds-switch__thumb"></span></span></label></div>
${s.error ? failed(esc(s.error)) : ""}</section>
<section class="jds-setting-section"><div class="jds-setting-section__head"><h2 class="jds-setting-section__title">Vocabulary</h2><div class="meetings-head__end">${btn("Clear", "vocab-clear", { variant: "quiet", sm: true, disabled: s.busy || !s.vocab.trim() })}${btn("Save", "vocab-save", { sm: true, disabled: s.busy || !s.vocabDirty || !!problem })}</div></div>
<div class="meetings-vocabulary">${textarea("meeting-settings-vocabulary", s.vocab, { rows: 5, max: 2000, model: "vocab", label: "Vocabulary", placeholder: "Names and terms, one per line", disabled: s.busy })}
${problem ? `<p class="jds-hint jds-hint--error" role="status">${esc(problem)}</p>` : ""}
${s.vocabError ? failed(esc(s.vocabError)) : ""}${s.vocabMessage ? status(esc(s.vocabMessage)) : ""}</div></section>`;
}

function draw() {
  const focused = document.activeElement;
  const active = focused?.id;
  let caret;
  try {
    caret = { start: focused?.selectionStart, end: focused?.selectionEnd };
  } catch {
    caret = null;
  }
  root.innerHTML = `${devices.render()}${prefsSection()}${devices.dialog()}`;
  const wanted = devices.takeFocus();
  const next = wanted
    ? document.getElementById(wanted)
    : active
      ? document.getElementById(active)
      : null;
  if (next) next.focus({ preventScroll: true });
  if (next && caret && typeof caret.start === "number")
    next.setSelectionRange?.(caret.start, caret.end);
  void client.resize(document.documentElement.scrollHeight).catch(() => {});
}

root.addEventListener("click", (event) => {
  const target = event.target.closest?.("[data-act]");
  if (!target || target.disabled) return;
  const act = target.dataset.act;
  if (devices.acts[act]) devices.acts[act](target);
  else if (act === "reload") void loadPrefs();
  else if (act === "retry") void s.retry?.();
  else if (act === "vocab-save") {
    try {
      void save(
        { transcriptVocabulary: checkVocabulary(s.prefs.transcriptLanguage, s.vocab) },
        { vocabulary: true }
      );
    } catch (error) {
      s.vocabError = error.message;
      draw();
    }
  } else if (act === "vocab-clear") void save({ transcriptVocabulary: [] }, { vocabulary: true });
});
root.addEventListener("keydown", (event) => {
  if (event.key === "Escape") devices.escape();
  else if (event.key === "Tab" && devices.isOpen()) {
    const buttons = [...root.querySelectorAll(".jds-dialog button:not(:disabled)")];
    const at = buttons.indexOf(document.activeElement);
    if (buttons.length && (at === -1 || (event.shiftKey ? at === 0 : at === buttons.length - 1))) {
      event.preventDefault();
      buttons[event.shiftKey ? buttons.length - 1 : 0].focus();
    }
  } else if (event.key === "Enter" && event.target.id === "device-name") {
    event.preventDefault();
    devices.submit();
  }
});
root.addEventListener("input", (event) => {
  if (event.target.dataset?.in === "device-name") devices.input("device-name", event.target.value);
  else if (event.target.dataset?.in === "vocab") {
    s.vocab = event.target.value;
    s.vocabDirty = true;
    s.vocabMessage = "";
    s.vocabError = "";
    draw();
  }
});
root.addEventListener("change", (event) => {
  const name = event.target.dataset?.in;
  if (name === "mode") void save({ defaultCaptureMode: event.target.value });
  else if (name === "language") void save({ transcriptLanguage: event.target.value || null });
  else if (name === "summarize") void save({ summarizeOnStop: event.target.checked });
});

void loadPrefs();
void devices.start();
