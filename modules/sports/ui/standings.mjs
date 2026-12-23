import { button, clear, h } from "./dom.mjs";
import { isFollowed } from "./ranking.mjs";
import { formatDate, formatTime } from "./locale.mjs";
import { buildStandingsPickerGroups, standingsPicker } from "./picker.mjs";
import { settingsLink } from "./settings-link.mjs";
import { sectionHead } from "./parts.mjs";

/** A pickable view of a standings table: the whole league, a conference, or one division. */
export function buildViews(sections) {
  if (sections.length === 0) return [];
  const all = { key: "all", label: "All", conference: null, sections };
  const hasConference = sections.some((s) => s.conference);
  if (!hasConference) {
    if (sections.length === 1) return [all];
    return [
      all,
      ...sections.map((section, index) => ({
        key: `sec:${index}`,
        label: section.label ?? `Group ${index + 1}`,
        conference: null,
        sections: [section]
      }))
    ];
  }
  const order = [];
  const byConference = new Map();
  sections.forEach((section, index) => {
    const conference = section.conference ?? "";
    if (!byConference.has(conference)) {
      byConference.set(conference, []);
      order.push(conference);
    }
    byConference.get(conference).push({ section, index });
  });
  const views = [all];
  for (const conference of order) {
    const members = byConference.get(conference) ?? [];
    if (conference)
      views.push({
        key: `conf:${conference}`,
        label: conference,
        conference,
        sections: members.map((m) => m.section)
      });
    for (const { section, index } of members) {
      views.push({
        key: `sec:${index}`,
        label: section.label ?? `Group ${index + 1}`,
        conference: conference || null,
        sections: [section]
      });
    }
  }
  return views;
}

function defaultViewKey(views, competitionKey, followed) {
  if (views.some((v) => v.key.startsWith("conf:"))) {
    const sections = views.filter((v) => v.key.startsWith("sec:"));
    const mine = sections.find((v) =>
      v.sections[0]?.rows.some((row) => isFollowed(followed, competitionKey, row.sourceTeamId))
    );
    if (mine) return mine.key;
    const alphabetical = [...sections].sort((a, b) => a.label.localeCompare(b.label));
    return alphabetical[0]?.key ?? "all";
  }
  return "all";
}

export function defaultStandingsKey(groups, visibleKeys, activeKeys, catalog) {
  const active = new Set(activeKeys);
  const kind = (key) => catalog.find((c) => c.competitionKey === key)?.kind;
  const inactiveTournament = (key) => kind(key) === "tournament" && !active.has(key);
  return (
    groups.find(
      (g) => visibleKeys.includes(g.competitionKey) && !inactiveTournament(g.competitionKey)
    )?.competitionKey ??
    visibleKeys.find((key) => !inactiveTournament(key)) ??
    visibleKeys[0] ??
    ""
  );
}

export function resolveDefaultStandingsKey(remembered, groups, visibleKeys, activeKeys, catalog) {
  if (remembered && visibleKeys.includes(remembered)) return remembered;
  return defaultStandingsKey(groups, visibleKeys, activeKeys, catalog);
}

export function resolveStandingsViewKey(remembered, views, fallbackKey) {
  if (!remembered) return fallbackKey;
  if (remembered.viewLabel && remembered.viewLabel !== "All") {
    const byLabel = views.find((v) => v.label === remembered.viewLabel);
    if (byLabel) return byLabel.key;
  }
  if (remembered.viewKey && views.some((v) => v.key === remembered.viewKey))
    return remembered.viewKey;
  return fallbackKey;
}

const ROWS_CAP = 12;

const rankTone = (color) => ({ "--rank-tone": color ?? "var(--text-faint)" });

const recordLine = (row) =>
  row.draws !== null && row.draws > 0
    ? `${row.wins}-${row.losses}-${row.draws}`
    : `${row.wins}-${row.losses}`;
const formatPct = (pct) => (pct === null ? "–" : pct.toFixed(3).replace(/^0/, ""));

/** Some leagues send games behind in the points field. Real points are whole and never below zero. */
export function hasRealPoints(group) {
  const points = group.sections
    .flatMap((section) => section.rows.map((row) => row.points))
    .filter((value) => value !== null);
  return points.length > 0 && points.every((value) => Number.isInteger(value) && value >= 0);
}

export function sortedRows(group, rows) {
  const byPoints = (a, b) => (b.points ?? -1) - (a.points ?? -1);
  const byRecord = (a, b) => (b.winPercent ?? -1) - (a.winPercent ?? -1) || b.wins - a.wins;
  if (group.standingsShape !== "record")
    return [...rows].sort((a, b) => byPoints(a, b) || a.rank - b.rank);
  return [...rows].sort(
    hasRealPoints(group) ? (a, b) => byPoints(a, b) || byRecord(a, b) : byRecord
  );
}

function standingsTable({ group, section, label, followed, all, onShowAll }) {
  const record = group.standingsShape === "record";
  const points = hasRealPoints(group);
  const rows = sortedRows(group, section.rows);
  const capped = !all && rows.length > ROWS_CAP + 2;
  const mine = (row) => isFollowed(followed, group.competitionKey, row.sourceTeamId);
  // A followed team stays in view even when it sits below the cut.
  const shown = rows
    .map((row, index) => ({ row, place: index + 1 }))
    .filter(({ row, place }) => !capped || place <= ROWS_CAP || mine(row));
  const table = h(
    "table",
    { class: "jds-standings" },
    h("caption", { class: "jds-sr-only" }, label),
    h(
      "thead",
      {},
      h(
        "tr",
        {},
        h("th", { class: "jds-standings__place", scope: "col" }, "#"),
        h("th", { scope: "col" }, "Team"),
        record ? h("th", { class: "jds-standings__num", scope: "col" }, "W-L") : null,
        h("th", { class: "jds-standings__num", scope: "col" }, record && !points ? "Pct" : "Pts")
      )
    ),
    h(
      "tbody",
      {},
      shown.map(({ row, place }) =>
        h(
          "tr",
          { class: mine(row) ? "jds-standings__mine" : null },
          h(
            "td",
            { class: "jds-standings__place" },
            h(
              "span",
              {
                class: row.qualifies ? "jds-rank jds-rank--through" : "jds-rank",
                style: row.qualifies ? rankTone(row.qualificationColor) : undefined,
                title: row.qualificationNote ?? null
              },
              String(place)
            )
          ),
          h("td", { class: "jds-standings__team" }, row.name),
          record ? h("td", { class: "jds-standings__num" }, recordLine(row)) : null,
          h(
            "td",
            { class: "jds-standings__num" },
            record && !points ? formatPct(row.winPercent) : String(row.points ?? "–")
          )
        )
      )
    )
  );
  if (!capped) return table;
  return [
    table,
    h(
      "div",
      { class: "sp-foot" },
      button(`Show all ${rows.length}`, {
        variant: "secondary",
        size: "sm",
        "aria-label": `Show all ${rows.length} teams`,
        onClick: onShowAll
      })
    )
  ];
}

function knockoutFixtures(fixtures, locale) {
  return h(
    "ul",
    { class: "jds-fixtures", "aria-label": "Knockout stage" },
    fixtures.map((game) => {
      const decided = game.state === "final" && game.home.winner !== game.away.winner;
      const pre = game.state === "pre";
      const team = (side, end) =>
        h(
          "span",
          {
            class: [
              "jds-fixture__team",
              end ? "jds-fixture__team--end" : null,
              decided && !side.winner ? "jds-fixture__team--out" : null
            ]
              .filter(Boolean)
              .join(" "),
            "aria-label": decided && side.winner ? `${side.shortName}, winner` : null
          },
          side.shortName
        );
      return h(
        "li",
        { class: "jds-fixture" },
        team(game.away, false),
        h(
          "span",
          { class: "jds-fixture__score" },
          pre ? "v" : `${game.away.score ?? 0}–${game.home.score ?? 0}`
        ),
        team(game.home, true),
        h(
          "span",
          { class: "jds-fixture__status" },
          pre
            ? `${formatDate(game.startsAt, locale, { weekday: "short" })} ${formatTime(game.startsAt, locale)}`
            : game.statusDetail
        )
      );
    })
  );
}

function viewSelect(views, value, onChange) {
  const nodes = [];
  let run = null;
  const flush = () => {
    if (!run) return;
    nodes.push(
      h(
        "optgroup",
        { label: run.conference },
        run.views.map((v) => h("option", { value: v.key, selected: v.key === value }, v.label))
      )
    );
    run = null;
  };
  for (const view of views) {
    if (view.conference) {
      if (run && run.conference !== view.conference) flush();
      run ??= { conference: view.conference, views: [] };
      run.views.push(view);
    } else {
      flush();
      nodes.push(h("option", { value: view.key, selected: view.key === value }, view.label));
    }
  }
  flush();
  const select = h(
    "select",
    {
      class: "jds-input jds-select",
      "aria-label": "Select standings view",
      onChange: () => onChange(select.value)
    },
    nodes
  );
  return select;
}

/**
 * The standings rail. `groups` holds standings the overview already carries (followed leagues).
 * Any other league is fetched on demand, and every tournament is fetched so it can show the knockout round.
 */
export function standingsRail({ groups, followed, activeKeys, api, ctx }) {
  const state = {
    catalog: [],
    follows: [],
    selected: null,
    lastViewed: null,
    selectedKey: "",
    viewOverride: null,
    competitionPicked: false,
    viewPicked: false,
    lazy: new Map(),
    loading: false,
    picker: null,
    all: false
  };
  const byKey = new Map(groups.map((g) => [g.competitionKey, g]));
  const nav = h("div", { class: "sp-standings__nav" });
  const body = h("div", {});
  const root = h(
    "section",
    { class: "sp-standings", "aria-label": "Standings" },
    sectionHead("Standings"),
    nav,
    body
  );

  let visibleKeys = [];
  const kindOf = (key) => state.catalog.find((c) => c.competitionKey === key)?.kind;

  function recompute() {
    const pg = buildStandingsPickerGroups(state.catalog, state.follows, state.selected, activeKeys);
    visibleKeys = pg.flatMap((g) =>
      g.regions.flatMap((r) => r.competitions.map((c) => c.competitionKey))
    );
  }

  function activeKey() {
    return visibleKeys.includes(state.selectedKey) ? state.selectedKey : (visibleKeys[0] ?? "");
  }

  async function ensureLazy(key) {
    const isTournament = kindOf(key) === "tournament";
    if (!key || !(isTournament || !byKey.has(key)) || state.lazy.has(key)) return;
    state.loading = true;
    paint();
    try {
      const reply = await api.standings(key);
      state.lazy.set(key, {
        group: reply.group ?? null,
        fixtures: reply.fixtures ?? [],
        degraded: reply.degraded === true
      });
    } catch {
      state.lazy.set(key, { group: null, fixtures: [], degraded: true });
    }
    state.loading = false;
    paint();
  }

  function selectLeague(key) {
    state.competitionPicked = true;
    state.viewPicked = false;
    state.selectedKey = key;
    state.viewOverride = null;
    state.all = false;
    api.saveLastViewed({ competitionKey: key, viewKey: null, viewLabel: null }).catch(() => {});
    paint();
    ensureLazy(key);
  }

  function selectView(key, views, ak) {
    state.viewPicked = true;
    state.viewOverride = key;
    state.all = false;
    const view = views.find((v) => v.key === key);
    api
      .saveLastViewed({ competitionKey: ak, viewKey: key, viewLabel: view?.label ?? null })
      .catch(() => {});
    paint();
  }

  function paint() {
    const ak = activeKey();
    const isTournament = kindOf(ak) === "tournament";
    const lazyEnabled = ak !== "" && (isTournament || !byKey.has(ak));
    const lazy = lazyEnabled ? state.lazy.get(ak) : undefined;
    const group = lazy?.group ?? byKey.get(ak) ?? null;
    const fixtures = lazy?.fixtures ?? [];
    const degraded = lazy?.degraded === true;
    const knockout = isTournament && fixtures.length > 0;
    const views = buildViews(group?.sections ?? []);
    const defaultKey = group ? defaultViewKey(views, group.competitionKey, followed) : "all";
    const rememberedView =
      state.lastViewed && state.lastViewed.competitionKey === ak ? state.lastViewed : null;
    const rememberedViewKey = state.viewPicked
      ? null
      : resolveStandingsViewKey(rememberedView, views, defaultKey);
    const activeView =
      views.find((v) => v.key === (state.viewOverride ?? rememberedViewKey ?? defaultKey)) ??
      views[0] ??
      null;
    const merge =
      group && !isTournament && (activeView?.sections.length ?? 0) > 1 && activeView
        ? [
            {
              label: activeView.key === "all" ? group.competitionLabel : activeView.label,
              conference: null,
              rows: activeView.sections.flatMap((s) => s.rows)
            }
          ]
        : null;
    const shown = knockout ? [] : (merge ?? activeView?.sections ?? []);

    state.picker?.dispose?.();
    clear(nav);
    if (ak) {
      state.picker = standingsPicker({
        catalog: state.catalog,
        follows: state.follows,
        selectedCompetitionKeys: state.selected,
        activeCompetitionKeys: activeKeys,
        value: ak,
        onChange: selectLeague
      });
      nav.append(state.picker);
    }
    if (ak && !knockout && views.length > 1)
      nav.append(viewSelect(views, activeView?.key ?? "all", (key) => selectView(key, views, ak)));

    const legend = Array.from(
      new Map(
        shown
          .flatMap((s) => s.rows)
          .filter((r) => r.qualificationNote)
          .map((r) => [r.qualificationNote, r])
      ).values()
    );
    clear(body);
    if (degraded)
      body.append(
        h(
          "p",
          { class: "jds-note jds-note--practical", role: "status" },
          "These standings may be out of date."
        )
      );
    if (!ak) {
      if (state.ready)
        body.append(
          h(
            "p",
            { class: "jds-hint" },
            "No leagues chosen. ",
            settingsLink(ctx, "Choose leagues", "link")
          )
        );
    } else if (knockout) {
      body.append(knockoutFixtures(fixtures, ctx.locale));
    } else if (group && shown.length > 0) {
      for (const section of shown) {
        const label = section.label ?? group.competitionLabel;
        if (shown.length > 1) body.append(h("h3", { class: "jds-leaguename" }, label));
        body.append(
          ...[
            standingsTable({
              group,
              section,
              label,
              followed,
              all: state.all,
              onShowAll: () => {
                state.all = true;
                paint();
              }
            })
          ].flat()
        );
      }
    } else if (state.loading) {
      body.append(h("div", { class: "jds-load", role: "status" }, "Loading standings"));
    } else {
      body.append(h("p", { class: "jds-hint" }, "No standings right now."));
    }
    if (legend.length > 0) {
      body.append(
        h(
          "ul",
          { class: "jds-rankkey", "aria-label": "Qualification" },
          legend.map((row) =>
            h(
              "li",
              {},
              h("span", {
                class: "jds-rankkey__swatch",
                "aria-hidden": "true",
                style: rankTone(row.qualificationColor)
              }),
              row.qualificationNote
            )
          )
        )
      );
    }
  }

  (async () => {
    const [catalog, follows, prefs] = await Promise.all([
      api.catalog().catch(() => ({ competitions: [] })),
      api.follows().catch(() => ({ follows: [] })),
      api.standingsPreferences().catch(() => ({ selectedCompetitionKeys: null, lastViewed: null }))
    ]);
    state.ready = true;
    state.catalog = catalog.competitions ?? [];
    state.follows = follows.follows ?? [];
    state.selected = prefs.selectedCompetitionKeys ?? null;
    state.lastViewed = prefs.lastViewed ?? null;
    recompute();
    state.selectedKey = resolveDefaultStandingsKey(
      state.lastViewed?.competitionKey ?? null,
      groups,
      visibleKeys,
      activeKeys,
      state.catalog
    );
    paint();
    ensureLazy(activeKey());
  })();

  root.dispose = () => state.picker?.dispose?.();
  return root;
}
