/* global document */
import { moduleClient } from "./guest-bridge.mjs";
import { h, button } from "./dom.mjs";
import { loading } from "./settings-ui.mjs";
import { settingsApi } from "./settings-api.mjs";
import { createImages } from "./images.mjs";
import { emptyState } from "./parts.mjs";
import { sportsApi } from "./api.mjs";
import { mountFollows } from "./follows.mjs";
import { mountSources } from "./sources.mjs";
import { mountStandingsSettings } from "./standings-settings.mjs";

/** Shared lists the three sections read. Rosters load for every league that has a followed team. */
export function mountSettings({ root, api, picture }) {
  const images = createImages(
    { picture },
    { onFail: (img) => img.dispatchEvent(new Event("error")) }
  );
  const store = {
    competitions: [],
    competitionsByKey: new Map(),
    follows: [],
    teamsByCompetition: new Map(),
    reloadFollows: async () => {
      store.follows = (await api.follows()).follows ?? [];
      await loadRosters();
      repaintAll();
    }
  };
  let failed = false;
  let sections = null;

  const status = h("div", {});
  const body = h("div", {});
  root.replaceChildren(status, body);

  async function loadRosters() {
    const keys = new Set(
      store.follows.filter((f) => f.teamKey !== null).map((f) => f.competitionKey)
    );
    await Promise.all(
      [...keys]
        .filter((key) => !store.teamsByCompetition.has(key))
        .map(async (key) => {
          try {
            store.teamsByCompetition.set(key, (await api.leagueTeams(key)).teams ?? []);
          } catch {
            /* chips fall back to the saved team key */
          }
        })
    );
  }

  function repaintAll() {
    if (!sections) return;
    sections.follows.repaint();
    sections.sources.repaint();
  }

  function paintStatus() {
    status.replaceChildren();
    if (failed)
      status.append(
        emptyState({
          title: "Sports settings could not be loaded",
          action: button("Try again", { variant: "secondary", onClick: load })
        })
      );
    else if (!sections) status.append(loading("Loading Sports settings"));
  }

  async function load() {
    failed = false;
    paintStatus();
    try {
      const [catalog, follows] = await Promise.all([api.catalog(), api.follows()]);
      store.competitions = catalog.competitions ?? [];
      store.competitionsByKey = new Map(store.competitions.map((c) => [c.competitionKey, c]));
      store.follows = follows.follows ?? [];
    } catch {
      failed = true;
    }
    if (failed) return paintStatus();
    if (!sections) {
      sections = {
        follows: mountFollows({ api, store, onPaint: (el) => images.hydrate(el) }),
        sources: mountSources({ api, store }),
        standings: mountStandingsSettings({ api, store })
      };
      body.append(sections.follows.el, sections.sources.el, sections.standings.el);
      paintStatus();
    } else {
      repaintAll();
      sections.standings.repaint();
    }
    await loadRosters();
    repaintAll();
  }

  load();
  return { store };
}

if (typeof document !== "undefined" && document.getElementById("root")) {
  const client = moduleClient();
  mountSettings({
    root: document.getElementById("root"),
    api: settingsApi(client),
    picture: sportsApi(client).picture
  });
}
