import assert from "node:assert/strict";
import test from "node:test";
import * as v from "./view.mjs";
import { newsApi } from "./screen-api.mjs";
import { leadArtSvg, leadArtPalette, drawLeadContours } from "./lead-art.mjs";

const story = (id, extra = {}) => ({
  id,
  sourceKey: "s1",
  sourceLabel: "Wire",
  topicKey: null,
  topicLabel: null,
  topicLabels: [],
  title: `Story ${id}`,
  url: `https://example.com/${id}`,
  publishedAt: "2026-11-17T10:00:00.000Z",
  imageUrl: null,
  faviconUrl: null,
  summary: "",
  ...extra
});
const pic = (id) => `/api/news/images/${id}`;
const feedback = () => "";
const labelFor = (key) => ({ us: "U.S." })[key] ?? key;

test("the lead is the first top story with a picture and a summary, and no story repeats", () => {
  const top = [story("a"), story("b", { imageUrl: pic("b"), summary: "dek" }), story("c")];
  const pictured = ["d", "e", "f", "g", "h", "i", "j"].map((id) =>
    story(id, { imageUrl: pic(id) })
  );
  const plain = Array.from({ length: 20 }, (_, i) => story(`p${i}`));
  const ranked = [...top, ...plain, ...pictured];
  const plan = v.composePage({
    topStories: top,
    ranked,
    groups: [{ sourceKey: "s1", headlines: ranked }]
  });
  assert.equal(plan.lead.id, "b");
  assert.deepEqual(
    plan.top.map((h) => h.id),
    ["a", "c"]
  );
  assert.equal(plan.cards.length, 6);
  assert.ok(plan.cards.every((h) => h.imageUrl));
  assert.equal(plan.briefs.length, 12);
  assert.equal(plan.sources[0].headlines.length, 5);
  const ids = [
    plan.lead,
    ...plan.top,
    ...plan.cards,
    ...plan.briefs,
    ...plan.sources[0].headlines
  ].map((h) => h.id);
  assert.equal(new Set(ids).size, ids.length);
});

test("without pictures the first top story leads, and one leftover adds no source section", () => {
  const ranked = Array.from({ length: 18 }, (_, i) => story(`p${i}`));
  const plan = v.composePage({
    topStories: ranked.slice(0, 5),
    ranked,
    groups: [{ sourceKey: "s1", headlines: ranked }]
  });
  assert.equal(plan.lead.id, "p0");
  assert.deepEqual(plan.cards, []);
  assert.equal(plan.briefs.length, 12);
  assert.deepEqual(plan.sources, []);
});

test("story age reads in minutes, hours and days, and a bad time shows nothing", () => {
  const now = Date.parse("2026-11-17T12:00:00.000Z");
  assert.equal(v.ago("2026-11-17T11:59:40.000Z", now), "Just now");
  assert.equal(v.ago("2026-11-17T11:15:00.000Z", now), "45m ago");
  assert.equal(v.ago("2026-11-17T09:00:00.000Z", now), "3h ago");
  assert.equal(v.ago("2026-11-14T11:00:00.000Z", now), "3d ago");
  assert.equal(v.ago(null, now), "");
});

test("source groups interleave one story from each source at a time", () => {
  const out = v.interleaveGroups([
    { headlines: [story("a1"), story("a2")] },
    { headlines: [story("b1")] }
  ]);
  assert.deepEqual(
    out.map((h) => h.id),
    ["a1", "b1", "a2"]
  );
});

test("a topic filter matches the key, the label and the story's own labels, ignoring case", () => {
  const h = story("a", { topicLabel: "U.S.", topicLabels: ["U.S."] });
  assert.ok(v.matchesTopic(h, "us", labelFor));
  assert.ok(v.matchesTopic(h, null, labelFor));
  assert.ok(!v.matchesTopic(h, "world", labelFor));
  assert.ok(v.matchesTopic(story("b", { topicKey: "WORLD" }), "world", labelFor));
});

test("a dismissed story leaves every list and the lead stories refill from the ranked list", () => {
  const ranked = ["a", "b", "c", "d", "e", "f", "g"].map((id) => story(id));
  const data = {
    topStories: ranked.slice(0, 5),
    rankedStories: ranked,
    sourceGroups: [{ sourceKey: "s1", headlines: ranked }],
    activeTopics: [],
    enabledSources: ["s1"],
    degraded: false
  };
  const out = v.withoutStories(data, new Set(["a"]));
  assert.deepEqual(
    out.topStories.map((h) => h.id),
    ["b", "c", "d", "e", "f"]
  );
  assert.ok(!out.rankedStories.some((h) => h.id === "a"));
  assert.ok(!out.sourceGroups[0].headlines.some((h) => h.id === "a"));
  assert.equal(v.withoutStories(data, new Set()), data);
});

test("the kicker joins the source and the topic labels", () => {
  assert.equal(v.kicker(story("a")), "Wire");
  assert.equal(v.kicker(story("a", { topicLabel: "Tech" })), "Wire · Tech");
  assert.equal(
    v.kicker(story("a", { topicLabels: ["Tech", "Science"], topicLabel: "Tech" })),
    "Wire · Tech · Science"
  );
});

test("story text is escaped and only web links are written", () => {
  const nasty = story("a", {
    title: "<img src=x onerror=1>",
    url: "javascript:alert(1)",
    summary: "a & b"
  });
  const html =
    v.front({ lead: nasty, top: [nasty] }, feedback) +
    v.cards([nasty], feedback) +
    v.briefs([nasty], feedback);
  assert.ok(!html.includes("<img src=x"));
  assert.ok(html.includes("&lt;img src=x onerror=1&gt;"));
  assert.ok(!html.includes("javascript:"));
});

const base = {
  topStories: [],
  rankedStories: [],
  sourceGroups: [],
  activeTopics: [],
  enabledSources: ["s1"],
  degraded: false
};
const page = (data, extra = {}) =>
  v.pageHtml({
    data,
    filter: null,
    labelFor,
    feedbackHtml: feedback,
    receipt: "",
    failed: false,
    ...extra
  });

test("the page waits only while the first fetch has stored nothing", () => {
  assert.equal(v.awaitingFirstFetch({ ...base, degraded: true }), true);
  assert.equal(v.awaitingFirstFetch(base), false);
  assert.equal(v.awaitingFirstFetch({ ...base, degraded: true, enabledSources: [] }), false);
  const group = { sourceKey: "s1", label: "Wire", headlines: [story("a")] };
  assert.equal(v.awaitingFirstFetch({ ...base, degraded: true, sourceGroups: [group] }), false);
});

test("the empty states say what is wrong and offer the way out", () => {
  const none = page({ ...base, enabledSources: [] });
  assert.match(none, /No sources yet/);
  assert.match(none, /data-nav="\/settings\/news"/);
  assert.match(page({ ...base, degraded: true }), /Your sources did not respond/);
  assert.match(page(base), /No stories yet.*data-retry/);
  const filtered = page({ ...base, activeTopics: ["us"] }, { filter: "us" });
  assert.match(filtered, /No stories for U\.S\./);
  assert.match(filtered, /Show all stories/);
});

test("loading, a failed first load and a failed refresh each have their own shape", () => {
  assert.match(v.loadingLine(), /jds-load.*Loading news/);
  assert.match(v.failureState(), /News could not be loaded.*Try again/);
  assert.match(v.staleLine(), /News could not be refreshed\..*Try again/);
});

test("a loaded page shows the lead, the cards, the lists, the topics and the degraded note", () => {
  const stories = Array.from({ length: 30 }, (_, i) =>
    story(`s${i}`, i < 8 ? { imageUrl: pic(`s${i}`), summary: "dek" } : {})
  );
  const data = {
    ...base,
    topStories: stories.slice(0, 5),
    rankedStories: stories,
    sourceGroups: [
      {
        sourceKey: "s1",
        sourceLabel: "Wire",
        homepageUrl: "https://example.com",
        headlines: stories
      }
    ],
    activeTopics: ["us", "world"],
    degraded: true
  };
  const html = page(data);
  assert.equal((html.match(/jds-story-lead__title/g) ?? []).length, 1);
  assert.equal((html.match(/class="jds-story-top__item/g) ?? []).length, 4);
  assert.equal((html.match(/class="jds-story-card /g) ?? []).length, 3);
  assert.equal((html.match(/class="jds-story-line /g) ?? []).length, 12 + 5);
  assert.match(html, /More stories/);
  assert.match(html, /In brief/);
  assert.match(html, /From your sources/);
  assert.match(html, /Some sources did not respond/);
  assert.match(html, />U\.S\.</);
  assert.ok(!page({ ...data, activeTopics: [] }).includes("nw-topics"));
});

test("the Today widget draws nothing without stories and a lead plus three rows with them", () => {
  assert.equal(
    v.widgetHtml(base, feedback, () => ""),
    ""
  );
  const stories = ["a", "b", "c", "d", "e"].map((id) => story(id, { summary: "dek" }));
  const html = v.widgetHtml({ ...base, topStories: stories }, feedback, () => "<ART/>");
  assert.match(html, /aria-label="News desk"/);
  assert.match(html, /The wider world/);
  assert.match(html, /<ART\/>/);
  assert.equal((html.match(/class="jds-story-top__item/g) ?? []).length, 3);
});

test("picture requests reach only the two picture routes and need an image reply", async () => {
  const seen = [];
  const reply = (body) => ({ request: async (m, p) => (seen.push([m, p]), body) });
  const ok = newsApi(reply({ dataUrl: "data:image/png;base64,AAAA" }));
  assert.equal(await ok.picture("/api/news/images/abc-123"), "data:image/png;base64,AAAA");
  assert.equal(await ok.picture("/api/news/favicon/example.com"), "data:image/png;base64,AAAA");
  assert.deepEqual(seen, [
    ["GET", "/images/abc-123"],
    ["GET", "/favicon/example.com"]
  ]);
  for (const bad of [
    "/api/news/overview",
    "https://evil.test/x.png",
    "/api/news/images/../x",
    "/api/news/images/a/b"
  ]) {
    await assert.rejects(() => ok.picture(bad));
  }
  await assert.rejects(() =>
    newsApi(reply({ dataUrl: "javascript:1" })).picture("/api/news/images/a")
  );
  await assert.rejects(() => newsApi(reply({ nope: 1 })).picture("/api/news/images/a"));
});

test("feedback posts the story id and trims nothing the screen did not trim", async () => {
  const sent = [];
  const api = newsApi({
    request: async (m, p, b) => (sent.push([m, p, b]), { status: 200, body: {} })
  });
  await api.feedback("id1", "more_like_this");
  await api.feedback("id1", "less_like_this", "too much");
  assert.deepEqual(sent, [
    ["POST", "/story-feedback", { storyRef: "id1", kind: "more_like_this" }],
    ["POST", "/story-feedback", { storyRef: "id1", kind: "less_like_this", reason: "too much" }]
  ]);
  const failing = newsApi({ request: async () => ({ status: 404, body: { error: "x" } }) });
  await assert.rejects(() => failing.feedback("id1", "more_like_this"), { status: 404 });
});

test("lead art is stable for one story and varies by topic family", () => {
  const a = { topic: "World", headline: "x", publisher: "y" };
  assert.equal(leadArtSvg(a), leadArtSvg(a));
  assert.notEqual(leadArtSvg(a), leadArtSvg({ ...a, headline: "z" }));
  assert.equal(leadArtPalette("Tech"), "technology");
  assert.equal(leadArtPalette("unknown"), "world");
  assert.ok(drawLeadContours(1, "climate").length > 5);
  assert.match(leadArtSvg(a), /Moss topic artwork/);
});
