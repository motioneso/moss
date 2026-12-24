export function escapeHtml(value) {
  return String(value ?? "").replace(
    /[&<>"']/g,
    (c) =>
      ({
        "&": "&amp;",
        "<": "&lt;",
        ">": "&gt;",
        '"': "&quot;",
        "'": "&#39;"
      })[c]
  );
}

// The priority a goal gets when nobody picks one. It says nothing, so it shows no badge.
const USUAL_PRIORITY = 3;

export const headHtml =
  '<div class="jds-section-head jds-section-head--center jds-section-head--rule"><h2 class="jds-section-head__title" id="goals-title">Long-term goals</h2></div>';

export function goalsHtml(goals) {
  const active = goals.filter((g) => g.status === "active");
  if (!active.length) return "";
  return `<section aria-labelledby="goals-title">${headHtml}
    <ul class="jds-rows jds-rows--inline">${active
      .map(
        (
          g
        ) => `<li><span class="jds-rows__main"><span class="jds-rows__title">${escapeHtml(g.title)}</span>
      ${g.desiredOutcome ? `<span class="jds-rows__detail">${escapeHtml(g.desiredOutcome)}</span>` : ""}</span>
      ${g.priority && g.priority !== USUAL_PRIORITY ? `<span class="jds-badge jds-badge--neutral">Priority ${escapeHtml(g.priority)}</span>` : ""}</li>`
      )
      .join("")}</ul>
  </section>`;
}
