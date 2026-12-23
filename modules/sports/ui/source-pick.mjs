import { h } from "./dom.mjs";
import { check, hint } from "./settings-ui.mjs";
import { SPORT_OPTIONS, followDisplayLabel, targetKey } from "./settings-logic.mjs";

function group({ label, emptyLabel, options, selected, onToggle, disabled, idPrefix }) {
  const body =
    options.length > 0
      ? h(
          "ul",
          { class: "sp-checks" },
          options.map((option) => {
            const key = targetKey(option.target);
            return h(
              "li",
              {},
              check({
                id: `${idPrefix}-${key}`,
                label: option.label,
                checked: selected.has(key),
                disabled,

                onChange: () => onToggle(option.target)
              }).el
            );
          })
        )
      : hint(emptyLabel);
  return h(
    "fieldset",
    { class: "sp-coverage__group" },
    h("legend", { class: "jds-label" }, label),
    body
  );
}

/** Checkbox groups for choosing what a source covers: sports, followed leagues, followed teams. */
export function assignmentPicker({ store, selected, onToggle, disabled, idPrefix }) {
  const options = (follows) =>
    follows.map((follow) => ({
      target: { kind: "follow", followId: follow.id },
      label: followDisplayLabel(follow, store.competitionsByKey, store.teamsByCompetition)
    }));
  const common = { selected, onToggle, disabled };
  return h(
    "div",
    { class: "sp-coverage" },
    group({
      label: "Sports",
      options: SPORT_OPTIONS.map(({ key, label }) => ({
        target: { kind: "sport", sportKey: key },
        label
      })),
      idPrefix: `${idPrefix}-sport`,
      ...common
    }),
    group({
      label: "Leagues",
      emptyLabel: "None followed.",
      options: options(store.follows.filter((f) => f.teamKey === null)),
      idPrefix: `${idPrefix}-league`,
      ...common
    }),
    group({
      label: "Teams",
      emptyLabel: "None followed.",
      options: options(store.follows.filter((f) => f.teamKey !== null)),
      idPrefix: `${idPrefix}-team`,
      ...common
    })
  );
}

/** The coverage list shown on a preview. */
export const coverageList = (ariaLabel, entries) =>
  h(
    "ul",
    { class: "jds-chiprow sp-covered", "aria-label": ariaLabel },
    entries.map((label) => h("li", { class: "jds-badge jds-badge--outline" }, label))
  );
