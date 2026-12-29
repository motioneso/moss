/* global document */
import { h, button, clear } from "./dom.mjs";
import { chevron, check, disclosure, errorHint, settingSection } from "./settings-ui.mjs";
import { groupCompetitions, slug } from "./settings-logic.mjs";

const TITLE_ID = "sp-standings-settings-title";

/** Which leagues the Standings picker offers. Every change saves the whole selection. */
export function mountStandingsSettings({ api, store }) {
  let saved = undefined; // undefined while loading, null when never chosen, else the saved keys
  let loadFailed = false;
  let saving = false;
  let saveFailed = false;
  const opened = new Set();

  const actions = h("div", { class: "sp-inline" });
  const panel = h("div", {});
  const root = settingSection({ title: "Standings", id: TITLE_ID, end: actions }, panel);

  const all = () => store.competitions;
  const selectedSet = () =>
    new Set(saved === null || saved === undefined ? all().map((c) => c.competitionKey) : saved);
  const disabled = () => saved === undefined || saving;

  async function save(next) {
    saving = true;
    saveFailed = false;
    paint();
    try {
      const keys = all()
        .map((c) => c.competitionKey)
        .filter((key) => next.has(key));
      const reply = await api.saveStandingsLeagues(keys);
      saved = reply.selectedCompetitionKeys ?? keys;
    } catch {
      saveFailed = true;
    }
    saving = false;
    paint();
  }

  function toggleLeague(key, checked) {
    const next = selectedSet();
    if (checked) next.add(key);
    else next.delete(key);
    save(next);
  }

  function toggleGroup(competitions, allChosen) {
    const next = selectedSet();
    for (const c of competitions) {
      if (allChosen) next.delete(c.competitionKey);
      else next.add(c.competitionKey);
    }
    save(next);
  }

  function leagueCheck(competition, selected) {
    return check({
      id: `sp-standings-league-${slug(competition.competitionKey)}`,
      label: competition.label,
      checked: selected.has(competition.competitionKey),
      disabled: disabled(),
      onChange: (checked) => toggleLeague(competition.competitionKey, checked)
    }).el;
  }

  function groupRow({ id, label, ariaLabel, competitions, selected }) {
    const chosen = competitions.filter((c) => selected.has(c.competitionKey));
    const every = chosen.length === competitions.length;
    const expanded = opened.has(id);
    const box = check({
      id: `${id}-all`,
      ariaLabel,
      checked: every,
      disabled: disabled(),
      onChange: () => toggleGroup(competitions, every)
    });
    box.input.indeterminate = chosen.length > 0 && !every;
    return {
      expanded,
      row: [
        box.el,
        disclosure(
          {
            id: `${id}-toggle`,
            className: "sp-openrow",
            expanded,
            controls: id,
            onClick: () => {
              if (opened.has(id)) opened.delete(id);
              else opened.add(id);
              paint();
            }
          },
          h("span", { class: "jds-rows__title" }, label),
          h("span", { class: "jds-rows__detail" }, `${chosen.length} of ${competitions.length}`),
          chevron(expanded)
        )
      ]
    };
  }

  function leagueList(id, open, leagues, selected) {
    const list = h(
      "ul",
      { id, class: "sp-checks" },
      leagues.map((c) => h("li", {}, leagueCheck(c, selected)))
    );
    list.hidden = !open;
    return list;
  }

  function sportRow(sport, selected) {
    const id = `sp-standings-sport-${slug(sport.label)}`;
    const top = groupRow({
      id,
      label: sport.label,
      ariaLabel: `All ${sport.label} leagues`,
      competitions: [...sport.leagues, ...sport.regions.flatMap((r) => r.competitions)],
      selected
    });
    if (!top.expanded) return [h("li", {}, top.row)];
    const inner = sport.regions.map((region) => {
      const regionId = `sp-standings-region-${slug(sport.label)}-${slug(region.label)}`;
      const group = groupRow({
        id: regionId,
        label: region.label,
        ariaLabel: `All ${region.label} leagues`,
        competitions: region.competitions,
        selected
      });
      return h(
        "div",
        { class: "sp-region" },
        h("div", { class: "sp-region__head" }, group.row),
        leagueList(regionId, group.expanded, region.competitions, selected)
      );
    });
    return [
      h("li", {}, top.row),
      h(
        "li",
        { class: "sp-openrow__body", id },
        sport.leagues.length > 0
          ? leagueList(`${id}-leagues`, true, sport.leagues, selected)
          : null,
        inner
      )
    ];
  }

  function paint() {
    const focusId = document.activeElement?.id;
    paintNow();
    if (focusId) document.getElementById(focusId)?.focus();
  }

  function paintNow() {
    const selected = selectedSet();
    clear(actions).append(
      button("Select all", {
        variant: "quiet",
        size: "sm",
        disabled: disabled() || selected.size === all().length,
        onClick: () => save(new Set(all().map((c) => c.competitionKey)))
      }),
      button("Clear all", {
        variant: "quiet",
        size: "sm",
        disabled: disabled() || selected.size === 0,
        onClick: () => save(new Set())
      })
    );
    clear(panel);
    if (loadFailed)
      panel.append(
        errorHint(
          "Your league choices could not be loaded. ",
          button("Try again", { variant: "link", onClick: load })
        )
      );
    if (saveFailed) panel.append(errorHint("That change wasn't saved. Try again."));
    panel.append(
      h(
        "ul",
        { class: "jds-rows sp-tree", "aria-busy": String(saving) },
        groupCompetitions(all()).flatMap((sport) => sportRow(sport, selected))
      )
    );
  }

  async function load() {
    try {
      const reply = await api.standingsPreferences();
      saved = reply.selectedCompetitionKeys ?? null;
      loadFailed = false;
    } catch {
      loadFailed = true;
      saved = null;
    }
    paint();
  }

  paint();
  load();
  return { el: root, repaint: paint };
}
