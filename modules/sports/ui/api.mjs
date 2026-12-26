const OWN_PHOTO = "headline:";

/** Calls the Sports routes and turns every failure into an error with a status. */
export function sportsApi(client) {
  async function call(method, path, body) {
    let reply;
    try {
      reply = await client.request(method, path, body);
    } catch (error) {
      if (!Number.isInteger(error?.status)) throw error;
      reply = { status: error.status, body: error.body };
    }
    if (!(reply && typeof reply.status === "number" && "body" in reply)) {
      reply = { status: 200, body: reply };
    }
    if (reply.status >= 400) {
      const failure = new Error("Sports request failed");
      failure.status = reply.status;
      throw failure;
    }
    return reply.body;
  }
  return {
    overview: () => call("GET", "/overview"),
    standings: (competitionKey) =>
      call("GET", `/standings?competitionKey=${encodeURIComponent(competitionKey)}`),
    // A story photo, badge or logo by address, or an added source's own photo by `headline:<id>`.
    picture: async (key) => {
      const own = key.startsWith(OWN_PHOTO) ? key.slice(OWN_PHOTO.length) : null;
      const body = await call(
        "GET",
        own === null
          ? `/pictures?url=${encodeURIComponent(key)}`
          : `/headlines/${encodeURIComponent(own)}/photo`
      );
      const dataUrl =
        own === null ? body?.dataUrl : `data:${body?.contentType};base64,${body?.bodyBase64}`;
      if (typeof dataUrl !== "string" || !dataUrl.startsWith("data:image/"))
        throw new Error("Sports picture is unavailable");
      return dataUrl;
    },
    results: () => call("GET", "/results/latest"),
    catalog: () => call("GET", "/catalog"),
    follows: () => call("GET", "/follows"),
    standingsPreferences: () => call("GET", "/standings-preferences"),
    saveLastViewed: (lastViewed) => call("PUT", "/standings-preferences", { lastViewed }),
    resolveFollowTeam: (followId, sourceTeamId) =>
      call("POST", `/follows/${encodeURIComponent(followId)}/team`, { sourceTeamId })
  };
}

/** Reads the overview. The first read after a start can fail while scores are gathered, so it asks up to three more times. */
export async function readOverview(api, waitMs = 1000) {
  for (let left = 3; ; left -= 1) {
    try {
      return await api.overview();
    } catch (error) {
      if (left === 0) throw error;
      await new Promise((done) => setTimeout(done, waitMs));
    }
  }
}
