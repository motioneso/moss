// The check-in dialog: the feelings wheel beside the questions it leads to.
import {
  EMOTIONS,
  MOOD_BAND_LABELS,
  coreLabel,
  emoVars,
  emotion as findEmotion,
  moodBand,
  moodIndex
} from "./core.mjs";
import { button, chip, choices, dialogHtml, esc, signed } from "./html.mjs";

function pol(cx, cy, r, deg) {
  const a = ((deg - 90) * Math.PI) / 180;
  return [cx + r * Math.cos(a), cy + r * Math.sin(a)];
}
function sector(cx, cy, ri, ro, a0, a1) {
  const [x0o, y0o] = pol(cx, cy, ro, a0);
  const [x1o, y1o] = pol(cx, cy, ro, a1);
  const [x0i, y0i] = pol(cx, cy, ri, a0);
  const [x1i, y1i] = pol(cx, cy, ri, a1);
  const large = a1 - a0 > 180 ? 1 : 0;
  return `M${x0o} ${y0o} A${ro} ${ro} 0 ${large} 1 ${x1o} ${y1o} L${x1i} ${y1i} A${ri} ${ri} 0 ${large} 0 ${x0i} ${y0i} Z`;
}

const CORES = EMOTIONS.map((e) => ({ value: e.core, label: coreLabel(e.core) }));

/** The wheel on a wide screen and the same six feelings as chips on a phone. CSS shows one. */
export function dial(value) {
  const [cx, cy, ri, ro, pad] = [150, 150, 88, 140, 1.6];
  const n = EMOTIONS.length;
  const segs = EMOTIONS.map((e, i) => {
    const a0 = i * (360 / n) + pad;
    const a1 = (i + 1) * (360 / n) - pad;
    const [lx, ly] = pol(cx, cy, (ri + ro) / 2, (a0 + a1) / 2);
    const on = value === e.core;
    return `<g class="wl-wheel__seg${on ? " is-on" : ""}" role="radio" tabindex="0" aria-checked="${on}" aria-label="${coreLabel(e.core)}" data-act="pick-core" data-core="${e.core}" style="${emoVars(e.core)};--em-on:var(--wellness-${e.core}-on-tint)"><path d="${sector(cx, cy, ri, ro, a0, a1)}"/><text x="${lx}" y="${ly + 4.5}" text-anchor="middle">${coreLabel(e.core)}</text></g>`;
  }).join("");
  return `<div class="wl-wheel" role="radiogroup" aria-label="Core feeling"><svg viewBox="0 0 300 300">${segs}</svg><div class="wl-wheel__hub" aria-hidden="true">${value ? coreLabel(value) : "How do<br>you feel?"}</div></div>
    ${choices("checkin-core", "Core feeling", CORES, value, { vars: emoVars, className: "wl-choices--cores" })}`;
}

export function searchHits(query) {
  const q = query.trim().toLowerCase();
  if (!q) return [];
  const hits = [];
  for (const e of EMOTIONS) {
    if (coreLabel(e.core).toLowerCase().includes(q))
      hits.push({ core: e.core, label: coreLabel(e.core), isCore: true });
    for (const f of e.feelings)
      if (f.label.toLowerCase().includes(q))
        hits.push({ core: e.core, label: f.label, isCore: false });
  }
  return hits.slice(0, 8);
}

export const orderedSensations = (emotion, feeling) => {
  const e = findEmotion(emotion);
  const out = [];
  e.feelings.find((f) => f.label === feeling)?.sensations.forEach((s) => out.push(s));
  e.feelings.forEach((f) =>
    f.sensations.forEach((s) => {
      if (!out.includes(s)) out.push(s);
    })
  );
  return out;
};

const question = (text, end = "", attrs = "") =>
  `<div class="wl-question"><h3${attrs}>${text}</h3>${end ? `<span>${end}</span>` : ""}</div>`;

function detailFields(m) {
  const v = moodIndex(m.emotion, m.intensity);
  const chips = orderedSensations(m.emotion, m.feeling)
    .map((s) => chip(s, m.sensations.includes(s), "sensation", { value: s }))
    .join("");
  return `<div class="wl-step">${question("Where do you feel it?", "", ' tabindex="-1" data-reveal')}<div class="jds-chiprow">${chips}</div></div>
    <div class="wl-step">${question("How strong is it?", `${signed(v)}, ${esc((MOOD_BAND_LABELS[moodBand(v)] ?? "").toLowerCase())}`)}${choices(
      "checkin-intensity",
      "Strength",
      [1, 2, 3, 4, 5].map((n) => ({ value: String(n), label: String(n) })),
      String(m.intensity),
      { className: "wl-choices--scale" }
    )}<div class="wl-scale"><span>Barely there</span><span>Overwhelming</span></div></div>
    <div class="wl-step">${question("Note")}<textarea class="jds-textarea" rows="3" aria-label="Note" data-field="note" placeholder="Optional">${esc(m.note)}</textarea></div>`;
}

export function checkinModalHtml(m) {
  const feelings = m.emotion
    ? `<div class="wl-step">${question("Which fits best?", "", m.feeling ? "" : ' tabindex="-1" data-reveal')}${choices(
        "checkin-feeling",
        `Kinds of ${coreLabel(m.emotion)}`,
        findEmotion(m.emotion).feelings.map((f) => ({ value: f.label, label: f.label })),
        m.feeling
      )}</div>`
    : "";
  const body = `<div class="wl-checkin${m.emotion ? "" : " is-start"}"><div class="wl-checkin__wheel">${dial(m.emotion)}</div><div class="wl-checkin__steps" style="${emoVars(m.emotion)}">
    <div class="wl-find"><input type="search" class="jds-input" aria-label="Search feelings" placeholder="Search feelings" value="${esc(m.search)}" autocomplete="off" data-field="search"><div class="wl-find__results" data-results hidden></div></div>
    ${feelings}${m.emotion && m.feeling ? detailFields(m) : ""}</div></div>`;
  const footer = `${m.failed ? `<span class="wl-footerror" role="alert">That could not be saved. Try again.</span>` : ""}
    ${button("Cancel", { act: "modal-close", variant: "quiet", disabled: m.saving, size: "md" })}
    ${button(m.saving ? "Saving" : m.editing ? "Save changes" : "Save check-in", { act: "checkin-save", variant: "primary", size: "md", disabled: !(m.emotion && m.feeling) || m.saving })}`;
  return dialogHtml({
    title: m.editing ? "Edit check-in" : "Check in",
    className: "jds-dialog--scroll-body wl-dialog--checkin",
    body,
    footer,
    closeLabel: "Close check-in",
    closeDisabled: m.saving
  });
}

export function resultsHtml(query) {
  return searchHits(query)
    .map(
      (hit, i) =>
        `<button type="button" class="wl-find__item" data-act="pick-hit" data-i="${i}"><span class="wl-dot" style="${emoVars(hit.core)}"></span>${esc(hit.label)}${hit.isCore ? "" : `<span class="jds-caption">${coreLabel(hit.core)}</span>`}</button>`
    )
    .join("");
}

export function newCheckinState({ initial, seed }) {
  return initial
    ? {
        editing: true,
        emotion: initial.feelingCore,
        feeling: initial.feelingSecondary ?? "",
        sensations: [...(initial.sensations ?? [])],
        intensity: initial.intensity ?? 3,
        note: initial.note ?? "",
        search: "",
        saving: false,
        failed: false
      }
    : {
        editing: false,
        emotion: seed ?? null,
        feeling: null,
        sensations: [],
        intensity: 3,
        note: "",
        search: "",
        saving: false,
        failed: false
      };
}

/** The request body for a save. A new check-in also says it came from the wheel. */
export function checkinBody(m) {
  const body = {
    feelingCore: m.emotion,
    feelingSecondary: m.feeling || null,
    feelingTertiary: null,
    sensations: m.sensations,
    intensity: m.intensity,
    note: m.note.trim() || null
  };
  return m.editing ? body : { ...body, identifiedVia: "wheel" };
}
