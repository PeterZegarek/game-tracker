# Game search server

Looks games up on [IGDB](https://www.igdb.com) for copies of Game Tracker without their own Twitch keys. It is one Cloudflare Worker on the free plan. It keeps no record of what people search for.

| Address | Answer, straight from IGDB |
| --- | --- |
| `/v1/search?q=portal 2` | Up to 25 games by name |
| `/v1/games?ids=72,1020` | Games by IGDB id, 100 at most |
| `/v1/steam/games?ids=620` | Games by Steam app id, 100 at most |
| `/v1/steam/ids?games=72` | Steam app ids of IGDB games, 100 at most |
| `/v1/platforms` | Every platform |

Copies of the app that are already out keep using these, so never change or remove one. Add a new one instead.

Errors are `{"error": "bad_request" | "slow_down" | "down"}`, with `Retry-After` when it makes sense to try again. Past 100,000 requests in a day Cloudflare answers with its own error 1027 until midnight UTC. Stay on the free plan: the paid one charges for a flood.

- `src/questions.ts`: the five questions and what they become in IGDB's language.
- `src/igdb.ts`: the single line everyone waits in (IGDB allows 4 questions a second) and the Twitch token.
- `src/index.ts`: refuses everything else, and anyone asking too fast.

`npm ci`, then `npm run check` and `npm test`. To put it up, run the "Game search server" workflow from the Actions tab.

The Twitch keys live only in Cloudflare, under the Worker's Settings > Variables and Secrets, as `TWITCH_CLIENT_ID` and `TWITCH_CLIENT_SECRET`. To replace them, make a new secret in the Twitch console and paste it there. To switch the server off, turn off its address under Settings > Domains & Routes.
