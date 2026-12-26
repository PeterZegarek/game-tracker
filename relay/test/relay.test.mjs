// Runs the built server with a pretend Twitch and IGDB.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, beforeEach, test } from "node:test";
import { Miniflare, Response } from "miniflare";

let asked, tokens, igdb, twitch, mf;

beforeEach(async () => {
  asked = [];
  tokens = 0;
  igdb = () => Response.json([{ id: 1, name: "Sonic Mania" }]);
  twitch = () => Response.json({ access_token: `token-${tokens}`, expires_in: 5_000_000 });
  await mf?.dispose();
  mf = new Miniflare({
    workers: [
      {
        config: {
          name: "relay",
          compatibilityDate: "2026-12-01",
          manifest: { mainModule: "index.js", modules: { "index.js": { type: "esm", contents: readFileSync("dist/index.js", "utf8") } } },
          env: {
            IGDB: { type: "durable-object", worker: "relay", exportName: "Igdb" },
            PER_ADDRESS: { type: "rate-limit", namespace: "1", simple: { limit: 40, period: 10 } },
            TWITCH_CLIENT_ID: { type: "text", value: "the-id" },
            TWITCH_CLIENT_SECRET: { type: "text", value: "the-secret" },
          },
          exports: { Igdb: { type: "durable-object", storage: "sqlite" } },
        },
        dev: { stripCfConnectingIp: false, outboundService: { type: "fetcher", handler: internet } },
      },
    ],
  });
});
after(() => mf?.dispose());

async function internet(request) {
  const url = new URL(request.url);
  if (url.hostname === "id.twitch.tv") {
    tokens++;
    return twitch();
  }
  assert.equal(url.hostname, "api.igdb.com");
  const question = { at: Date.now(), path: url.pathname, token: request.headers.get("Authorization"), body: await request.text() };
  asked.push(question);
  return igdb(question);
}

const get = (path, address = "203.0.113.1", init = {}) =>
  mf.dispatchFetch(`https://relay.test${path}`, { ...init, headers: { "CF-Connecting-IP": address } });

test("the five questions reach IGDB as the app asks them today", async () => {
  const games = "name, first_release_date, cover.image_id, platforms.abbreviation, platforms.name";
  const inGame = "game.name, game.first_release_date, game.cover.image_id, game.platforms.abbreviation, game.platforms.name";
  for (const [path, endpoint, body] of [
    ["/v1/search?q=sonic%20mania", "games", `search "sonic mania"; fields ${games}; limit 25;`],
    ["/v1/games?ids=72,1020", "games", `fields ${games}; where id = (72,1020); limit 500;`],
    ["/v1/steam/games?ids=620,7", "external_games", `fields uid, ${inGame}; where uid = ("620","7") & external_game_source = 1; limit 500;`],
    ["/v1/steam/ids?games=72", "external_games", "fields game, uid; where game = (72) & external_game_source = 1; limit 500;"],
    ["/v1/platforms", "platforms", "fields id, name, abbreviation; limit 500;"],
  ]) {
    const response = await get(path);
    assert.equal(response.status, 200, path);
    assert.deepEqual(await response.json(), [{ id: 1, name: "Sonic Mania" }]);
    assert.match(response.headers.get("Cloudflare-CDN-Cache-Control"), /max-age=\d+/);
    assert.deepEqual([asked.at(-1).path, asked.at(-1).body], [`/v4/${endpoint}`, body]);
  }
  assert.equal(tokens, 1);
});

test("anything else is refused without asking IGDB", async () => {
  for (const path of [
    "/", "/v1/", "/v2/search?q=a", "/v4/games", "/v1/search", "/v1/search?q=", "/v1/search?q=%22%5C", `/v1/search?q=${"a".repeat(101)}`,
    "/v1/search?q=a&x=1", "/v1/search?q=a&q=b", "/v1/games?ids=", "/v1/games?ids=1;", "/v1/games?ids=1,,2", "/v1/games?ids=-1",
    `/v1/games?ids=${Array(101).fill(1)}`, "/v1/steam/games?ids=1)", "/v1/steam/ids?ids=1", "/v1/platforms?x=1",
  ]) {
    const response = await get(path);
    assert.equal(response.status, 400, path);
    assert.deepEqual(await response.json(), { error: "bad_request" });
  }
  assert.equal((await get("/v1/search?q=a", undefined, { method: "POST", body: "fields *;" })).status, 405);
  assert.equal(asked.length, 0);
});

test("search text can't break out of its quotes", async () => {
  await get(`/v1/search?q=${encodeURIComponent('a"; fields *; where \\"\n')}`);
  assert.ok(asked[0].body.startsWith('search "a; fields *; where"; fields name,'));
});

test("one address can't ask too fast, and others still can", async () => {
  const statuses = await Promise.all(Array.from({ length: 60 }, (_, i) => get(`/v1/nothing${i}`).then((r) => r.status)));
  assert.ok(statuses.every((status) => status === 400));
  const flood = await Promise.all(
    Array.from({ length: 60 }, (_, i) => get(`/v1/search?q=${i}`, `2001:db8:1:2:${i.toString(16)}::1`).then(async (r) => [r.status, await r.json()])),
  );
  const refused = flood.filter(([status]) => status === 429);
  assert.ok(refused.length >= 20, `${refused.length} refused`);
  assert.deepEqual(refused[0][1], { error: "slow_down" });
  await new Promise((done) => setTimeout(done, 1000));
  assert.equal((await get("/v1/search?q=tetris", "198.51.100.7")).status, 200);
});

test("IGDB never gets more than 4 questions in a second, however many ask", async () => {
  const answers = await Promise.all(
    Array.from({ length: 200 }, (_, i) => get(`/v1/search?q=${i}`, `198.51.100.${i}`).then((r) => [r.status, r.headers.get("Retry-After")])),
  );
  const good = answers.filter(([status]) => status === 200).length;
  assert.ok(good >= 15 && good <= 25, `${good} answered`);
  assert.ok(answers.every(([status, after]) => status === 200 || (status === 429 && Number(after) > 0)));
  asked.slice(4).forEach((question, i) => assert.ok(question.at - asked[i].at >= 950, `${question.at - asked[i].at} ms for 5`));
});

test("a cancelled token is replaced once", async () => {
  igdb = ({ token }) => (token === "Bearer token-1" ? new Response("", { status: 401 }) : Response.json([]));
  assert.equal((await get("/v1/platforms")).status, 200);
  assert.equal(tokens, 2);
});

test("when IGDB is down the app hears it, and nothing is kept", async () => {
  igdb = () => new Response("oops", { status: 500 });
  const response = await get("/v1/platforms");
  assert.equal(response.status, 502);
  assert.deepEqual(await response.json(), { error: "down" });
  assert.equal(response.headers.get("Cache-Control"), "no-store");
  assert.equal(response.headers.get("Cloudflare-CDN-Cache-Control"), null);
});

test("a crowd doesn't reach Twitch while it refuses the keys", async () => {
  twitch = () => new Response("", { status: 403 });
  const statuses = [];
  for (let i = 0; i < 5; i++) statuses.push((await get(`/v1/search?q=${i}`)).status);
  assert.deepEqual(statuses, Array(5).fill(502));
  assert.equal(tokens, 1);
  assert.equal(asked.length, 0);
});
