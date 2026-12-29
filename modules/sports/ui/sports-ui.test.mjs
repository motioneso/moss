import assert from "node:assert/strict";
import test from "node:test";
import { readOverview, sportsApi } from "./api.mjs";
import { gamesOnNow, hasLiveGame } from "./gameday.mjs";
import { buildStandingsPickerGroups } from "./picker.mjs";
import { createImages } from "./images.mjs";
import { followedTeamIndex, isFollowed } from "./ranking.mjs";
import { hasRealPoints } from "./standings.mjs";
import { splitStories, storySummary, storyPool } from "./stories.mjs";
import { nextGameOf, orderFollowedCards } from "./teams.mjs";
import {
  ELSEWHERE_SCORES_MAX,
  TONIGHT_ROWS_MAX,
  deriveGamePhase,
  hasGameStartedToday,
  selectScoreRows,
  selectTonightRows
} from "./today-desk.mjs";
import { buildDesk } from "./today.mjs";

const locale = { timezone: "America/New_York", region: "en-US" };
const now = new Date("2026-11-17T20:00:00Z");
const side = (id, name = id) => ({
  teamKey: id,
  sourceTeamId: id,
  name,
  shortName: name,
  score: 1,
  crestUrl: null
});
const game = (id, state, startsAt, extra = {}) => ({
  id,
  competitionKey: "nfl",
  state,
  startsAt,
  statusDetail: state === "final" ? "Final" : "7:00 PM",
  recap: null,
  home: side(`h${id}`),
  away: side(`a${id}`),
  ...extra
});
const data = (games, extra = {}) => ({
  hero: { mode: "none" },
  scoreboard: [{ competitionKey: "nfl", competitionLabel: "NFL", games }],
  followed: [],
  followedLeagues: [],
  followedTeams: [],
  followedLeagueCards: [],
  topStories: [],
  standings: [],
  leagueNews: [],
  ...extra
});

test("a followed team is matched on its permanent id only", () => {
  const index = followedTeamIndex([
    { competitionKey: "nfl", sourceTeamId: "12", teamKey: "nyg" },
    { competitionKey: "nfl", sourceTeamId: null, teamKey: "dal" }
  ]);
  assert.equal(isFollowed(index, "nfl", "12"), true);
  assert.equal(isFollowed(index, "nfl", "nyg"), false);
  assert.equal(isFollowed(index, "nfl", null), false);
});

test("game phase follows the viewer's local day and the postponed words", () => {
  assert.equal(deriveGamePhase(game("1", "pre", "2026-11-18T01:00:00Z"), now, locale), "tonight");
  assert.equal(deriveGamePhase(game("2", "pre", "2026-11-19T01:00:00Z"), now, locale), "upcoming");
  assert.equal(
    deriveGamePhase(
      game("3", "pre", "2026-11-18T01:00:00Z", { statusDetail: "Postponed" }),
      now,
      locale
    ),
    "postponed"
  );
  assert.equal(deriveGamePhase(game("4", "live", "2026-11-17T19:00:00Z"), now, locale), "live");
});

test("scores put followed games first and cap the rest", () => {
  const games = Array.from({ length: 7 }, (_, i) =>
    game(String(i), "final", `2026-11-17T1${i}:00:00Z`)
  );
  games.push(game("mine", "final", "2026-11-17T09:00:00Z", { home: side("42", "Mine") }));
  const followed = followedTeamIndex([
    { competitionKey: "nfl", sourceTeamId: "42", teamKey: "mine" }
  ]);
  const { followedRows, elsewhereRows } = selectScoreRows(data(games), followed, now, locale);
  assert.deepEqual(
    followedRows.map((r) => r.game.id),
    ["mine"]
  );
  assert.equal(elsewhereRows.length, ELSEWHERE_SCORES_MAX);
});

test("tonight caps at six and lists postponed games from today", () => {
  const games = Array.from({ length: 9 }, (_, i) =>
    game(String(i), "pre", `2026-11-17T2${i % 4}:30:00Z`)
  );
  games.push(game("pp", "pre", "2026-11-17T23:00:00Z", { statusDetail: "Postponed" }));
  const { tonightRows, postponedRows } = selectTonightRows(
    data(games),
    followedTeamIndex([]),
    now,
    locale
  );
  assert.equal(tonightRows.length, TONIGHT_ROWS_MAX);
  assert.deepEqual(
    postponedRows.map((r) => r.game.id),
    ["pp"]
  );
});

test("a game live or finished today means the quiet-night line steps aside", () => {
  assert.equal(
    hasGameStartedToday(data([game("1", "final", "2026-11-17T17:00:00Z")]), now, locale),
    true
  );
  assert.equal(
    hasGameStartedToday(data([game("1", "pre", "2026-11-17T23:00:00Z")]), now, locale),
    false
  );
});

test("the desk is empty only when there is nothing to show", () => {
  const ctx = { locale, navigate() {} };
  assert.equal(buildDesk(data([]), ctx, now), null);
});

test("a game more than 15 minutes from kickoff stays out of the score bar", () => {
  const soon = new Date(Date.now() + 5 * 60_000).toISOString();
  const later = new Date(Date.now() + 3 * 3_600_000).toISOString();
  const entry = (g) => ({ game: g, competitionLabel: "NFL" });
  const games = gamesOnNow({
    ...data([]),
    hero: {
      mode: "gameday",
      games: [entry(game("a", "pre", soon)), entry(game("b", "pre", later))]
    }
  });
  assert.deepEqual(
    games.map((e) => e.game.id),
    ["a"]
  );
  assert.deepEqual(gamesOnNow(data([])), []);
});

test("polling is wanted only while something is live", () => {
  assert.equal(hasLiveGame(data([game("1", "final", "2026-11-17T17:00:00Z")])), false);
  assert.equal(hasLiveGame(data([game("1", "live", "2026-11-17T17:00:00Z")])), true);
  assert.equal(hasLiveGame(undefined), false);
});

test("followed cards order live first, then in season", () => {
  const cards = [
    { id: "idle", status: "idle", stories: [], competitionKey: "nfl" },
    { id: "live", status: "live", stories: [], competitionKey: "nfl" }
  ];
  assert.equal(orderFollowedCards(cards, Date.now())[0].id, "live");
});

test("the picker lists followed leagues first and leaves out unchosen ones", () => {
  const catalog = [
    { competitionKey: "nfl", kind: "league", sportLabel: "Football", regionLabel: "US" },
    { competitionKey: "nba", kind: "league", sportLabel: "Basketball", regionLabel: "US" },
    { competitionKey: "mlb", kind: "league", sportLabel: "Baseball", regionLabel: "US" }
  ];
  const groups = buildStandingsPickerGroups(catalog, [{ competitionKey: "nba" }], ["nfl", "nba"]);
  assert.equal(groups[0].label, "Following");
  assert.deepEqual(
    groups.slice(1).map((g) => g.label),
    ["Football"]
  );
});

test("the api turns failures into errors with a status and wraps the saved view", async () => {
  const seen = [];
  const client = {
    async request(method, path, body) {
      seen.push([method, path, body]);
      if (path === "/overview") return { status: 503, body: {} };
      return { status: 200, body: { ok: true } };
    }
  };
  const api = sportsApi(client);
  await assert.rejects(api.overview(), (error) => error.status === 503);
  await api.standings("nfl");
  await api.resolveFollowTeam("f 1", "9");
  assert.deepEqual(seen[1], ["GET", "/standings?competitionKey=nfl", undefined]);
  assert.deepEqual(seen[2], ["POST", "/follows/f%201/team", { sourceTeamId: "9" }]);
});

test("a summary that repeats the title is left out", () => {
  assert.equal(storySummary({ title: "Star returns", summary: " star returns " }), "");
  assert.equal(
    storySummary({ title: "Star returns", summary: "Back in January." }),
    "Back in January."
  );
  assert.equal(storySummary({ title: "Star returns" }), "");
});

test("a story with a real photo leads, and a badge graphic never does", () => {
  const story = (id, extra = {}) => ({ id, competitionKey: "nfl", title: id, url: id, ...extra });
  const pool = storyPool({
    topStories: [story("drawn", { imageUrl: "https://a.espncdn.com/stitcher/x.png" })],
    leagueNews: [],
    followed: followedTeamIndex([])
  });
  const photo = story("photo", { imageUrl: "https://a.espncdn.com/photo/1.jpg" });
  const { lead, top, rest } = splitStories([...pool, photo]);
  assert.equal(lead.id, "photo");
  assert.deepEqual(
    top.map((s) => s.id),
    ["drawn"]
  );
  assert.deepEqual(rest, []);
});

test("games-behind numbers are not shown as points", () => {
  const group = (...points) => ({
    sections: [{ rows: points.map((value) => ({ points: value })) }]
  });
  assert.equal(hasRealPoints(group(30, 28, null)), true);
  assert.equal(hasRealPoints(group(-3.5, 0)), false);
  assert.equal(hasRealPoints(group(null)), false);
});

test("a team without a next match takes it from the scoreboard", () => {
  const later = new Date(Date.now() + 3_600_000).toISOString();
  const g = game("1", "pre", later, { home: side("lal", "Lakers"), away: side("bos", "Celtics") });
  const card = { competitionKey: "nfl", teamKey: "lal", nextMatch: null };
  const next = nextGameOf(card, data([g]).scoreboard);
  assert.equal(next?.homeAway, "home");
  assert.equal(next?.opponentName, "Celtics");
});

test("pictures are asked for by address, and a source's own photo by headline", async () => {
  const seen = [];
  const api = sportsApi({
    async request(method, path) {
      seen.push(path);
      if (path.startsWith("/pictures")) return { dataUrl: "data:image/png;base64,AA" };
      return { status: 200, body: { contentType: "image/jpeg", bodyBase64: "BB" } };
    }
  });
  assert.equal(await api.picture("https://a.espncdn.com/i/x.png"), "data:image/png;base64,AA");
  assert.equal(await api.picture("headline:h 1"), "data:image/jpeg;base64,BB");
  assert.deepEqual(seen, [
    "/pictures?url=https%3A%2F%2Fa.espncdn.com%2Fi%2Fx.png",
    "/headlines/h%201/photo"
  ]);
});

test("the overview is asked for up to three more times, then the failure stands", async () => {
  let calls = 0;
  const failing = (times) => ({
    overview: async () => {
      calls += 1;
      if (calls <= times) throw new Error("failed");
      return { calls };
    }
  });
  assert.deepEqual(await readOverview(failing(3), 0), { calls: 4 });
  calls = 0;
  await assert.rejects(readOverview(failing(4), 0));
  assert.equal(calls, 4);
});

test("a picture reaches every part of the page that waits for it", async () => {
  const image = (url) => {
    const at = { "data-img": url };
    return { getAttribute: (name) => at[name] ?? null, setAttribute: (name, v) => (at[name] = v) };
  };
  const part = (...images) => ({ images, querySelectorAll: () => images });
  const waiting = [];
  const images = createImages({
    picture: (url) => new Promise((done) => waiting.push(() => done(`data:${url}`)))
  });
  const first = part(image("a"), image("b"), image("c"), image("d"));
  const second = part(image("e"), image("a"));
  images.hydrate(first);
  images.hydrate(second);
  while (waiting.length > 0) {
    waiting.shift()();
    await new Promise((done) => setTimeout(done));
  }
  assert.deepEqual(
    [...first.images, ...second.images].map((img) => img.getAttribute("src")),
    ["data:a", "data:b", "data:c", "data:d", "data:e", "data:a"]
  );
});
