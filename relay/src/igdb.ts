import { DurableObject } from "cloudflare:workers";
import type { Question } from "./questions";

export type Answer =
  | { games: string }
  /** `slow_down`: too many questions at once. `down`: Twitch or IGDB didn't answer. */
  | { error: "slow_down" | "down"; retryAfter: number };

interface Token {
  value: string;
  expiresAt: number;
}

/** IGDB allows 4 questions a second and 8 open at once. A little slower leaves room for uneven delivery. */
const GAP = 300;
const MOST_OPEN = 8;
/** Longer than this in line and the app is told to come back later. */
const LONGEST_WAIT = 5_000;
const TIMEOUT = 10_000;
/** Rest between tries while Twitch refuses, so a crowd here doesn't become one there. */
const TWITCH_PAUSE = 10_000;

/**
 * Asks IGDB. There is only one of these in the world, so its line covers
 * everyone, and it alone holds the Twitch token.
 */
export class Igdb extends DurableObject<Env> {
  private nextTurn = 0;
  private open = 0;
  private token?: Token;
  private renewing?: Promise<Token>;
  private twitchFailedAt = -Infinity;

  async ask(question: Question): Promise<Answer> {
    try {
      const answer = await this.askOnce(question);
      if (answer !== "token cancelled") return answer;
      const again = await this.askOnce(question);
      return again === "token cancelled" ? { error: "down", retryAfter: 60 } : again;
    } catch {
      return { error: "down", retryAfter: 60 };
    }
  }

  private async askOnce(question: Question): Promise<Answer | "token cancelled"> {
    // Before getting in line, so a renewal doesn't bunch up the ones behind it.
    const token = await this.currentToken();

    const now = Date.now();
    const turn = Math.max(now, this.nextTurn);
    if (turn - now > LONGEST_WAIT) {
      return { error: "slow_down", retryAfter: Math.ceil((turn - now) / 1000) };
    }
    this.nextTurn = turn + GAP;
    await scheduler.wait(turn - now);

    if (this.open >= MOST_OPEN) return { error: "slow_down", retryAfter: 2 };
    this.open++;
    try {
      const response = await fetch(`https://api.igdb.com/v4/${question.endpoint}`, {
        method: "POST",
        headers: { "Client-ID": this.env.TWITCH_CLIENT_ID.trim(), Authorization: `Bearer ${token.value}` },
        body: question.query,
        signal: AbortSignal.timeout(TIMEOUT),
      });
      if (response.status === 401) {
        // Unless someone else already replaced it.
        if (this.token === token) {
          this.token = undefined;
          await this.ctx.storage.delete("token");
        }
        return "token cancelled";
      }
      if (response.status === 429) return { error: "slow_down", retryAfter: 2 };
      if (!response.ok) return { error: "down", retryAfter: 60 };
      return { games: await response.text() };
    } finally {
      this.open--;
    }
  }

  private async currentToken(): Promise<Token> {
    this.token ??= await this.ctx.storage.get<Token>("token");
    if (this.token && this.token.expiresAt > Date.now()) return this.token;
    if (Date.now() - this.twitchFailedAt < TWITCH_PAUSE) throw new Error("Twitch failed a moment ago");
    // Everyone waiting shares one renewal.
    this.renewing ??= this.renew()
      .catch((error) => {
        this.twitchFailedAt = Date.now();
        throw error;
      })
      .finally(() => (this.renewing = undefined));
    return this.renewing;
  }

  private async renew(): Promise<Token> {
    const response = await fetch("https://id.twitch.tv/oauth2/token", {
      method: "POST",
      body: new URLSearchParams({
        client_id: this.env.TWITCH_CLIENT_ID.trim(),
        client_secret: this.env.TWITCH_CLIENT_SECRET.trim(),
        grant_type: "client_credentials",
      }),
      signal: AbortSignal.timeout(TIMEOUT),
    });
    if (!response.ok) throw new Error(`Twitch returned ${response.status}`);
    const body = await response.json<{ access_token: string; expires_in: number }>();
    // Renewed a minute early, so it never runs out in the middle of a question.
    this.token = { value: body.access_token, expiresAt: Date.now() + (body.expires_in - 60) * 1000 };
    await this.ctx.storage.put("token", this.token);
    return this.token;
  }
}
