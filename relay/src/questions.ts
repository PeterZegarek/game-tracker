// The five questions the server answers. Copies of the app that are already out
// keep asking them, so a question under /v1/ can never change or go away.

export interface Question {
  endpoint: "games" | "external_games" | "platforms";
  /** In Apicalypse, IGDB's query language. */
  query: string;
  /** How long Cloudflare keeps the answer, in seconds. */
  keep: number;
}

const DAY = 24 * 60 * 60;
const MOST_IDS = 100;
const LONGEST_SEARCH = 100;
const GAME = ["name", "first_release_date", "cover.image_id", "platforms.abbreviation", "platforms.name"];
const FIELDS = GAME.join(", ");
const FIELDS_IN_GAME = GAME.map((field) => `game.${field}`).join(", ");
/** Steam in IGDB's list of stores. */
const STEAM = 1;

/** What the address asks for, or null if it isn't one of the five. */
export function read(url: URL): Question | null {
  switch (url.pathname) {
    case "/v1/search": {
      const text = searchText(only(url, "q"));
      return text ? { endpoint: "games", query: `search "${text}"; fields ${FIELDS}; limit 25;`, keep: DAY } : null;
    }
    case "/v1/games": {
      const ids = numbers(only(url, "ids"));
      return ids && { endpoint: "games", query: `fields ${FIELDS}; where id = (${ids.join(",")}); limit 500;`, keep: DAY };
    }
    case "/v1/steam/games": {
      const ids = numbers(only(url, "ids"));
      return (
        ids && {
          endpoint: "external_games",
          query: `fields uid, ${FIELDS_IN_GAME}; where uid = (${ids.map((id) => `"${id}"`).join(",")}) & external_game_source = ${STEAM}; limit 500;`,
          keep: DAY,
        }
      );
    }
    case "/v1/steam/ids": {
      const games = numbers(only(url, "games"));
      return (
        games && {
          endpoint: "external_games",
          query: `fields game, uid; where game = (${games.join(",")}) & external_game_source = ${STEAM}; limit 500;`,
          keep: DAY,
        }
      );
    }
    case "/v1/platforms":
      return url.search ? null : { endpoint: "platforms", query: "fields id, name, abbreviation; limit 500;", keep: 7 * DAY };
    default:
      return null;
  }
}

/** The one parameter a question takes. Extra ones would only dodge the cache. */
function only(url: URL, name: string): string | null {
  const given = [...url.searchParams];
  return given.length === 1 && given[0][0] === name ? given[0][1] : null;
}

function searchText(text: string | null): string | null {
  // Quotes and backslashes would break out of the search string.
  const cleaned = text?.replace(/["\\\p{Cc}]/gu, "").trim();
  return cleaned && cleaned.length <= LONGEST_SEARCH ? cleaned : null;
}

function numbers(list: string | null): number[] | null {
  if (!list || !/^\d{1,12}(,\d{1,12})*$/.test(list)) return null;
  const ids = list.split(",").map(Number);
  return ids.length <= MOST_IDS ? ids : null;
}
