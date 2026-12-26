//! IGDB catalog lookups (https://api-docs.igdb.com).
//!
//! They go through the app's own search server (`relay/`), which holds the
//! Twitch keys IGDB asks for. Someone who typed in keys of their own, kept in
//! the local config, goes straight to IGDB instead and never reaches the
//! server.

use std::fmt;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Datelike, Local, TimeDelta, Timelike, Utc};
use serde::Deserialize;

const TOKEN_URL: &str = "https://id.twitch.tv/oauth2/token";
const API_URL: &str = "https://api.igdb.com/v4";

/// The search server. Copies of the app that are out keep asking here, so
/// this address and what it answers can't change.
const RELAY_URL: &str = "https://game-tracker.pulsarr.workers.dev/v1";
/// Where covers come from. Reaching it tells a server that's down from a
/// computer that's offline.
const COVERS_URL: &str = "https://images.igdb.com/";

#[derive(Debug, Clone, PartialEq)]
pub struct Credentials {
    pub client_id: String,
    pub client_secret: String,
}

impl Credentials {
    /// Without both, lookups go through the search server.
    pub fn is_set(&self) -> bool {
        !self.client_id.trim().is_empty() && !self.client_secret.trim().is_empty()
    }
}

/// Why a lookup didn't work.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The search server is done for today, until this time.
    Limit(DateTime<Utc>),
    /// The search server doesn't answer, and the internet works.
    Down,
    Offline,
    /// Twitch turned down the user's own keys.
    Rejected,
    Other(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Limit(until) => write!(f, "Game search has reached its limit for today. It’s back at {}.", clock(*until)),
            Error::Down => f.write_str("Game search isn’t answering. Try again in a while."),
            Error::Offline => f.write_str("Couldn’t reach the internet. Check your connection and try again."),
            Error::Rejected => f.write_str("Twitch didn’t accept your keys. Copy both again, and make sure the secret is the newest one."),
            Error::Other(text) => f.write_str(text),
        }
    }
}

impl From<Error> for String {
    fn from(error: Error) -> String {
        error.to_string()
    }
}

/// "7 PM", or "1 AM tomorrow", on this computer's clock.
pub fn clock(time: DateTime<Utc>) -> String {
    said(time.with_timezone(&Local).naive_local(), Local::now().naive_local())
}

fn said(time: chrono::NaiveDateTime, now: chrono::NaiveDateTime) -> String {
    let hour = time.format(if time.minute() == 0 { "%-I %p" } else { "%-I:%M %p" });
    if time.date() > now.date() { format!("{hour} tomorrow") } else { hour.to_string() }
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

struct CachedToken {
    creds: Credentials,
    token: String,
    expires_at: Instant,
}

/// Twitch tokens last about 60 days, so one token is reused across calls.
static TOKEN: Mutex<Option<CachedToken>> = Mutex::new(None);

/// One client for every request, so searches reuse the open connection
/// instead of making a new secure one each time.
fn http() -> &'static reqwest::Client {
    static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            // Cloudflare can turn away requests that don't say what they are.
            .user_agent(concat!("GameTracker/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("HTTP client should build")
    });
    &CLIENT
}

async fn access_token(creds: &Credentials) -> Result<String, Error> {
    if let Some(cached) = TOKEN.lock().unwrap().as_ref()
        && cached.creds == *creds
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
        .map_err(|e| Error::Other(format!("Could not reach Twitch: {}", e.without_url())))?;
    let status = response.status();
    if matches!(status.as_u16(), 400 | 401 | 403) {
        return Err(Error::Rejected);
    }
    if !status.is_success() {
        return Err(Error::Other(format!("Twitch returned {status}")));
    }
    let body: TokenResponse = response.json().await.map_err(|e| Error::Other(e.without_url().to_string()))?;

    // Renew a minute early so a token never expires mid-request.
    let lifetime = Duration::from_secs(body.expires_in.saturating_sub(60));
    *TOKEN.lock().unwrap() = Some(CachedToken {
        creds: creds.clone(),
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
) -> Result<T, Error> {
    let token = access_token(creds).await?;
    let response = http()
        .post(format!("{API_URL}/{endpoint}"))
        .header("Client-ID", creds.client_id.trim())
        .header("Authorization", format!("Bearer {token}"))
        .body(query)
        .send()
        .await
        .map_err(|e| Error::Other(format!("Could not reach IGDB: {}", e.without_url())))?;
    let status = response.status();
    if status.as_u16() == 401 {
        *TOKEN.lock().unwrap() = None; // Force a fresh token next time.
    }
    if !status.is_success() {
        let text = response.text().await.unwrap_or_default();
        return Err(Error::Other(format!("IGDB returned {status}: {text}")));
    }
    response
        .json()
        .await
        .map_err(|e| Error::Other(format!("Unexpected IGDB response: {}", e.without_url())))
}

/// The last trouble with the search server, and until when to go by it.
static TROUBLE: Mutex<Option<(Error, Instant)>> = Mutex::new(None);

/// How long to go by it, as it can be sorted out early.
const TROUBLE_LASTS: Duration = Duration::from_secs(10 * 60);

/// What's wrong with the search server, as far as the last lookup knows.
pub fn trouble() -> Option<Error> {
    let trouble = TROUBLE.lock().unwrap();
    trouble.as_ref().filter(|(_, until)| *until > Instant::now()).map(|(error, _)| error.clone())
}

/// Asks the search server, which sends IGDB's own answers.
async fn relay<T: for<'de> Deserialize<'de>>(path: &str, query: &[(&str, &str)]) -> Result<T, Error> {
    // Asking again would only be turned away.
    if let Some(limit @ Error::Limit(_)) = trouble() {
        return Err(limit);
    }
    let result = ask_relay(path, query).await;
    let trouble = match &result {
        Err(e @ Error::Limit(until)) => {
            let left = (*until - Utc::now()).to_std().unwrap_or_default();
            Some((e.clone(), Instant::now() + left.min(TROUBLE_LASTS)))
        }
        Err(Error::Down) => Some((Error::Down, Instant::now() + TROUBLE_LASTS)),
        _ => None,
    };
    *TROUBLE.lock().unwrap() = trouble;
    result
}

async fn ask_relay<T: for<'de> Deserialize<'de>>(path: &str, query: &[(&str, &str)]) -> Result<T, Error> {
    for attempt in 1.. {
        let sent = http().get(format!("{RELAY_URL}/{path}")).query(query).send().await;
        let Ok(response) = sent else {
            let online = http().get(COVERS_URL).timeout(Duration::from_secs(6)).send().await.is_ok();
            return Err(if online { Error::Down } else { Error::Offline });
        };
        if response.status().is_success() {
            return response.json().await.map_err(|_| Error::Down);
        }
        let wait = response.headers().get("retry-after").and_then(|v| v.to_str().ok()?.parse().ok());
        let body = response.text().await.unwrap_or_default();
        match read_refusal(wait, &body, Utc::now()) {
            // It takes a few lookups a second from everyone together, and 40 in
            // ten seconds from one address.
            Refusal::Busy(wait) if attempt < 4 => tokio::time::sleep(wait).await,
            Refusal::Busy(_) => return Err(Error::Down),
            Refusal::Final(error) => return Err(error),
        }
    }
    Err(Error::Down)
}

#[derive(Debug, PartialEq)]
enum Refusal {
    Busy(Duration),
    Final(Error),
}

/// What an answer other than 200 means. The server's own are {"error":
/// "slow_down"}, "down" and "bad_request". Past the daily limit it doesn't run
/// at all, and Cloudflare answers instead with a page that says error 1027.
fn read_refusal(wait: Option<u64>, body: &str, now: DateTime<Utc>) -> Refusal {
    #[derive(Deserialize)]
    struct Body {
        error: String,
    }
    match serde_json::from_str::<Body>(body).map(|b| b.error).as_deref() {
        Ok("slow_down") => Refusal::Busy(Duration::from_secs(wait.unwrap_or(1).clamp(1, 10))),
        Ok("bad_request") => Refusal::Final(Error::Other("Game search didn’t understand that.".into())),
        Err(_) if body.split(|c: char| !c.is_ascii_alphanumeric()).any(|word| word == "1027") => {
            // The day starts over at midnight UTC.
            let tomorrow = (now + TimeDelta::days(1)).date_naive();
            Refusal::Final(Error::Limit(tomorrow.and_time(chrono::NaiveTime::MIN).and_utc()))
        }
        _ => Refusal::Final(Error::Down),
    }
}

/// Asks the search server about many ids, as many at a time as it takes.
/// Sorted, so the same ids get the answer it kept.
async fn relay_ids<T: for<'de> Deserialize<'de>>(path: &str, name: &str, ids: &[i64]) -> Result<Vec<T>, Error> {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    let mut found = Vec::new();
    for ids in ids.chunks(100) {
        let ids: Vec<String> = ids.iter().map(i64::to_string).collect();
        found.extend(relay::<Vec<T>>(path, &[(name, &ids.join(","))]).await?);
    }
    Ok(found)
}

/// The same search typed another way gets the answer the server kept.
fn search_text(text: &str) -> String {
    let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
    words.join(" ").chars().take(100).collect()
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

pub async fn search(creds: &Credentials, text: &str) -> Result<Vec<SearchResult>, Error> {
    // Quotes and backslashes would break out of the search string.
    let cleaned: String = text.chars().filter(|c| *c != '"' && *c != '\\').collect();
    if cleaned.trim().is_empty() {
        return Ok(Vec::new());
    }
    if !creds.is_set() {
        let games: Vec<RawGame> = relay("search", &[("q", &search_text(&cleaned))]).await?;
        return Ok(games.into_iter().map(SearchResult::from).collect());
    }
    let query = format!(
        "search \"{}\"; fields name, first_release_date, cover.image_id, \
         platforms.abbreviation, platforms.name; limit 25;",
        cleaned.trim()
    );
    let games: Vec<RawGame> = post(creds, "games", query).await?;

    Ok(games.into_iter().map(SearchResult::from).collect())
}

/// Games by their IGDB ids. The ones it doesn't know are left out.
pub async fn games(creds: &Credentials, igdb_ids: &[i64]) -> Result<Vec<SearchResult>, Error> {
    if !creds.is_set() {
        return Ok(relay_ids::<RawGame>("games", "ids", igdb_ids).await?.into_iter().map(SearchResult::from).collect());
    }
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
pub async fn games_on_steam(creds: &Credentials, appids: &[i64]) -> Result<Vec<(i64, SearchResult)>, Error> {
    if !creds.is_set() {
        return Ok(relay_ids::<StoreGame>("steam/games", "ids", appids).await?.into_iter().filter_map(StoreGame::read).collect());
    }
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
pub async fn steam_ids(creds: &Credentials, igdb_ids: &[i64]) -> Result<Vec<(i64, i64)>, Error> {
    #[derive(Deserialize)]
    struct Raw {
        game: i64,
        uid: String,
    }
    let read = |r: Raw| Some((r.game, r.uid.parse().ok()?));
    if !creds.is_set() {
        return Ok(relay_ids::<Raw>("steam/ids", "games", igdb_ids).await?.into_iter().filter_map(read).collect());
    }
    let mut found = Vec::new();
    // A game can have several, and one answer holds 500 at most.
    for ids in igdb_ids.chunks(100) {
        let ids: Vec<String> = ids.iter().map(i64::to_string).collect();
        let query = format!("fields game, uid; where game = ({}) & external_game_source = {STEAM}; limit 500;", ids.join(","));
        let rows: Vec<Raw> = post(creds, "external_games", query).await?;
        found.extend(rows.into_iter().filter_map(read));
    }
    Ok(found)
}

/// Every platform IGDB knows: (id, name, abbreviation).
pub async fn all_platforms(creds: &Credentials) -> Result<Vec<(i64, String, String)>, Error> {
    #[derive(Deserialize)]
    struct Raw {
        id: i64,
        name: String,
        abbreviation: Option<String>,
    }
    let rows: Vec<Raw> = if creds.is_set() {
        post(creds, "platforms", "fields id, name, abbreviation; limit 500;".into()).await?
    } else {
        relay("platforms", &[]).await?
    };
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

    #[test]
    fn refusals_are_told_apart() {
        let now: DateTime<Utc> = "2026-12-26T19:30:00Z".parse().unwrap();
        let limit = Refusal::Final(Error::Limit("2026-12-27T00:00:00Z".parse().unwrap()));
        assert_eq!(read_refusal(None, "error code: 1027", now), limit);
        assert_eq!(read_refusal(None, "<span>Error</span> <span>1027</span> Ray 8f1027ab", now), limit);
        assert_eq!(read_refusal(Some(2), r#"{"error":"slow_down"}"#, now), Refusal::Busy(Duration::from_secs(2)));
        assert_eq!(read_refusal(Some(900), r#"{"error":"slow_down"}"#, now), Refusal::Busy(Duration::from_secs(10)));
        assert_eq!(read_refusal(None, r#"{"error":"down"}"#, now), Refusal::Final(Error::Down));
        assert_eq!(read_refusal(None, "<html>Ray 8f1027ab</html>", now), Refusal::Final(Error::Down));
        assert!(matches!(read_refusal(None, r#"{"error":"bad_request"}"#, now), Refusal::Final(Error::Other(_))));
    }

    #[test]
    fn times_are_short() {
        let at = |s: &str| s.parse::<chrono::NaiveDateTime>().unwrap();
        let now = at("2026-12-26T14:30:00");
        assert_eq!(said(at("2026-12-26T19:00:00"), now), "7 PM");
        assert_eq!(said(at("2026-12-26T17:30:00"), now), "5:30 PM");
        assert_eq!(said(at("2026-12-27T01:00:00"), now), "1 AM tomorrow");
    }

    #[test]
    fn the_same_search_is_sent_the_same_way() {
        assert_eq!(search_text("  Sonic   MANIA "), "sonic mania");
        assert_eq!(search_text(&"é".repeat(300)).chars().count(), 100);
    }

    #[test]
    fn keys_need_both_halves() {
        let creds = |id: &str, secret: &str| Credentials { client_id: id.into(), client_secret: secret.into() };
        assert!(creds("a", "b").is_set());
        assert!(!creds("a", " ").is_set() && !creds("", "b").is_set());
    }

    /// Asks the real server, so it only runs when told to: before a release,
    /// from the Windows tests workflow.
    #[tokio::test]
    #[ignore = "needs the internet"]
    async fn the_search_server_answers() {
        let none = Credentials { client_id: String::new(), client_secret: String::new() };
        let found = search(&none, "Portal 2").await.unwrap();
        let portal = found.iter().find(|g| g.igdb_id == 72).expect("Portal 2");
        assert!(portal.title == "Portal 2" && portal.release_year == Some(2011) && portal.cover_url.is_some());
        assert!(portal.platforms.iter().any(|(id, _)| *id == 6));
        assert_eq!(games(&none, &[72]).await.unwrap()[0].title, "Portal 2");
        assert!(games_on_steam(&none, &[620]).await.unwrap().iter().any(|(appid, g)| *appid == 620 && g.igdb_id == 72));
        assert!(steam_ids(&none, &[72]).await.unwrap().contains(&(72, 620)));
        assert!(all_platforms(&none).await.unwrap().iter().any(|(id, ..)| *id == 5));
        // More than one request takes.
        let many: Vec<i64> = (1..=250).collect();
        assert!(games(&none, &many).await.unwrap().len() > 100);
    }
}
