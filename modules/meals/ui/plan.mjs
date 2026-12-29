/* global document */
import { noticeFor } from "./api.mjs";
import {
  dateRange,
  esc,
  isChecking,
  isWriting,
  PANTRY_LABEL,
  PAUSE_TEXT,
  plural,
  todayIso,
  tonight
} from "./format.mjs";
import {
  btn,
  caption,
  dialog,
  empty,
  field,
  input,
  loading,
  masthead,
  popover,
  recovery
} from "./kit.mjs";
import { daySection, planSafety } from "./plan-day.mjs";

const POLL_MS = 4000;
/** A Safety check that takes this many reads is refreshed at the slower pace. */
const QUICK_CHECK_READS = 30;
const SLOW_POLL_MS = 60000;

/** The Plan area: tonight's dinner, then the plan day by day as Moss writes it. */
export function planScreen(ctx) {
  const s = {
    kind: "loading",
    plan: null,
    busy: false,
    failed: null,
    dialog: null,
    quickMeal: null,
    quickMinutes: "15",
    ui: { oneOffSlot: {}, oneOffMember: {} },
    notice: null
  };
  let timer = null;
  let checkReads = 0;

  async function load(polled = false) {
    checkReads = polled ? checkReads + 1 : 0;
    try {
      const result = await ctx.api.read("meals.plan.current", { date: todayIso() });
      if (result.plan === null) {
        s.kind = "empty";
        s.plan = null;
      } else {
        s.kind = "ready";
        s.plan = result.plan;
      }
    } catch {
      if (s.kind !== "ready") s.kind = "error";
    }
    ctx.draw();
    schedule();
  }

  function schedule() {
    clearTimeout(timer);
    const writing = s.kind === "ready" && isWriting(s.plan);
    if (writing) checkReads = 0;
    if (writing || (s.kind === "ready" && isChecking(s.plan))) {
      timer = setTimeout(
        () => {
          if (document.visibilityState === "visible" && ctx.current() === "plan") void load(true);
          else schedule();
        },
        checkReads > QUICK_CHECK_READS ? SLOW_POLL_MS : POLL_MS
      );
    }
  }

  async function run(tool, params, { confirmed = false, keepFailure = false } = {}) {
    if (s.busy) return null;
    s.busy = true;
    s.failed = null;
    ctx.draw();
    const outcome = await ctx.api.write(tool, params, { confirmed });
    s.busy = false;
    s.failed = noticeFor(outcome);
    if (keepFailure && outcome.kind === "succeeded") s.failed = null;
    await load();
    return outcome;
  }

  const control = (input) => run("meals.plan.control", { planId: s.plan.planId, ...input });
  const dayOf = (el) => el.dataset.day;

  const acts = {
    swap: async (el) => {
      const outcome = await run("meals.meal.swap", {
        mealId: el.dataset.meal,
        action: "request_choices"
      });
      if (outcome?.kind === "succeeded") ctx.go({ view: "swap", id: el.dataset.meal });
    },
    move: (el) => ctx.go({ view: "move", id: el.dataset.meal }),
    eaters: (el) => ctx.go({ view: "eaters", id: el.dataset.meal }),
    text: (el) => ctx.go({ view: "text", id: el.dataset.meal }),
    "new-plan": () => ctx.go({ view: "new" }),
    "open-recipe": (el) => ctx.go({ view: "recipe", id: el.dataset.meal }),
    lock: (el) => run("meals.meal.edit", { mealId: el.dataset.meal, action: "lock" }),
    unlock: (el) => run("meals.meal.edit", { mealId: el.dataset.meal, action: "unlock" }),
    "regen-meal": (el) => control({ action: "regenerate", mealId: el.dataset.meal }),
    "regen-day": (el) => control({ action: "regenerate", dayId: dayOf(el) }),
    "retry-day": (el) => control({ action: "retry_day", dayId: dayOf(el) }),
    stop: () => control({ action: "stop" }),
    resume: () => control({ action: "resume" }),
    "delete-plan": () => {
      s.dialog = "delete";
      ctx.draw();
    },
    "confirm-delete": () => {
      s.dialog = null;
      return run("meals.plan.delete", { planId: s.plan.planId }, { confirmed: true });
    },
    sharing: (el) =>
      run("meals.day.edit", {
        dayId: dayOf(el),
        action: "set_sharing",
        slotName: el.dataset.slot,
        sharing: el.dataset.to
      }),
    "one-off": (el) => {
      const day = dayOf(el);
      const plan = s.plan.days.find((d) => d.dayId === day);
      const slots = [...new Set(plan.meals.map((m) => m.slotName))];
      const people = [...new Set(plan.meals.flatMap((m) => m.eaters.map((e) => e.memberId)))];
      return run("meals.day.edit", {
        dayId: day,
        action: "add_one_off",
        slotName: s.ui.oneOffSlot[day] ?? slots[0] ?? "dinner",
        memberId: s.ui.oneOffMember[day] ?? people[0] ?? ""
      });
    },
    "ask-moss": () => ctx.chat("Plan my meals for the next week"),
    "open-regen": () => {
      s.dialog = "regen";
      ctx.draw();
    },
    "open-replan": () => {
      s.dialog = "replan";
      ctx.draw();
    },
    "quick-swap": (el) => {
      s.quickMeal = el.dataset.meal;
      s.quickMinutes = "15";
      s.dialog = "quick";
      ctx.draw();
    },
    "dialog-close": () => {
      s.dialog = null;
      ctx.draw();
    },
    "confirm-regen": () => {
      s.dialog = null;
      return control({ action: "regenerate" });
    },
    "confirm-replan": () => {
      s.dialog = null;
      return control({
        action: "replan",
        timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone
      });
    },
    "confirm-quick": async () => {
      const maxMinutes = Number(s.quickMinutes);
      if (!Number.isInteger(maxMinutes) || maxMinutes < 5 || maxMinutes > 240) {
        s.failed = "Quick swap needs a time between 5 and 240 minutes.";
        ctx.draw();
        return;
      }
      const mealId = s.quickMeal;
      s.dialog = null;
      s.quickMeal = null;
      await run("meals.meal.swap", { mealId, action: "quick", maxMinutes });
    }
  };

  function input_(name, value) {
    if (name === "quick-minutes") s.quickMinutes = value;
    else if (name.startsWith("limit:"))
      void run("meals.day.edit", {
        dayId: name.slice(6),
        action: "set_cook_limit",
        minutes: value === "" ? null : Number(value)
      });
    else if (name.startsWith("slot:")) {
      s.ui.oneOffSlot[name.slice(5)] = value;
      ctx.draw();
    } else if (name.startsWith("who:")) {
      s.ui.oneOffMember[name.slice(4)] = value;
      ctx.draw();
    }
  }

  function render() {
    if (s.kind === "loading") return loading("Loading your plan");
    if (s.kind === "error") {
      return empty(
        "Your plan could not be loaded",
        "",
        btn("Try again", "retry-load", { variant: "secondary" })
      );
    }
    if (s.kind === "empty") {
      return `${empty("Plan your first week", "", `${btn("Plan with Moss", "ask-moss")}${btn("Start a plan", "new-plan", { variant: "secondary" })}`, true)}${
        s.notice ? caption(esc(s.notice), ' role="status"') : ""
      }`;
    }
    return plan();
  }

  function actions() {
    if (s.kind !== "ready" || isWriting(s.plan)) return "";
    const p = s.plan;
    const item = (label, act) => btn(label, act, { variant: "quiet", sm: true, disabled: s.busy });
    const menu = `${p.days.some((d) => d.date >= todayIso()) ? item("Re-plan the rest", "open-replan") : ""}${
      p.replaceable > 0 ? item("Regenerate all", "open-regen") : ""
    }${item("Delete plan", "delete-plan")}`;
    return `${popover("plan-options", "Plan options", menu, { menu: true })}${btn("New plan", "new-plan", { sm: true })}`;
  }

  function plan() {
    const p = s.plan;
    const today = todayIso();
    const writing = isWriting(p);
    const last = p.days[p.days.length - 1]?.date ?? p.startDate;
    const range = dateRange(p.startDate, last);
    const dinner = tonight(p, today);
    const people = new Set(
      p.days.flatMap((d) => d.meals.flatMap((m) => m.eaters.map((e) => e.memberId)))
    );
    const locked = p.days.reduce((sum, d) => sum + d.meals.filter((m) => m.locked).length, 0);
    const lockedText =
      locked > 0 ? ` ${locked === 1 ? "1 locked meal stays" : `${locked} locked meals stay`}.` : "";
    const done = p.progress.ready;
    const total = p.progress.total;
    const current =
      p.days.find((d) => d.status === "writing") ?? p.days.find((d) => d.status === "pending");
    const facts = `<div class="mls-bandfacts"><strong>${esc(range)}</strong><span>${esc(PANTRY_LABEL[p.pantryMode])}</span></div>`;
    const progress = `<div class="mls-progress"><div class="jds-progress" role="progressbar" aria-valuemin="0" aria-valuemax="${total}" aria-valuenow="${done}" aria-label="Days written"><div class="jds-progress__fill" style="width:${Math.round((done / Math.max(total, 1)) * 100)}%"></div></div>${btn("Stop", "stop", { variant: "secondary", sm: true, disabled: s.busy })}</div>`;
    const lead = writing
      ? masthead({
          eyebrow: esc(range),
          title: "Writing your plan",
          lede: `${current ? `Day ${p.days.indexOf(current) + 1} now, ` : ""}${done} of ${total} days done`,
          aside: progress
        })
      : dinner !== null
        ? masthead({
            eyebrow: "Tonight",
            title: esc(dinner.title),
            lede: esc(
              `${dinner.cookMinutes !== null ? `${dinner.cookMinutes} minutes, for ` : "For "}${dinner.eaters.map((e) => e.name).join(" and ")}`
            ),
            aside: facts
          })
        : masthead({
            eyebrow: "Your plan",
            title: esc(range),
            lede: esc(PANTRY_LABEL[p.pantryMode])
          });
    const stopped =
      p.state !== "active" && p.days.some((d) => d.status === "pending")
        ? recovery(
            p.state === "stopped" ? "Writing stopped" : "Writing paused",
            esc(
              p.state === "paused" && p.pausedReason !== null
                ? PAUSE_TEXT[p.pausedReason]
                : `${done} of ${total} days are written.`
            ),
            btn("Resume", "resume", { variant: "secondary", sm: true, disabled: s.busy }),
            "status"
          )
        : "";
    return `<div class="mls-stack">${lead}${stopped}${
      s.failed ? caption(esc(s.failed), ' role="alert"') : ""
    }<div class="mls-week">${p.days
      .map((day) =>
        daySection({
          day,
          today,
          planActive: p.state === "active",
          showSharing: people.size > 1,
          writes: true,
          busy: s.busy,
          ui: s.ui
        })
      )
      .join("")}</div>${planSafety(p.days)}${dialogs(p, lockedText)}</div>`;
  }

  function dialogs(p, lockedText) {
    const cancel = btn("Cancel", "dialog-close", { variant: "quiet" });
    if (s.dialog === "regen") {
      return dialog({
        id: "mls-regen",
        confirm: true,
        title: "Regenerate the plan?",
        body: `<p>${plural(p.replaceable, "meal")} will be replaced.${esc(lockedText)}</p>`,
        footer: `${cancel}${btn("Regenerate", "confirm-regen", { disabled: s.busy })}`
      });
    }
    if (s.dialog === "delete") {
      return dialog({
        id: "mls-delete",
        confirm: true,
        title: "Delete the plan?",
        body: "<p>The plan and all its meals will be deleted. This cannot be undone.</p>",
        footer: `${cancel}${btn("Delete plan", "confirm-delete", { variant: "danger", disabled: s.busy })}`
      });
    }
    if (s.dialog === "replan") {
      return dialog({
        id: "mls-replan",
        confirm: true,
        title: "Re-plan the rest of the week?",
        body: `<p>Moss writes the days still to come again, using what is in the Pantry now.${esc(lockedText)}</p>`,
        footer: `${cancel}${btn("Re-plan", "confirm-replan", { disabled: s.busy })}`
      });
    }
    if (s.dialog === "quick") {
      return dialog({
        id: "mls-quick",
        title: "Quick swap",
        body: `${field("quick-minutes", "Ready in at most, minutes", input("quick-minutes", s.quickMinutes, { type: "number", extra: 'min="5" max="240"' }))}`,
        footer: `${cancel}${btn("Swap it", "confirm-quick", { disabled: s.busy })}`
      });
    }
    return "";
  }

  acts["retry-load"] = () => {
    s.kind = "loading";
    ctx.draw();
    void load();
  };

  return {
    start: () => {
      s.notice = null;
      void load();
    },
    stop: () => clearTimeout(timer),
    render,
    actions,
    acts,
    input: input_,
    setNotice: (text) => {
      s.notice = text;
      ctx.draw();
    }
  };
}
