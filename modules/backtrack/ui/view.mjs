/** Pure rendering and range maths for the Backtrack settings screen. Server text is escaped here. */
const ESC = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
export const esc = (value) => String(value ?? "").replace(/[&<>"']/g, (c) => ESC[c]);

const HOUR_MS = 60 * 60 * 1000;

export const plural = (count, one, many) => `${count} ${count === 1 ? one : many}`;

export function formatBytes(bytes) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function formatReceived(iso, timeZone, now = new Date()) {
  const date = new Date(iso);
  if (!iso || Number.isNaN(date.getTime())) return "Unknown";
  const day = (d) => d.toLocaleDateString("en-CA", { timeZone });
  const time = date.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit", timeZone });
  if (day(date) === day(now)) return `Today ${time}`;
  if (day(date) === day(new Date(now.getTime() - 24 * HOUR_MS))) return `Yesterday ${time}`;
  return `${date.toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric", timeZone })}, ${time}`;
}

/** [from, to) for the last hour. Days come from the server in the account's time zone. */
export const lastHourRange = (now) => ({
  from: new Date(now.getTime() - HOUR_MS).toISOString(),
  to: now.toISOString()
});
/** Whole days from the `YYYY-MM-DD` day `today` back to `chosen`; undefined for a bad or future day. */
export function daysBack(today, chosen) {
  const parse = (text) => {
    const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text ?? "");
    if (!m) return undefined;
    const at = Date.UTC(+m[1], +m[2] - 1, +m[3]);
    return new Date(at).getUTCDate() === +m[3] ? at : undefined;
  };
  const [t, c] = [parse(today), parse(chosen)];
  if (t === undefined || c === undefined || c > t) return undefined;
  return Math.round((t - c) / 86400000);
}
export const formatDay = (fromIso, timeZone) =>
  new Date(fromIso).toLocaleDateString(undefined, {
    weekday: "long",
    month: "long",
    day: "numeric",
    timeZone
  });

const problem = (text) => `<p class="jds-hint jds-hint--error" role="alert">${esc(text)}</p>`;
const hint = (text) => `<p class="jds-hint" role="status">${esc(text)}</p>`;
const button = (tone, label, act, extra = "") =>
  `<button type="button" class="jds-btn jds-btn--${tone} jds-btn--sm" data-act="${act}"${extra}>${esc(label)}</button>`;
const group = (title, body) =>
  `<section class="jds-setting-section"><div class="jds-setting-section__head"><h2 class="jds-setting-section__title">${esc(title)}</h2></div>${body}</section>`;
const row = (name, detail, control) =>
  `<div class="jds-setting"><span class="jds-setting__label">${esc(name)}${
    detail ? `<span class="jds-setting__detail">${esc(detail)}</span>` : ""
  }</span><div class="jds-setting__control">${control}</div></div>`;
const empty = (title, sub, action = "", role = "") =>
  `<div class="jds-empty"${role ? ` role="${role}"` : ""}><div class="jds-empty__title">${esc(title)}</div>${
    sub ? `<div class="jds-empty__sub">${esc(sub)}</div>` : ""
  }${action ? `<div class="jds-empty__actions">${action}</div>` : ""}</div>`;

export const loading = () => `<div class="jds-load" role="status">Loading Backtrack</div>`;
export const broken = () =>
  empty("Backtrack couldn't load", "", button("secondary", "Try again", "retry"), "alert");
export const noMac = () =>
  empty("No Mac is linked", "Link Trail Marker on your Mac, then turn Backtrack on there.");

/** What each Delete button asks before it deletes. */
export function confirmation(kind, data, range) {
  if (kind === "hour") {
    return {
      title: "Delete the last hour?",
      description: "This removes what Backtrack kept from the last hour. It can't be undone.",
      action: "Delete the last hour"
    };
  }
  if (kind === "today") {
    return {
      title: "Delete today?",
      description: "This removes what Backtrack kept since midnight today. It can't be undone.",
      action: "Delete today"
    };
  }
  if (kind === "day") {
    return {
      title: `Delete ${formatDay(range.from, range.timezone)}?`,
      description:
        "This removes what Backtrack kept on that day, midnight to midnight. It can't be undone.",
      action: "Delete the day"
    };
  }
  return {
    title: "Delete all of Backtrack?",
    description: `This removes the ${plural(data.days, "day", "days")} of text Moss has kept. It can't be undone. Backtrack keeps recording from now on unless you turn it off.`,
    action: "Delete everything"
  };
}

function confirmDialog(confirming) {
  if (!confirming) return "";
  return `<div class="jds-dialog-scrim"><div class="jds-dialog bt-dialog" role="alertdialog" aria-modal="true" aria-labelledby="bt-confirm-title" aria-describedby="bt-confirm-desc"><div class="jds-dialog__head"><div class="jds-dialog__heading"><div class="jds-dialog__title" id="bt-confirm-title">${esc(
    confirming.title
  )}</div></div></div><div class="jds-dialog__body"><p id="bt-confirm-desc">${esc(confirming.description)}</p></div><div class="jds-dialog__foot"><button type="button" class="jds-btn jds-btn--quiet" data-act="cancel" id="bt-cancel">Cancel</button><button type="button" class="jds-btn jds-btn--danger" data-act="confirm" id="bt-confirm">${esc(
    confirming.action
  )}</button></div></div></div>`;
}

function outcome(ui) {
  if (ui.deleteFailed) return problem("Backtrack couldn't delete that. Try again.");
  if (!ui.result) return "";
  return hint(
    ui.result.deleted === 0
      ? "Nothing was kept in that time"
      : `Deleted ${plural(ui.result.deleted, "stored segment", "stored segments")}`
  );
}

function deleteGroup(ui) {
  const off = ui.pending ? " disabled" : "";
  const dayOff = ui.pending || ui.tz.state !== "ready" ? " disabled" : "";
  const badDay = daysBack(ui.tz.date, ui.day) === undefined ? " disabled" : dayOff;
  const recent = `${button("secondary", "Last hour", "hour", off)}${button("secondary", "Today", "today", dayOff)}${button(
    "secondary",
    "Another day",
    "choose",
    `${dayOff} aria-expanded="${ui.choosingDay}"`
  )}`;
  const dayRow = ui.choosingDay
    ? row(
        "Day to delete",
        "",
        `<input type="date" class="jds-input" id="bt-day" aria-label="Day to delete" max="${esc(ui.tz.date ?? "")}" value="${esc(ui.day)}">${button("danger", "Delete day", "day", badDay)}`
      )
    : "";
  const zone =
    ui.tz.state === "failed"
      ? row(
          "Your time zone couldn't load",
          "Deleting by day is off",
          button("secondary", "Try again", "retry-tz")
        )
      : "";
  return group(
    "Delete",
    `${row("Recent", "", recent)}${dayRow}${zone}${row("All history", "", button("danger", "Delete everything", "all", off))}${outcome(ui)}`
  );
}

/** The whole screen for a loaded status. `ui` holds the screen's local state. */
export function screen(data, ui) {
  const hasHistory = data.days > 0 || data.bytes > 0;
  if (data.storage === "off") {
    const off = empty("Backtrack isn't available", "Your admin hasn't turned its storage on.");
    return hasHistory ? `${off}${deleteGroup(ui)}${confirmDialog(ui.confirming)}` : off;
  }
  if (data.macs === 0 && !hasHistory) return noMac();
  const state = data.macs === 0 ? "No Mac is linked" : `${plural(data.macs, "Mac", "Macs")} linked`;
  const sw = `<label class="jds-switch"><input type="checkbox" id="bt-recording" aria-label="Recording"${
    data.paused ? "" : " checked"
  }${ui.pausing ? " disabled" : ""}><span class="jds-switch__track"><span class="jds-switch__thumb"></span></span></label>`;
  const recording = group(
    "Recording",
    `${row("Record from your Macs", data.paused ? `Paused, ${state}` : state, sw)}${
      ui.pauseFailed ? problem("Recording couldn't change. Try again.") : ""
    }`
  );
  const kept = group(
    "Kept",
    `${row("Days", "Each day is deleted after 37 days", esc(plural(data.days, "day", "days")))}${row(
      "Size",
      "",
      esc(formatBytes(data.bytes))
    )}${
      data.lastReceivedAt
        ? row(
            "Last received",
            "",
            esc(formatReceived(data.lastReceivedAt, ui.tz.timezone ?? undefined, ui.now()))
          )
        : ""
    }`
  );
  return `${recording}${kept}${deleteGroup(ui)}${confirmDialog(ui.confirming)}`;
}
