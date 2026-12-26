// Looks games up on IGDB for copies of the app without their own Twitch keys.
// Cloudflare's cache sits in front of this: it only runs for a new question.

import { read } from "./questions";

export { Igdb } from "./igdb";

export default {
  async fetch(request, env) {
    if (request.method !== "GET") return refuse(405, "bad_request");
    const question = read(new URL(request.url));
    if (!question) return refuse(400, "bad_request");

    const { success } = await env.PER_ADDRESS.limit({ key: household(request.headers.get("CF-Connecting-IP") ?? "") });
    if (!success) return refuse(429, "slow_down", 10);

    const answer = await env.IGDB.getByName("igdb", { locationHint: "enam" }).ask(question);
    if ("error" in answer) return refuse(answer.error === "down" ? 502 : 429, answer.error, answer.retryAfter);
    return new Response(answer.games, {
      headers: {
        "Content-Type": "application/json",
        // Only Cloudflare reads this one. An old answer beats none while IGDB is down.
        "Cloudflare-CDN-Cache-Control": `public, max-age=${question.keep}, stale-if-error=${7 * 24 * 60 * 60}`,
        "Cache-Control": "no-store",
      },
    });
  },
} satisfies ExportedHandler<Env>;

function refuse(status: number, error: string, retryAfter?: number): Response {
  const headers = new Headers({ "Cache-Control": "no-store" });
  if (retryAfter) headers.set("Retry-After", String(retryAfter));
  return Response.json({ error }, { status, headers });
}

/** One IPv6 connection has a whole /64 of addresses, so those count as one. */
function household(address: string): string {
  if (!address.includes(":")) return address;
  const [start, end] = address.split("::");
  const groups = start.split(":");
  if (end !== undefined) {
    const last = end ? end.split(":") : [];
    while (groups.length + last.length < 8) groups.push("0");
    groups.push(...last);
  }
  return groups.slice(0, 4).join(":");
}
