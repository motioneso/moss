/* global document */
import { clockText, moduleClient } from "./guest-bridge.mjs";
import { briefingsApi } from "./api.mjs";
import {
  EVENING_SECTION_NAMES,
  delayedEmail,
  findDefinition,
  monthDay,
  parseFreshness,
  readEditorial,
  replyPrompt,
  splitHeadline,
  staleNames,
  targetTimeFor,
  timeText
} from "./view.mjs";
import {
  actionRowsHtml,
  catchUpHtml,
  earlierHtml,
  esc,
  newsBlock,
  renderMarkdown,
  sourcesHtml,
  sportsBlock
} from "./parts.mjs";

const client = moduleClient();
const api = briefingsApi(client);
const root = document.getElementById("root");
const locale = navigator.language || undefined;

const state = {
  phase: "loading",
  kind: "morning",
  definitions: [],
  runs: [],
  detail: null,
  selectedRunId: null,
  expanded: false,
  retrying: false,
  retryError: false
};

let pollTimer = null;

const longDate = (value) =>
  new Date(value).toLocaleDateString(locale, { weekday: "long", month: "long", day: "numeric" });

const emptyShape = (title, sub, action = "", role = "status") =>
  `<div class="jds-empty${role === "alert" ? "" : " jds-empty--page"}" role="${role}"><div class="jds-empty__title">${esc(title)}</div>${sub ? `<div class="jds-empty__sub">${esc(sub)}</div>` : ""}${action ? `<div class="jds-empty__actions">${action}</div>` : ""}</div>`;

const button = (id, label, attributes = "") =>
  `<button type="button" class="jds-btn jds-btn--secondary" id="${id}"${attributes}>${label}</button>`;

/** The report beside its sources and the earlier briefings. */
function reportHtml(detail, evening) {
  const run = detail.run;
  const now = Date.now();
  const meta = run.sourceMetadata ?? {};
  const head = splitHeadline(run.summaryText ?? "");
  const freshness = parseFreshness(meta);
  const delayed = delayedEmail(freshness);
  const stale = freshness ? staleNames(freshness, delayed ? ["email"] : []) : [];
  const payload = run.structuredPayload ?? {};
  const notes = [
    detail.plan?.status === "changed" ? "Your plan has changed since this briefing." : "",
    delayed
      ? `Email last updated ${monthDay(delayed.asOf, locale)} at ${timeText(delayed.asOf, locale)}.`
      : "",
    stale.length ? `More than a day old: ${stale.join(", ")}.` : ""
  ].filter(Boolean);
  return `<div class="jds-today">
    <div class="jds-today__main" data-briefing-surface="${evening ? "evening-read" : "automatic-read"}">
      <article class="briefing-report">
        <p class="jds-hint">${esc(longDate(run.createdAt))}, ${esc(timeText(run.createdAt, locale))}</p>
        ${head.headline ? `<h1 class="jds-report-title">${esc(head.headline)}</h1>` : ""}
        ${head.rest ? renderMarkdown(head.rest, evening ? EVENING_SECTION_NAMES : []) : ""}
        ${notes.length ? `<div class="jds-note jds-note--practical" role="note">${notes.map((note) => `<p>${esc(note)}</p>`).join("")}</div>` : ""}
      </article>
      ${actionRowsHtml(payload.actionRows, now, locale)}
      ${catchUpHtml(payload.catchUp, now, locale, state.expanded)}
      ${newsBlock(readEditorial(meta, "news"))}
      ${sportsBlock(readEditorial(meta, "sports"), locale)}
    </div>
    <aside class="jds-today__rail">
      ${sourcesHtml(freshness, meta)}
      ${earlierHtml(state.runs, state.selectedRunId, locale)}
    </aside></div>`;
}

function bodyHtml() {
  const evening = state.kind === "evening";
  const name = evening ? "evening briefing" : "morning briefing";
  const definition = findDefinition(state.definitions, state.kind);
  if (!definition) return emptyShape(`No ${name} yet`, "Set its time in Briefings settings.");
  const detail = state.detail;
  if (!detail && state.runs.length === 0 && state.phase !== "failed") {
    return definition.enabled
      ? emptyShape(
          `Your first ${name} arrives at ${clockText(targetTimeFor(definition, state.kind))}`
        )
      : emptyShape(`Your ${name} is off`, "Turn it on in Briefings settings.");
  }
  if (detail?.state === "ready" && detail.run?.status === "succeeded") {
    return reportHtml(detail, evening);
  }
  const failed =
    state.phase === "failed" || detail?.state === "failed" || detail?.state === "ready";
  if (!failed) return `<div class="jds-load" role="status">Preparing your ${name}</div>`;
  return emptyShape(
    `Your ${name} could not be prepared`,
    state.retryError ? "That could not be started. Try again." : "",
    button("retry", "Try again", state.retrying ? " disabled" : ""),
    "alert"
  );
}

function render() {
  if (state.phase === "loading") {
    root.innerHTML = `<div class="jds-load" role="status">Loading your briefing</div>`;
    return;
  }
  if (state.phase === "error") {
    root.innerHTML = emptyShape(
      "Your briefing could not be loaded",
      "",
      button("retry-load", "Try again"),
      "alert"
    );
    document.getElementById("retry-load").onclick = load;
    return;
  }
  const tab = (kind, label) =>
    `<button type="button" role="tab" class="jds-tabs__tab" aria-selected="${state.kind === kind}" data-kind="${kind}">${label}</button>`;
  root.innerHTML = `
  <div class="jds-tabbar"><div class="jds-tabs__list" role="tablist" aria-label="Briefings">${tab("morning", "Morning")}${tab("evening", "Evening")}</div></div>
  <div role="tabpanel" class="briefing-body">${bodyHtml()}</div>`;
  wire();
  client.resize?.(document.documentElement.scrollHeight).catch?.(() => {});
}

function wire() {
  for (const b of root.querySelectorAll("[data-kind]"))
    b.onclick = () => switchKind(b.dataset.kind);
  for (const b of root.querySelectorAll("[data-go]")) {
    b.onclick = () => client.navigate(b.dataset.go).catch(() => {});
  }
  for (const b of root.querySelectorAll("[data-reply]")) {
    b.onclick = () => client.chat(replyPrompt(b.dataset.reply)).catch(() => {});
  }
  for (const b of root.querySelectorAll("[data-run]")) b.onclick = () => openRun(b.dataset.run);
  const more = document.getElementById("catchup-more");
  if (more) {
    more.onclick = () => {
      state.expanded = true;
      render();
    };
  }
  const retry = document.getElementById("retry");
  if (retry) retry.onclick = retryRun;
}

function stopPoll() {
  if (pollTimer) clearTimeout(pollTimer);
  pollTimer = null;
}

async function openRun(runId, jobId) {
  stopPoll();
  const definition = findDefinition(state.definitions, state.kind);
  state.selectedRunId = runId;
  state.phase = "ready";
  try {
    state.detail = await api.run(definition.id, runId, jobId);
    if (state.detail.state !== "ready" && state.detail.state !== "failed") {
      pollTimer = setTimeout(() => openRun(runId, jobId), 1000);
    }
  } catch {
    state.detail = null;
    state.phase = "failed";
  }
  render();
}

async function loadKind() {
  const kind = state.kind;
  stopPoll();
  state.detail = null;
  state.runs = [];
  state.selectedRunId = null;
  state.retryError = false;
  state.phase = "ready";
  const definition = findDefinition(state.definitions, state.kind);
  if (!definition) return render();
  try {
    const found = await api.runs(definition.id);
    if (state.kind !== kind) return;
    state.runs = found.runs ?? [];
  } catch {
    if (state.kind !== kind) return;
    state.phase = "error";
    return render();
  }
  const latest = state.runs.find((r) => r.status === "succeeded") ?? state.runs[0];
  if (latest) await openRun(latest.id);
  else render();
}

async function switchKind(kind) {
  if (kind === state.kind) return;
  state.kind = kind;
  render();
  await loadKind();
}

async function retryRun() {
  const definition = findDefinition(state.definitions, state.kind);
  if (!definition || state.retrying) return;
  state.retrying = true;
  state.retryError = false;
  render();
  try {
    const started = await api.start(definition.id, crypto.randomUUID());
    state.retrying = false;
    state.phase = "ready";
    await openRun(started.runId, started.jobId);
    return;
  } catch {
    state.retryError = true;
  }
  state.retrying = false;
  render();
}

async function load() {
  state.phase = "loading";
  render();
  try {
    const data = await api.definitions();
    state.definitions = data.definitions ?? [];
  } catch {
    state.phase = "error";
    return render();
  }
  await loadKind();
}

load();
