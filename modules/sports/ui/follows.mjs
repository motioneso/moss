import { h, button, clear } from "./dom.mjs";
import { LEAGUE_LOGOS } from "./competitions.mjs";
import { crest } from "./parts.mjs";
import { chevron, disclosure, errorHint, hint, loading, settingSection } from "./settings-ui.mjs";
import {
  followControlState,
  followFor,
  groupByConfederation,
  indexFollows,
  leagueMatches,
  searchLeagueRows,
  wholeLeagueFollow
} from "./settings-logic.mjs";

const SEARCH_DELAY_MS = 250;

const retryHint = (text, onRetry) =>
  errorHint(text, " ", button("Try again", { variant: "link", onClick: onRetry }));

/**
 * The Following block of the settings screen: followed chips, team and league search, and the
 * browse list grouped by confederation. `store` holds the shared catalog, follows and rosters.
 */
export function mountFollows({ api, store, onPaint = () => {} }) {
  let action = null;
  let query = "";
  let debounced = "";
  let timer = null;
  let search = { state: "idle", teams: [], partial: false };
  let expandedKey = null;
  let expanded = { state: "idle", teams: [] };
  let browseOpen = false;
  let searchRun = 0;
  let expandRun = 0;

  const summary = h("div", {});
  const results = h("div", {});
  const input = h("input", {
    type: "search",
    class: "jds-input",
    "aria-label": "Find a team or league",
    placeholder: "Find a team or league"
  });

  const pending = (competitionKey, teamKey, source) =>
    action?.phase === "pending" &&
    action.competitionKey === competitionKey &&
    action.teamKey === teamKey &&
    action.source === source
      ? action.direction
      : null;

  function actionError(competitionKey, teamKey, source) {
    if (
      action?.phase !== "error" ||
      action.competitionKey !== competitionKey ||
      action.teamKey !== teamKey ||
      action.source !== source
    ) {
      return null;
    }
    return h(
      "span",
      { class: "jds-hint jds-hint--error", role: "alert" },
      `Couldn’t ${action.direction === "follow" ? "follow" : "unfollow"} ${action.label}. Try again.`
    );
  }

  async function toggle(competitionKey, teamKey, label, source, sourceTeamId = null) {
    const existing = followFor(indexFollows(store.follows), competitionKey, teamKey, sourceTeamId);
    const direction = existing ? "unfollow" : "follow";
    action = { competitionKey, teamKey, label, direction, phase: "pending", source };
    paint();
    try {
      if (existing) await api.unfollow(existing.id);
      else await api.follow({ competitionKey, teamKey });
      action = null;
      await store.reloadFollows();
    } catch {
      action = { competitionKey, teamKey, label, direction, phase: "error", source };
    }
    paint();
  }

  function teamTile(team) {
    const active =
      followFor(
        indexFollows(store.follows),
        team.competitionKey,
        team.teamKey,
        team.sourceTeamId
      ) !== undefined;
    const busy = pending(team.competitionKey, team.teamKey, "picker");
    const state = followControlState("team", team.name, active, busy);
    return h(
      "li",
      {},
      h(
        "button",
        {
          type: "button",
          class: "jds-teampick",
          "aria-pressed": String(active),
          "aria-label": state.ariaLabel,
          disabled: busy !== null,
          onClick: () =>
            toggle(team.competitionKey, team.teamKey, team.name, "picker", team.sourceTeamId)
        },
        crest({ name: team.name, shortName: team.shortName, crestUrl: team.crestUrl }),
        h("span", { class: "jds-teampick__name" }, team.shortName || team.name),
        state.visible ? h("span", { class: "jds-teampick__state" }, state.visible) : null
      ),
      actionError(team.competitionKey, team.teamKey, "picker")
    );
  }

  const teamList = (teams) => h("ul", { class: "sp-teampicks" }, teams.map(teamTile));

  function leagueButton(competition) {
    const active = wholeLeagueFollow(indexFollows(store.follows), competition.competitionKey);
    const busy = pending(competition.competitionKey, null, "picker");
    const state = followControlState("league", competition.label, active !== undefined, busy);
    return h(
      "span",
      { class: "jds-rows__actions" },
      actionError(competition.competitionKey, null, "picker"),
      button(busy !== null ? state.visible : active ? "Following all" : "Follow all", {
        variant: "chip",
        class: active ? "jds-btn--active" : "",
        "aria-pressed": String(active !== undefined),
        "aria-label": state.ariaLabel,
        disabled: busy !== null,
        onClick: () => toggle(competition.competitionKey, null, competition.label, "picker")
      })
    );
  }

  function paintSummary() {
    clear(summary);
    if (store.follows.length === 0) {
      summary.append(hint("No teams or leagues yet"));
      return;
    }
    const chips = h("div", {
      class: "jds-chiprow",
      role: "list",
      "aria-label": "Followed teams and leagues"
    });
    for (const follow of store.follows) {
      const competition = store.competitionsByKey.get(follow.competitionKey);
      const orphan = competition === undefined;
      const whole = follow.teamKey === null;
      const team = whole
        ? null
        : store.teamsByCompetition
            .get(follow.competitionKey)
            ?.find((t) =>
              follow.sourceTeamId !== null && follow.sourceTeamId !== undefined
                ? t.sourceTeamId === follow.sourceTeamId
                : t.teamKey === follow.teamKey
            );
      const label = orphan
        ? `Unrecognized league (${follow.competitionKey})`
        : whole
          ? `All ${competition.label}`
          : ((team?.shortName || team?.name || follow.teamKey) ?? "");
      const name = orphan
        ? label
        : whole
          ? competition.label
          : (team?.name ?? follow.teamKey ?? "");
      const busy = pending(follow.competitionKey, follow.teamKey, "summary") !== null;
      chips.append(
        h(
          "span",
          { class: "jds-followchip", role: "listitem" },
          crest({
            name,
            shortName: whole ? null : team?.shortName,
            crestUrl: whole ? LEAGUE_LOGOS[follow.competitionKey] : team?.crestUrl,
            size: "xs"
          }),
          h("span", { class: "jds-followchip__name" }, label),
          h(
            "button",
            {
              type: "button",
              class: "jds-iconbtn jds-iconbtn--sm",
              "aria-label": `Unfollow ${label}`,
              disabled: busy,
              onClick: () =>
                toggle(follow.competitionKey, follow.teamKey, label, "summary", follow.sourceTeamId)
            },
            "×"
          ),
          actionError(follow.competitionKey, follow.teamKey, "summary")
        )
      );
    }
    summary.append(chips);
    onPaint(summary);
  }

  const leagueGroup = (label, control, teams) =>
    h(
      "div",
      { class: "sp-pickgroup" },
      h(
        "div",
        { class: "sp-pickgroup__head" },
        h("h3", { class: "jds-leaguename" }, label),
        control
      ),
      teams.length > 0 ? teamList(teams) : null
    );

  function renderSearch() {
    if (search.state === "error") return [retryHint("Search did not work.", runSearch)];
    if (search.state === "loading") return [loading("Searching")];
    const leagues = searchLeagueRows(debounced, search.teams, store.competitions);
    if (search.teams.length === 0 && leagues.length === 0)
      return [
        search.partial
          ? retryHint("No matches yet. Some leagues are still loading.", runSearch)
          : hint("No matches")
      ];
    const byLeague = new Map();
    for (const team of search.teams)
      byLeague.set(team.competitionKey, [...(byLeague.get(team.competitionKey) ?? []), team]);
    const matched = new Set(
      leagueMatches(debounced, store.competitions).map((c) => c.competitionKey)
    );
    const known = new Set(leagues.map((c) => c.competitionKey));
    return [
      ...leagues.map((competition) =>
        leagueGroup(
          competition.label,
          matched.has(competition.competitionKey) ? leagueButton(competition) : null,
          byLeague.get(competition.competitionKey) ?? []
        )
      ),
      ...[...byLeague]
        .filter(([key]) => !known.has(key))
        .map(([key, teams]) => leagueGroup(`Unrecognized league (${key})`, null, teams)),
      ...(search.partial ? [hint("Some leagues are still loading.")] : [])
    ];
  }

  function browseRow(competition) {
    const open = expandedKey === competition.competitionKey;
    const row = h(
      "li",
      {},
      disclosure(
        {
          className: "jds-rows__main sp-openrow",
          expanded: open,
          onClick: () => expand(open ? null : competition.competitionKey)
        },
        chevron(open),
        h("span", { class: "jds-rows__title" }, competition.label)
      ),
      leagueButton(competition)
    );
    if (!open) return [row];
    const teams =
      expanded.state === "loading"
        ? loading("Loading teams")
        : expanded.state === "degraded"
          ? retryHint("Teams could not be loaded.", () => expand(expandedKey, true))
          : teamList(expanded.teams);
    return [row, h("li", { class: "sp-openrow__body" }, teams)];
  }

  function renderBrowse() {
    const toggleBtn = button(
      ["Browse leagues", h("span", { class: "jds-details__arrow", "aria-hidden": "true" })],
      {
        variant: "quiet",
        size: "sm",
        class: "sp-browse",
        "aria-expanded": String(browseOpen),
        "aria-controls": "sp-browse-panel",
        onClick: () => {
          browseOpen = !browseOpen;
          paintResults();
        }
      }
    );
    if (!browseOpen) return [toggleBtn];
    return [
      toggleBtn,
      h(
        "div",
        { id: "sp-browse-panel" },
        groupByConfederation(store.competitions).map((group) =>
          h(
            "div",
            { class: "sp-pickgroup" },
            h("h3", { class: "jds-leaguename" }, group.label),
            h("ul", { class: "jds-rows jds-rows--inline" }, group.competitions.flatMap(browseRow))
          )
        )
      )
    ];
  }

  function paintResults() {
    clear(results).append(...(query.trim().length >= 2 ? renderSearch() : renderBrowse()));
    onPaint(results);
  }

  function paint() {
    paintSummary();
    paintResults();
  }

  async function expand(key, force = false) {
    if (key === expandedKey && !force) return;
    expandedKey = key;
    expanded = { state: key === null ? "idle" : "loading", teams: [] };
    paintResults();
    if (key === null) return;
    const mine = ++expandRun;
    try {
      const reply = await api.leagueTeams(key);
      if (mine !== expandRun) return;
      expanded = reply.degraded
        ? { state: "degraded", teams: [] }
        : { state: "ok", teams: reply.teams };
    } catch {
      if (mine !== expandRun) return;
      expanded = { state: "degraded", teams: [] };
    }
    paintResults();
  }

  async function runSearch() {
    const mine = ++searchRun;
    search = { state: "loading", teams: [], partial: false };
    paintResults();
    try {
      const reply = await api.searchTeams(debounced);
      if (mine !== searchRun) return;
      search = { state: "ok", teams: reply.teams ?? [], partial: reply.partial === true };
    } catch {
      if (mine !== searchRun) return;
      search = { state: "error", teams: [], partial: false };
    }
    paintResults();
  }

  input.addEventListener("input", () => {
    query = input.value;
    clearTimeout(timer);
    const trimmed = query.trim();
    if (trimmed.length < 2) {
      searchRun++;
      debounced = trimmed;
      paintResults();
      return;
    }
    timer = setTimeout(() => {
      debounced = trimmed;
      runSearch();
    }, SEARCH_DELAY_MS);
  });

  const root = settingSection(
    { title: "Following", id: "sp-following-title" },
    summary,
    h("div", { class: "sp-find" }, input),
    results
  );
  paint();
  return { el: root, repaint: paint };
}
