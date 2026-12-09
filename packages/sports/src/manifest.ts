import {
  heartbeatSourceReadInputSchema,
  sportsResultQuerySchema,
  sportsResultResponseSchema
} from "@moss/shared";
import { sportsLatestResultTool } from "./results/tool.js";
import { sportsResultTemplate } from "./results/contract.js";
import {
  sportsPublicReadPresentation,
  sportsFollowPresentation,
  sportsUnfollowPresentation,
  sportsFollowRoutePresentation,
  sportsResolveTeamPresentation,
  sportsRemovalPresentation,
  sportsCoveragePresentation,
  sportsStandingsPresentation,
  sportsSourcePresentation
} from "./approval-presentation.js";
import { fileURLToPath } from "node:url";

import type { MossModuleManifest, ModuleAiRequirementManifest } from "@moss/module-sdk";
import {
  confirmSportsSourceSchema,
  createSportsFollowRequestSchema,
  createSportsFollowResponseSchema,
  deleteSportsCustomSourceSchema,
  deleteSportsSourcePhotosSchema,
  deleteSportsFollowResponseSchema,
  resolveSportsFollowTeamRequestSchema,
  resolveSportsFollowTeamResponseSchema,
  previewSportsSourceSchema,
  previewSportsSourceAssignmentsSchema,
  previewSportsSourceRecipeSchema,
  retrySportsSourceSchema,
  sportsCatalogResponseSchema,
  sportsNewsSourcesResponseSchema,
  sportsFollowsResponseSchema,
  sportsLeagueTeamsResponseSchema,
  sportsOverviewResponseSchema,
  sportsStandingsPreferencesResponseSchema,
  sportsStandingsResponseSchema,
  sportsTeamSearchResponseSchema,
  updateSportsStandingsPreferencesSchema,
  updateSportsSourceAssignmentsSchema,
  updateSportsEspnCoverageSchema,
  updateSportsSourceRecipeSchema
} from "@moss/shared";

import {
  authorizeSportsHeartbeatRead,
  sportsFollowedFactsTodayExecute,
  sportsHeartbeatNextFixturesExecute
} from "./briefing-tool.js";
import { sportsFollowTarget, sportsSourceTarget } from "./chat-targets.js";
import { collectSportsSourcesExportSection } from "./data-lifecycle.js";
import {
  sportsFollowTeamExecute,
  sportsConfirmSourceAssignmentsExecute,
  sportsConfirmSourceExecute,
  sportsConfirmSourceRecipeExecute,
  sportsListSourcesExecute,
  sportsPreviewSourceAssignmentsExecute,
  sportsPreviewSourceExecute,
  sportsRebuildSourceRecipeExecute,
  sportsRemoveSourceExecute,
  sportsRetrySourceExecute,
  sportsUnfollowTeamExecute,
  summarizeSportsConfirmSource,
  summarizeSportsConfirmSourceAssignments,
  summarizeSportsConfirmSourceRecipe,
  summarizeSportsFollowTeam,
  summarizeSportsRemoveSource,
  summarizeSportsRetrySource,
  summarizeSportsUnfollowTeam
} from "./chat-tools.js";
import { ESPN_FETCH_HOSTS, ESPN_IMAGE_HOSTS } from "./source/espn-source.js";

export const SPORTS_MODULE_ID = "sports";

// Same cadence as the pre-connector-SDK `SportsCache` TTL constants (now retired) — this slice
// is a mechanical migration, not a behavior change (docs/superpowers/specs/2026-07-04-module-dataset-connector-sdk.md).
const TEAMS_TTL_MS = 24 * 60 * 60 * 1000;
const SCOREBOARD_TTL_MS = 3 * 60 * 1000;
const STANDINGS_HEADLINES_SCHEDULE_TTL_MS = 10 * 60 * 1000;
// A published article's body is effectively immutable, so it caches far longer than the feed that
// surfaces it — one fetch per featured article, not per overview (#857). The cache key includes the
// article id, so a new feature just misses and fetches its own body.
const ARTICLE_BODY_TTL_MS = 6 * 60 * 60 * 1000;

// Input bound for the two auto-running follow tools' catalog keys (#1265 security QA
// BLOCKING-1b). Competition keys are lowercase alphanumeric with dots ("nfl", "eng.1"); ESPN team
// keys are a lowercased abbreviation, a numeric id, or the two joined by a dot when a short name
// is shared by two teams ("pac.413", espn-source.ts `listTeams`). Nothing in
// either shape can traverse or escape a URL path segment, which is where these values eventually
// land (espn-source.ts `getSchedule`). This is a schema-level belt only — the service still closes
// teamKey against the live league roster, and the URL site still percent-encodes.
const CATALOG_KEY_PATTERN = "^[a-z0-9.]{1,100}$";
const SOURCE_ID_PROPERTY = { type: "string", format: "uuid" } as const;

export const sportsModuleSqlMigrationDirectory = fileURLToPath(new URL("../sql", import.meta.url));

// #1572: same AI-availability gate shape as News' newsAddSourceRequirement, reused by
// module-registry's composition root to build the `availability.hasJsonModel` check.
export const sportsAddSourceRequirement = {
  service: "module.sports",
  capability: "json",
  tier: "economy"
} as const satisfies ModuleAiRequirementManifest;

export const sportsModuleManifest = {
  id: SPORTS_MODULE_ID,
  visualTemplates: [sportsResultTemplate],
  name: "Sports",
  version: "0.1.0",
  publisher: "Moss",
  lifecycle: "user-toggleable",
  compatibility: {
    jarv1s: ">=0.0.0"
  },
  availability: {
    defaultEnabled: true,
    required: false,
    supportsUserDisable: true
  },
  database: {
    migrations: [
      "sql/0133_sports_follows.sql",
      "sql/0185_sports_whole_league_dedupe.sql",
      "sql/0186_sports_whole_league_unique.sql",
      "sql/0190_sports_custom_sources.sql",
      "sql/0191_sports_public_source_runtime.sql",
      "sql/0192_sports_legacy_feed_assignments_verified.sql",
      "sql/0193_sports_legacy_feed_assignment_repair.sql",
      "sql/0196_sports_news_source_scopes.sql",
      "sql/0213_sports_reddit_sources.sql",
      "sql/0217_sports_follows_source_team_id.sql",
      "sql/0222_sports_source_photos.sql",
      "sql/0242_sports_follows_worker_select.sql"
    ],
    migrationDirectories: ["packages/sports/sql"],
    ownedTables: [
      "app.sports_follows",
      "app.sports_custom_sources",
      "app.sports_source_assignments",
      "app.sports_espn_source_assignments",
      "app.sports_policy_verdicts",
      "app.sports_headline_prefs"
    ]
  },
  features: [
    {
      id: "sports.heartbeat_source",
      description:
        "The next fixture of each followed team can appear in Moss check-ins. Check-ins read saved fixtures only and never call a sports provider.",
      errors: [
        {
          code: "sports_heartbeat_source_unavailable",
          class: "transient",
          description:
            "Sports could not be read for a check-in. Briefings settings shows Sports as unavailable and the next check tries again."
        }
      ]
    },
    {
      id: "sports.visual_result",
      description:
        "Chat reads latest available completed results over 90 days and can show saved scorecards with real permitted crests, score, competition, date, source and coverage. Missing sources retain text; history never refreshes scores.",
      errors: [
        {
          code: "needs_team",
          class: "validation",
          description:
            "Specify a team and competition when identity is missing or men's/women's teams are ambiguous."
        },
        {
          code: "unavailable",
          class: "transient",
          description:
            "Source or roster coverage is unavailable; keep text and explicitly retry the read later."
        }
      ]
    },
    {
      id: "sports.result_coverage",
      description:
        "Result reads use follows or explicit team/competition context. Ambiguous identities require clarification. Coverage names checked and failed competitions; unavailable coverage cannot establish the latest match overall."
    },
    {
      id: "sports.settings_sections",
      description:
        "Sports settings groups Following, News sources, Story preferences and Configure standings under consistent subsection headings. Saved story preferences can be edited or removed with labeled reason fields and shared controls."
    },
    {
      id: "sports.rotation_controls",
      description:
        "Pause or resume either hero carousel without stopping score updates. Hover, focus within and live reduced motion also stop rotation; internal focus moves stay paused. Explicit pause survives manual navigation and motion changes."
    },
    {
      id: "sports.approval_effects",
      description:
        "Sports approvals disclose source removal's coverage and photo loss, and unfollow's coverage removal. ESPN coverage replaces the whole list; an empty list turns headlines off."
    },
    {
      id: "sports.chat_app_actions",
      description:
        "App actions manage follows, coverage and standings with verified team and publisher names. Unresolved teams need a selection in Sports first. Source discovery, feed authorization and retention-touching reads remain blocked."
    },
    {
      // #2956: the Activity history line title for this module's structured calls.
      id: "structured.sports",
      description: "Ranked your sports stories"
    },
    {
      id: "sports.source_icons",
      description:
        "Each custom news source in Sports settings shows its own icon next to its name: a publication's favicon. Subreddits and any source without a usable icon show a neutral newspaper symbol instead."
    },
    {
      id: "sports.subreddit_sources",
      description:
        "The Add a source box in Sports settings also accepts a subreddit (r/nfl or a reddit.com link). Posts linking out to articles become headlines credited to the real publisher; self posts, media, and Reddit-only links are skipped."
    },
    {
      id: "sports.story_feedback",
      description:
        "Rate a sports story with More like this or Less like this from the dots that appear in its top-right corner while it is hovered or focused, on Today and on Sports. Less like this asks for a reason and hides the story."
    },
    {
      id: "sports.result_scorers",
      description:
        "A finished soccer or hockey game on Today and Sports shows home scorers, home logo, score, away logo, away scorers, home on the left. Soccer scorers carry goal minutes, as in Isak 6, 8; hockey has none and may list fewer names than goals."
    },
    {
      id: "sports.source_photos",
      description:
        "Your own sources' stories get a feed or article-page photo. Rows in Sports settings say if photos are working, none found, checking, or stopped working. Stop using Moss's photos forgets Moss's instruction; feed and article photos stay."
    },
    {
      id: "sports.team_identity",
      description:
        "Follows are tied to the provider's permanent team number, so two teams sharing a short name never swap scores. A team saved before that is put on hold and Sports asks once which team was meant; picking one brings it back."
    },
    {
      id: "sports.national_team_follows",
      description:
        "Following a team in a tournament, like a national team at the World Cup or a club in the Champions League, shows only that team's stories. The tournament is under Following in standings only while it is running."
    },
    {
      id: "sports.womens_leagues",
      description:
        "Sports covers more women's competitions: the English, Spanish, French and Dutch top leagues, Australia's A-League Women, the women's Champions League and European Championship, the Olympic tournament and the Concacaf W Gold Cup."
    },
    {
      id: "sports.wpbl_news",
      description:
        "The Women's Pro Baseball League can be followed for news from the league's own site. It has no scores or standings, so its standings area says none are available and its stories still show."
    },
    {
      id: "sports.refresh_trouble_notice",
      description:
        "Failed score, standings or story refreshes show an update warning; unavailable league standings say so. An empty degraded story hero says Sports information is unavailable."
    },
    {
      id: "sports.remembered_standings",
      description:
        "The standings picker opens the competition and division you last looked at, on any device, until you pick another. A finished tournament you last opened still opens."
    },
    {
      id: "sports.live_status_line",
      description:
        "A followed team's card shows the quarter, period, or inning and clock under a live score, on Today and Sports. This also makes the live card the same height as a card showing the team's next game."
    },
    {
      id: "sports.tonight_band",
      description:
        "Today's Tonight band lists games yet to start, followed teams first. With none left but a game live or finished today, it hides because the scores already show it. A quiet night shows only when no game today is upcoming, live or finished."
    }
  ],
  navigation: [
    {
      id: "sports",
      label: "Sports",
      description:
        "Follow selected teams, scores, schedules and standings. Initial loading and read failures are distinct from a quiet day; failed reads offer Retry.",
      path: "/sports",
      icon: "trophy",
      order: 35,
      permissionId: "sports.view"
    }
  ],
  settings: [
    {
      id: "sports.follows",
      label: "Sports",
      description:
        "Pick teams and leagues; add news sources (homepage or subreddit). Rows show photo status; Stop using Moss's photos forgets Moss's instruction, feed and article photos stay. A team saved before permanent numbers asks once which was meant.",
      path: "/settings?section=modules&module=sports",
      scope: "user",
      order: 35,
      permissionId: "sports.view",
      entry: "./settings"
    }
  ],
  permissions: [
    {
      id: "sports.view",
      label: "View sports",
      description: "Read the active actor's followed competitions/teams and public sports data.",
      scope: "user",
      actions: ["view"]
    },
    {
      id: "sports.follow",
      label: "Manage sports follows",
      description: "Create and delete the active actor's own sports follows.",
      scope: "user",
      actions: ["create", "delete"]
    },
    {
      id: "sports.sources",
      label: "Manage custom sports news sources",
      description:
        "Add, assign, and remove the active actor's own custom public news sources for sports, including publications and subreddits.",
      scope: "user",
      actions: ["create", "update", "delete"]
    }
  ],
  // #3065: provider retrieval stays outside; overview also syncs custom sources. Source
  // confirmation changes persistent fetch authority and keeps its explicit-approval boundary.
  routes: [
    {
      method: "GET",
      path: "/api/sports/catalog",
      chat: { access: "read", content: "outside" },
      responseSchema: sportsCatalogResponseSchema,
      permissionId: "sports.view"
    },
    {
      method: "GET",
      path: "/api/sports/leagues/:competitionKey/teams",
      chat: {
        access: "read",
        content: "outside",
        outbound: true,
        title: "Look up sports teams",
        presentation: sportsPublicReadPresentation("teams")
      },
      responseSchema: sportsLeagueTeamsResponseSchema,
      permissionId: "sports.view"
    },
    {
      method: "GET",
      path: "/api/sports/teams/search",
      // The query filters fixed catalog rosters locally; it is not sent to the provider.
      chat: { access: "read", content: "outside" },
      responseSchema: sportsTeamSearchResponseSchema,
      permissionId: "sports.view"
    },
    {
      method: "GET",
      path: "/api/sports/results/latest",
      chat: {
        access: "read",
        content: "outside",
        outbound: true,
        title: "Read latest available sports result",
        presentation: sportsPublicReadPresentation("results")
      },
      requestSchema: sportsResultQuerySchema,
      responseSchema: sportsResultResponseSchema,
      permissionId: "sports.view"
    },
    {
      method: "GET",
      path: "/api/sports/overview",
      chat: { access: "blocked", blockedBecause: "external_effect", content: "outside" },
      responseSchema: sportsOverviewResponseSchema,
      permissionId: "sports.view"
    },
    {
      method: "GET",
      path: "/api/sports/standings",
      chat: {
        access: "read",
        content: "outside",
        outbound: true,
        title: "Look up sports standings",
        presentation: sportsPublicReadPresentation("standings")
      },
      responseSchema: sportsStandingsResponseSchema,
      permissionId: "sports.view"
    },
    {
      method: "GET",
      path: "/api/sports/standings-preferences",
      // lastViewed.viewLabel comes from provider standings, even when stored as a preference.
      chat: { access: "read", content: "outside" },
      responseSchema: sportsStandingsPreferencesResponseSchema,
      permissionId: "sports.view"
    },
    {
      method: "PUT",
      path: "/api/sports/standings-preferences",
      // lastViewed.viewLabel comes from provider standings, even when stored as a preference.
      chat: {
        access: "write",
        title: "Change standings preferences",
        presentation: sportsStandingsPresentation,
        content: "outside"
      },
      requestSchema: updateSportsStandingsPreferencesSchema.body,
      responseSchema: updateSportsStandingsPreferencesSchema.response,
      permissionId: "sports.follow"
    },
    {
      method: "GET",
      path: "/api/sports/follows",
      chat: { access: "read", content: "outside" },
      responseSchema: sportsFollowsResponseSchema,
      permissionId: "sports.view"
    },
    {
      method: "POST",
      path: "/api/sports/follows",
      // Roster validation only fetches a fixed catalog URL; the team key is matched locally.
      chat: {
        access: "write",
        title: "Follow sports team or competition",
        presentation: sportsFollowRoutePresentation,
        content: "outside"
      },
      requestSchema: createSportsFollowRequestSchema,
      responseSchema: createSportsFollowResponseSchema,
      permissionId: "sports.follow"
    },
    {
      method: "POST",
      path: "/api/sports/follows/:id/team",
      // The saved catalog competition selects a public roster; sourceTeamId stays local.
      chat: {
        access: "write",
        title: "Identify followed sports team",
        presentation: sportsResolveTeamPresentation,
        content: "outside"
      },
      requestSchema: resolveSportsFollowTeamRequestSchema,
      responseSchema: resolveSportsFollowTeamResponseSchema,
      permissionId: "sports.follow"
    },
    {
      method: "DELETE",
      path: "/api/sports/follows/:id",
      chat: {
        access: "destructive",
        title: "Unfollow sports team or competition",
        content: "user_authored",
        target: sportsFollowTarget,
        presentation: sportsRemovalPresentation("follow")
      },
      responseSchema: deleteSportsFollowResponseSchema,
      permissionId: "sports.follow"
    },
    {
      method: "GET",
      path: "/api/sports/sources",
      chat: { access: "read", content: "outside", coveredBy: "sports.listSources" },
      responseSchema: sportsNewsSourcesResponseSchema,
      permissionId: "sports.view"
    },
    {
      method: "PUT",
      path: "/api/sports/sources/espn/coverage",
      chat: {
        access: "write",
        title: "Change ESPN sports coverage",
        presentation: sportsCoveragePresentation,
        content: "user_authored"
      },
      requestSchema: updateSportsEspnCoverageSchema.body,
      responseSchema: updateSportsEspnCoverageSchema,
      permissionId: "sports.sources"
    },
    {
      method: "POST",
      path: "/api/sports/sources/preview",
      chat: { access: "blocked", blockedBecause: "external_effect", content: "outside" },
      requestSchema: previewSportsSourceSchema.body,
      responseSchema: previewSportsSourceSchema,
      permissionId: "sports.sources"
    },
    {
      method: "POST",
      path: "/api/sports/sources",
      chat: { access: "blocked", blockedBecause: "external_effect", content: "outside" },
      requestSchema: confirmSportsSourceSchema.body,
      responseSchema: confirmSportsSourceSchema,
      permissionId: "sports.sources"
    },
    {
      method: "POST",
      path: "/api/sports/sources/:id/assignments/preview",
      chat: { access: "blocked", blockedBecause: "external_effect", content: "outside" },
      requestSchema: previewSportsSourceAssignmentsSchema.body,
      responseSchema: previewSportsSourceAssignmentsSchema,
      permissionId: "sports.sources"
    },
    {
      method: "PATCH",
      path: "/api/sports/sources/:id/assignments",
      chat: { access: "blocked", blockedBecause: "external_effect", content: "outside" },
      requestSchema: updateSportsSourceAssignmentsSchema.body,
      responseSchema: updateSportsSourceAssignmentsSchema,
      permissionId: "sports.sources"
    },
    {
      method: "POST",
      path: "/api/sports/sources/:id/retry",
      chat: { access: "blocked", blockedBecause: "external_effect", content: "outside" },
      responseSchema: retrySportsSourceSchema,
      permissionId: "sports.sources"
    },
    {
      method: "POST",
      path: "/api/sports/sources/:id/rebuild/preview",
      chat: { access: "blocked", blockedBecause: "external_effect", content: "outside" },
      responseSchema: previewSportsSourceRecipeSchema,
      permissionId: "sports.sources"
    },
    {
      method: "PATCH",
      path: "/api/sports/sources/:id/rebuild",
      chat: { access: "blocked", blockedBecause: "external_effect", content: "outside" },
      requestSchema: updateSportsSourceRecipeSchema.body,
      responseSchema: updateSportsSourceRecipeSchema,
      permissionId: "sports.sources"
    },
    {
      method: "DELETE",
      path: "/api/sports/sources/:id",
      chat: {
        access: "destructive",
        title: "Remove sports news source",
        content: "outside",
        target: sportsSourceTarget,
        presentation: sportsRemovalPresentation("source")
      },
      responseSchema: deleteSportsCustomSourceSchema,
      permissionId: "sports.sources"
    },
    {
      method: "DELETE",
      path: "/api/sports/sources/:id/photos",
      chat: {
        access: "destructive",
        title: "Forget sports source photo instructions",
        content: "outside",
        target: sportsSourceTarget,
        presentation: sportsRemovalPresentation("photo-instructions")
      },
      responseSchema: deleteSportsSourcePhotosSchema,
      permissionId: "sports.sources"
    },
    {
      method: "GET",
      path: "/api/sports/sources/:sourceId/icon",
      chat: {
        access: "read",
        content: "outside",
        outbound: true,
        title: "Load sports news source icon",
        presentation: sportsPublicReadPresentation("icon")
      },
      permissionId: "sports.view"
    },
    {
      method: "GET",
      path: "/api/sports/headlines/:headlineId/photo",
      // Reading or serving cached bytes updates vault lastServedAt and extends photo retention.
      chat: { access: "blocked", blockedBecause: "external_effect", content: "outside" },
      permissionId: "sports.view"
    }
  ],
  assistantActionFamilies: [
    {
      id: "sports_follows",
      label: "Sports follows",
      description: "Follow and unfollow the active actor's own teams and competitions.",
      defaultTier: "ask_each_time",
      allowedTiers: ["ask_each_time", "trusted_auto", "always_confirm"]
    },
    {
      id: "sports.sources",
      label: "Sports sources",
      description: "Add, update, retry, rebuild, and remove the active actor's sports sources.",
      defaultTier: "ask_each_time",
      allowedTiers: ["ask_each_time", "always_confirm"]
    }
  ],
  assistantTools: [
    sportsLatestResultTool,
    {
      name: "sports.heartbeatNextFixtures",
      description:
        "Background heartbeat read. Lists the next fixtures for the actor's followed teams from cached data only, with a change revision. Never contacts the sports provider.",
      permissionId: "sports.view",
      risk: "read",
      content: "outside",
      inputSchema: heartbeatSourceReadInputSchema,
      authorizeBackgroundRead: authorizeSportsHeartbeatRead,
      execute: sportsHeartbeatNextFixturesExecute
    },
    {
      name: "sports.followedFactsToday",
      description:
        "List compact, non-sensitive facts about the actor's followed teams/competitions playing today (one short line per follow). Read-only; briefing-oriented, not a live scores/schedule browser.",
      permissionId: "sports.view",
      risk: "read",
      content: "outside",
      inputSchema: {
        type: "object",
        properties: {
          timeZone: {
            type: "string",
            minLength: 1,
            maxLength: 100,
            description: "The briefing definition's IANA time zone, for local-day game phases."
          }
        }
      },
      execute: sportsFollowedFactsTodayExecute
    },
    {
      name: "sports.followTeam",
      actionLabel: "Follow sports team or competition",
      approvalPresentation: sportsFollowPresentation,
      description:
        "Follow a team or a whole competition (e.g. 'the Yankees' or 'the Premier League'). Resolve the name to a catalog competitionKey, plus a teamKey for a single team, through the sports catalog or search, then call this with those keys.",
      permissionId: "sports.follow",
      actionFamilyId: "sports_follows",
      risk: "write",
      executionPolicy: "auto",
      selfOperationGrant: "granted_at_install",
      inputSchema: {
        type: "object",
        properties: {
          competitionKey: {
            type: "string",
            minLength: 1,
            maxLength: 100,
            pattern: CATALOG_KEY_PATTERN,
            description: 'Catalog competition key, e.g. "nfl" or "eng.1"'
          },
          teamKey: {
            type: "string",
            maxLength: 100,
            pattern: CATALOG_KEY_PATTERN,
            description:
              "Catalog team key within the competition; omit to follow the whole competition"
          }
        },
        required: ["competitionKey"]
      },
      summarize: summarizeSportsFollowTeam,
      execute: sportsFollowTeamExecute
    },
    {
      name: "sports.unfollowTeam",
      actionLabel: "Unfollow sports team or competition",
      approvalPresentation: sportsUnfollowPresentation,
      description:
        "Stop following a team or competition previously followed. Requires the same competitionKey (and teamKey if a specific team) used to follow it.",
      permissionId: "sports.follow",
      actionFamilyId: "sports_follows",
      risk: "write",
      content: "user_authored",
      executionPolicy: "auto",
      selfOperationGrant: "granted_at_install",
      inputSchema: {
        type: "object",
        properties: {
          competitionKey: {
            type: "string",
            minLength: 1,
            maxLength: 100,
            pattern: CATALOG_KEY_PATTERN,
            description: 'Catalog competition key, e.g. "nfl" or "eng.1"'
          },
          teamKey: {
            type: "string",
            maxLength: 100,
            pattern: CATALOG_KEY_PATTERN,
            description:
              "Catalog team key within the competition; omit to unfollow the whole competition"
          }
        },
        required: ["competitionKey"]
      },
      summarize: summarizeSportsUnfollowTeam,
      execute: sportsUnfollowTeamExecute
    },
    {
      name: "sports.listSources",
      description:
        "List the active actor's bounded public sports sources, assignments, health, timestamps, and safe recovery status. Never returns recipes or opaque parameters.",
      permissionId: "sports.view",
      risk: "read",
      content: "outside",
      inputSchema: { type: "object", properties: {} },
      execute: sportsListSourcesExecute
    },
    {
      name: "sports.previewSource",
      description:
        "Preview and safely verify one public unauthenticated sports publisher and optional followed targets before confirmation. Returned headline samples are external publisher content.",
      permissionId: "sports.sources",
      risk: "read",
      content: "outside",
      externalContent: true,
      inputSchema: previewSportsSourceSchema.body,
      execute: sportsPreviewSourceExecute
    },
    {
      name: "sports.confirmSource",
      actionLabel: "Add sports news source",
      approvalPresentation: sportsSourcePresentation("new-source"),
      description:
        "Confirm a sports source from its actor-bound preview using the exact displayed publisher, hosts, targets, and authorization acknowledgement.",
      permissionId: "sports.sources",
      actionFamilyId: "sports.sources",
      risk: "write",
      selfOperationGrant: "confirm_always",
      inputSchema: confirmSportsSourceSchema.body,
      summarize: summarizeSportsConfirmSource,
      execute: sportsConfirmSourceExecute
    },
    {
      name: "sports.previewSourceAssignments",
      description:
        "Preview an exact replacement assignment set for one sports source. Added target samples are external publisher content.",
      permissionId: "sports.sources",
      risk: "read",
      content: "outside",
      externalContent: true,
      inputSchema: {
        type: "object",
        additionalProperties: false,
        properties: {
          sourceId: SOURCE_ID_PROPERTY,
          ...previewSportsSourceAssignmentsSchema.body.properties
        },
        required: ["sourceId", "assignments"]
      },
      execute: sportsPreviewSourceAssignmentsExecute
    },
    {
      name: "sports.confirmSourceAssignments",
      actionLabel: "Change sports source coverage",
      approvalPresentation: sportsSourcePresentation("assignment-replacement"),
      description:
        "Confirm the exact actor-bound sports source assignment replacement shown by the preview.",
      permissionId: "sports.sources",
      actionFamilyId: "sports.sources",
      risk: "write",
      selfOperationGrant: "confirm_always",
      inputSchema: {
        type: "object",
        additionalProperties: false,
        properties: { sourceId: SOURCE_ID_PROPERTY, ...confirmSportsSourceSchema.body.properties },
        required: ["sourceId", ...confirmSportsSourceSchema.body.required]
      },
      summarize: summarizeSportsConfirmSourceAssignments,
      execute: sportsConfirmSourceAssignmentsExecute
    },
    {
      name: "sports.rebuildSourceRecipe",
      description:
        "Preview a bounded safe rebuild of one saved sports source recipe without changing it. Samples are external publisher content.",
      permissionId: "sports.sources",
      risk: "read",
      content: "outside",
      externalContent: true,
      inputSchema: {
        type: "object",
        additionalProperties: false,
        properties: { sourceId: SOURCE_ID_PROPERTY },
        required: ["sourceId"]
      },
      execute: sportsRebuildSourceRecipeExecute
    },
    {
      name: "sports.confirmSourceRecipe",
      actionLabel: "Change sports source instructions",
      approvalPresentation: sportsSourcePresentation("recipe-rebuild"),
      description:
        "Confirm the exact actor-bound sports source recipe rebuild shown by the preview.",
      permissionId: "sports.sources",
      actionFamilyId: "sports.sources",
      risk: "write",
      selfOperationGrant: "confirm_always",
      inputSchema: {
        type: "object",
        additionalProperties: false,
        properties: { sourceId: SOURCE_ID_PROPERTY, ...confirmSportsSourceSchema.body.properties },
        required: ["sourceId", ...confirmSportsSourceSchema.body.required]
      },
      summarize: summarizeSportsConfirmSourceRecipe,
      execute: sportsConfirmSourceRecipeExecute
    },
    {
      name: "sports.retrySource",
      actionLabel: "Retry sports news source",
      approvalPresentation: sportsSourcePresentation("retry"),
      description:
        "Retry every verified target for one actor-owned sports source through pinned safe fetch with no browser.",
      permissionId: "sports.sources",
      actionFamilyId: "sports.sources",
      risk: "write",
      selfOperationGrant: "confirm_always",
      inputSchema: {
        type: "object",
        additionalProperties: false,
        properties: { sourceId: SOURCE_ID_PROPERTY },
        required: ["sourceId"]
      },
      summarize: summarizeSportsRetrySource,
      execute: sportsRetrySourceExecute
    },
    {
      name: "sports.removeSource",
      actionLabel: "Remove sports news source",
      approvalPresentation: sportsSourcePresentation("remove"),
      description: "Remove one actor-owned sports source and its assignments.",
      permissionId: "sports.sources",
      actionFamilyId: "sports.sources",
      risk: "destructive",
      content: "user_authored",
      selfOperationGrant: "confirm_always",
      inputSchema: {
        type: "object",
        additionalProperties: false,
        properties: { sourceId: SOURCE_ID_PROPERTY },
        required: ["sourceId"]
      },
      summarize: summarizeSportsRemoveSource,
      execute: sportsRemoveSourceExecute
    }
  ],
  dataLifecycle: {
    exportSections: [
      {
        key: "sportsSources",
        displayName: "Sports sources",
        collect: collectSportsSourcesExportSection
      }
    ],
    deletion: {
      strategy: "cascade",
      tables: [
        { table: "app.sports_follows" },
        { table: "app.sports_custom_sources" },
        { table: "app.sports_source_assignments" },
        { table: "app.sports_espn_source_assignments" },
        { table: "app.sports_policy_verdicts" },
        { table: "app.sports_headline_prefs" }
      ]
    }
  },
  externalSources: [
    {
      id: "espn",
      displayName: "ESPN",
      credential: "none" as const,
      fetchHosts: ESPN_FETCH_HOSTS,
      imageHosts: ESPN_IMAGE_HOSTS,
      datasets: [
        { key: "teams", ttlMs: TEAMS_TTL_MS, staleness: "degrade-empty" },
        { key: "scoreboard", ttlMs: SCOREBOARD_TTL_MS, staleness: "degrade-empty" },
        { key: "results", ttlMs: SCOREBOARD_TTL_MS, staleness: "degrade-empty" },
        {
          key: "standings",
          ttlMs: STANDINGS_HEADLINES_SCHEDULE_TTL_MS,
          staleness: "degrade-empty"
        },
        {
          key: "headlines",
          ttlMs: STANDINGS_HEADLINES_SCHEDULE_TTL_MS,
          staleness: "degrade-empty"
        },
        { key: "schedule", ttlMs: STANDINGS_HEADLINES_SCHEDULE_TTL_MS, staleness: "degrade-empty" },
        // Per-article body for the NewsBand featured hero (#857). MUST be declared here or the
        // dataset runtime throws "Unknown dataset" the moment the service requests it, 500ing the
        // whole overview — the adapter handling the key is not enough on its own.
        { key: "articleBody", ttlMs: ARTICLE_BODY_TTL_MS, staleness: "degrade-empty" }
      ]
    }
  ]
} satisfies MossModuleManifest;
