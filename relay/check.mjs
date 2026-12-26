// Asks the running server real questions: node check.mjs <address> [--flood]
// --flood also sends it more than it should answer, to see that it holds.
import assert from "node:assert/strict";

const [address, flood] = process.argv.slice(2);
const get = async (path) => {
  const response = await fetch(address + path, { headers: { "User-Agent": "GameTracker-check" }, signal: AbortSignal.timeout(20_000) });
  const text = await response.text();
  let body = text;
  try {
    body = JSON.parse(text);
  } catch {}
  return { status: response.status, body, cache: response.headers.get("cf-cache-status") };
};

async function good(path, right) {
  let answer;
  // A new version takes a moment to reach every Cloudflare location.
  for (let i = 0; i < 6; i++) {
    answer = await get(path);
    if (answer.status === 200) break;
    await new Promise((done) => setTimeout(done, 5_000));
  }
  assert.equal(answer.status, 200, `${path}: ${answer.status} ${JSON.stringify(answer.body).slice(0, 300)}`);
  assert.ok(right(answer.body), `${path}: ${JSON.stringify(answer.body).slice(0, 300)}`);
  console.log(`ok  ${path}  (${answer.body.length} rows, cache ${answer.cache})`);
}

await good("/v1/search?q=portal%202", (games) => games.some((g) => g.id === 72 && g.cover.image_id && g.platforms.length));
await good("/v1/games?ids=72", ([game]) => game.name === "Portal 2");
await good("/v1/steam/games?ids=620", (rows) => rows.some((row) => row.uid === "620" && row.game.id === 72));
await good("/v1/steam/ids?games=72", (rows) => rows.some((row) => row.uid === "620"));
await good("/v1/platforms", (rows) => rows.length > 100 && rows.every((row) => row.name));
assert.equal((await get("/v1/anything")).status, 400);

const again = await get("/v1/platforms");
console.log(`${again.cache === "HIT" ? "ok " : "NOT CACHED"} a repeat is answered by the cache (${again.cache})`);

if (flood) {
  const started = Date.now();
  const stamp = started.toString(36);
  const answers = await Promise.all(Array.from({ length: 400 }, (_, i) => get(`/v1/search?q=${stamp}%20${i}`).catch((e) => ({ status: 0, body: { error: e.name } }))));
  const seconds = (Date.now() - started) / 1000;
  const tally = {};
  for (const { status, body } of answers) {
    const kind = `${status} ${body.error ?? ""}`.trim();
    tally[kind] = (tally[kind] ?? 0) + 1;
  }
  const answered = answers.filter((a) => a.status === 200).length;
  console.log(`400 new searches at once: ${JSON.stringify(tally)} in ${seconds.toFixed(1)} s`);
  assert.ok(answered <= 4 * (seconds + 1), "IGDB was asked too fast");
  assert.ok(answers.some((a) => a.status === 429), "nothing was refused");
  await new Promise((done) => setTimeout(done, 15_000));
  await good(`/v1/search?q=tetris%20${stamp.slice(-2)}`, Array.isArray);
  console.log("ok  works again after the flood");
}
