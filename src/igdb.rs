//! IGDB catalog lookups (https://api-docs.igdb.com).
//!
//! IGDB authenticates with a Twitch developer app. The client id and secret
//! come from the user's local config and are never compiled into the app.

use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use chrono::Datelike;
use serde::Deserialize;

const TOKEN_URL: &str = "https://id.twitch.tv/oauth2/token";
const API_URL: &str = "https://api.igdb.com/v4";

#[derive(Debug, Clone, PartialEq)]
pub struct Credentials {
    pub client_id: String,
    pub client_secret: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SearchResult {
    pub igdb_id: i64,
    pub title: String,
    pub release_year: Option<i32>,
    pub cover_url: Option<String>,
    /// IGDB platform ids, with names for display.
    pub platforms: Vec<(i64, String)>,
}

/// IGDB's community time-to-beat estimates, in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize)]
pub struct TimeToBeat {
    pub hastily: Option<i64>,
    pub normally: Option<i64>,
    pub completely: Option<i64>,
    /// How many people reported a time.
    pub count: Option<i64>,
}

struct CachedToken {
    client_id: String,
    token: String,
    expires_at: Instant,
}

/// Twitch tokens last about 60 days, so one token is reused across calls.
static TOKEN: Mutex<Option<CachedToken>> = Mutex::new(None);

/// How the errors start that the first launch guide words differently.
pub const NO_TWITCH: &str = "Could not reach Twitch";
pub const REJECTED: &str = "Twitch rejected the IGDB credentials";

/// One client for every request, so searches reuse the open connection
/// instead of making a new secure one each time.
fn http() -> &'static reqwest::Client {
    static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .expect("HTTP client should build")
    });
    &CLIENT
}

async fn access_token(creds: &Credentials) -> Result<String, String> {
    if let Some(cached) = TOKEN.lock().unwrap().as_ref()
        && cached.client_id == creds.client_id
        && cached.expires_at > Instant::now()
    {
        return Ok(cached.token.clone());
    }

    #[derive(Deserialize)]
    struct TokenResponse {
        access_token: String,
        expires_in: u64,
    }

    let response = http()
        .post(TOKEN_URL)
        .query(&[
            ("client_id", creds.client_id.trim()),
            ("client_secret", creds.client_secret.trim()),
            ("grant_type", "client_credentials"),
        ])
        .send()
        .await
        // without_url: the token URL carries the client secret, which must not end up on screen.
        .map_err(|e| format!("{NO_TWITCH}: {}", e.without_url()))?;
    if !response.status().is_success() {
        return Err(format!(
            "{REJECTED} ({}). Check the client id and secret in Settings.",
            response.status()
        ));
    }
    let body: TokenResponse = response.json().await.map_err(|e| e.without_url().to_string())?;

    // Renew a minute early so a token never expires mid-request.
    let lifetime = Duration::from_secs(body.expires_in.saturating_sub(60));
    *TOKEN.lock().unwrap() = Some(CachedToken {
        client_id: creds.client_id.clone(),
        token: body.access_token.clone(),
        expires_at: Instant::now() + lifetime,
    });
    Ok(body.access_token)
}

/// Sends an Apicalypse query (IGDB's query language) to one endpoint.
async fn post<T: for<'de> Deserialize<'de>>(
    creds: &Credentials,
    endpoint: &str,
    query: String,
) -> Result<T, String> {
    let token = access_token(creds).await?;
    let response = http()
        .post(format!("{API_URL}/{endpoint}"))
        .header("Client-ID", creds.client_id.trim())
        .header("Authorization", format!("Bearer {token}"))
        .body(query)
        .send()
        .await
        .map_err(|e| format!("Could not reach IGDB: {}", e.without_url()))?;
    let status = response.status();
    if status.as_u16() == 401 {
        *TOKEN.lock().unwrap() = None; // Force a fresh token next time.
    }
    if !status.is_success() {
        let text = response.text().await.unwrap_or_default();
        return Err(format!("IGDB returned {status}: {text}"));
    }
    response
        .json()
        .await
        .map_err(|e| format!("Unexpected IGDB response: {}", e.without_url()))
}

/// A game the way IGDB sends it.
#[derive(Deserialize)]
struct RawGame {
    id: i64,
    name: String,
    first_release_date: Option<i64>,
    cover: Option<Cover>,
    #[serde(default)]
    platforms: Vec<Platform>,
}

#[derive(Deserialize)]
struct Cover {
    image_id: String,
}

#[derive(Deserialize)]
struct Platform {
    id: i64,
    abbreviation: Option<String>,
    name: Option<String>,
}

impl From<RawGame> for SearchResult {
    fn from(g: RawGame) -> Self {
        SearchResult {
            igdb_id: g.id,
            title: g.name,
            release_year: g
                .first_release_date
                .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0))
                .map(|date| date.year()),
            cover_url: g.cover.map(|c| cover_url(&c.image_id)),
            platforms: g
                .platforms
                .into_iter()
                .map(|p| (p.id, p.abbreviation.or(p.name).unwrap_or_default()))
                .collect(),
        }
    }
}

pub async fn search(creds: &Credentials, text: &str) -> Result<Vec<SearchResult>, String> {
    // Quotes and backslashes would break out of the search string.
    let cleaned: String = text.chars().filter(|c| *c != '"' && *c != '\\').collect();
    let query = format!(
        "search \"{}\"; fields name, first_release_date, cover.image_id, \
         platforms.abbreviation, platforms.name; limit 25;",
        cleaned.trim()
    );
    let games: Vec<RawGame> = post(creds, "games", query).await?;

    Ok(games.into_iter().map(SearchResult::from).collect())
}

pub async fn time_to_beat(creds: &Credentials, igdb_id: i64) -> Result<Option<TimeToBeat>, String> {
    Ok(times_to_beat(creds, &[igdb_id]).await?.into_iter().next().map(|(_, ttb)| ttb))
}

/// Typical times for many games in one request, up to 500: (IGDB id, times).
/// Games nobody reported a time for are left out.
pub async fn times_to_beat(creds: &Credentials, igdb_ids: &[i64]) -> Result<Vec<(i64, TimeToBeat)>, String> {
    #[derive(Deserialize)]
    struct Raw {
        game_id: i64,
        #[serde(flatten)]
        times: TimeToBeat,
    }
    let ids: Vec<String> = igdb_ids.iter().take(500).map(i64::to_string).collect();
    let query = format!("fields game_id, hastily, normally, completely, count; where game_id = ({}); limit 500;", ids.join(","));
    let rows: Vec<Raw> = post(creds, "game_time_to_beats", query).await?;
    Ok(rows.into_iter().map(|r| (r.game_id, r.times)).collect())
}

/// Games by their IGDB ids. The ones it doesn't know are left out.
pub async fn games(creds: &Credentials, igdb_ids: &[i64]) -> Result<Vec<SearchResult>, String> {
    let mut found = Vec::new();
    for ids in igdb_ids.chunks(500) {
        let ids: Vec<String> = ids.iter().map(i64::to_string).collect();
        let query = format!(
            "fields name, first_release_date, cover.image_id, platforms.abbreviation, platforms.name; \
             where id = ({}); limit 500;",
            ids.join(",")
        );
        found.extend(post::<Vec<RawGame>>(creds, "games", query).await?.into_iter().map(SearchResult::from));
    }
    Ok(found)
}

/// Steam in IGDB's list of stores.
const STEAM: i64 = 1;

/// The games IGDB lists for these Steam app ids: (Steam app id, game). Ids it
/// doesn't know are left out, and one id can have several games.
pub async fn games_on_steam(creds: &Credentials, appids: &[i64]) -> Result<Vec<(i64, SearchResult)>, String> {
    let mut found = Vec::new();
    // One answer holds 500 at most, and an id can have more than one.
    for ids in appids.chunks(200) {
        let ids: Vec<String> = ids.iter().map(|id| format!("\"{id}\"")).collect();
        let query = format!(
            "fields uid, game.name, game.first_release_date, game.cover.image_id, \
             game.platforms.abbreviation, game.platforms.name; \
             where uid = ({}) & external_game_source = {STEAM}; limit 500;",
            ids.join(",")
        );
        found.extend(post::<Vec<StoreGame>>(creds, "external_games", query).await?.into_iter().filter_map(StoreGame::read));
    }
    Ok(found)
}

#[derive(Deserialize)]
struct StoreGame {
    uid: String,
    /// Only a number when IGDB has nothing more on it.
    #[serde(default)]
    game: serde_json::Value,
}

impl StoreGame {
    fn read(self) -> Option<(i64, SearchResult)> {
        let game: RawGame = serde_json::from_value(self.game).ok()?;
        Some((self.uid.parse().ok()?, game.into()))
    }
}

/// The Steam app ids IGDB lists for these games: (IGDB id, Steam app id).
pub async fn steam_ids(creds: &Credentials, igdb_ids: &[i64]) -> Result<Vec<(i64, i64)>, String> {
    #[derive(Deserialize)]
    struct Raw {
        game: i64,
        uid: String,
    }
    let mut found = Vec::new();
    // A game can have several, and one answer holds 500 at most.
    for ids in igdb_ids.chunks(100) {
        let ids: Vec<String> = ids.iter().map(i64::to_string).collect();
        let query = format!("fields game, uid; where game = ({}) & external_game_source = {STEAM}; limit 500;", ids.join(","));
        let rows: Vec<Raw> = post(creds, "external_games", query).await?;
        found.extend(rows.into_iter().filter_map(|r| Some((r.game, r.uid.parse().ok()?))));
    }
    Ok(found)
}

/// Every platform IGDB knows: (id, name, abbreviation).
pub async fn all_platforms(creds: &Credentials) -> Result<Vec<(i64, String, String)>, String> {
    #[derive(Deserialize)]
    struct Raw {
        id: i64,
        name: String,
        abbreviation: Option<String>,
    }
    let rows: Vec<Raw> = post(creds, "platforms", "fields id, name, abbreviation; limit 500;".into()).await?;
    Ok(rows.into_iter().map(|p| (p.id, p.name, p.abbreviation.unwrap_or_default())).collect())
}

/// IGDB serves covers from a CDN; t_cover_big is 264x374.
pub fn cover_url(image_id: &str) -> String {
    format!("https://images.igdb.com/igdb/image/upload/t_cover_big/{image_id}.jpg")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_games_can_be_read() {
        let rows: Vec<StoreGame> = serde_json::from_str(
            r#"[{"id":1,"uid":"620","game":{"id":72,"name":"Portal 2","first_release_date":1303171200,"cover":{"id":5,"image_id":"co1rs4"},"platforms":[{"id":6,"abbreviation":"PC","name":"PC (Microsoft Windows)"}]}},
                {"id":2,"uid":"7","game":99},{"id":3,"uid":"8"},{"id":4,"uid":"old/9","game":{"id":3,"name":"X"}}]"#,
        )
        .unwrap();
        let found: Vec<_> = rows.into_iter().filter_map(StoreGame::read).collect();
        assert_eq!(found.len(), 1);
        let (appid, game) = &found[0];
        assert_eq!((*appid, game.igdb_id, game.title.as_str(), game.release_year), (620, 72, "Portal 2", Some(2011)));
        assert!(game.cover_url.as_ref().unwrap().ends_with("/co1rs4.jpg"));
        assert_eq!(game.platforms, [(6, "PC".to_string())]);
    }
}
