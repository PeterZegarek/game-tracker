//! Games and hours from Steam, for people who link their account in Settings.
//!
//! The Steam Web API key is the user's own and stays in the local config. It
//! goes in a request header, so it never ends up in a web address or an error.
//! Games are matched by Steam's own id, which IGDB lists, never by name.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Duration;

use serde::Deserialize;

use crate::db::{Db, Game, HoursFrom, NewGame, Status};
use crate::igdb::{self, Credentials, SearchResult};

const API_URL: &str = "https://api.steampowered.com";

/// IGDB's id for "PC (Microsoft Windows)".
pub const PC: i64 = 6;

pub const NO_GAMES: &str = "Steam sent no games. The key and the profile have to be from the same Steam account.";

/// A game on the account, with its total playtime.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SteamGame {
    pub appid: i64,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "playtime_forever", default)]
    pub minutes: i64,
}

/// Steam's total for a game in the app.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Total {
    pub id: i64,
    pub appid: i64,
    pub minutes: i64,
}

/// A game on the Steam account that could be brought in.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub appid: i64,
    pub minutes: i64,
    /// From IGDB, or just Steam's name when IGDB doesn't know it.
    pub game: NewGame,
    /// Its entry on the wishlist, which moves instead of a second one being added.
    pub wished: Option<i64>,
}

/// Steam's total in hours, to a tenth. None if it was never played there.
pub fn hours(minutes: i64) -> Option<f64> {
    Some((minutes as f64 / 6.0).round() / 10.0).filter(|h| *h > 0.0)
}

impl Link {
    /// Sorts the games again after some were added, without asking Steam.
    pub fn recheck(&mut self, library: &[Game]) {
        let known = |f: &Found| {
            let same = |g: &&Game| g.steam_appid == Some(f.appid) || (g.igdb_id.is_some() && g.igdb_id == f.game.igdb_id);
            library.iter().filter(|g| g.status != Status::Wishlist).find(same)
        };
        let (mut here, mut totals) = (Vec::new(), Vec::new());
        self.new.retain(|f| {
            let Some(game) = known(f) else { return true };
            here.push(game.id);
            if could_follow(game) {
                totals.push(Total { id: game.id, appid: f.appid, minutes: f.minutes });
            }
            false
        });
        self.here.append(&mut here);
        self.totals.append(&mut totals);
    }
}

/// Where an imported game goes unless something else is picked.
pub fn first_place(minutes: i64) -> Status {
    if hours(minutes).is_some() { Status::Finished } else { Status::Backlog }
}

/// Everything found on the account, held until the import is confirmed.
/// No game is saved before that.
#[derive(Clone, PartialEq, Default)]
pub struct Link {
    pub key: String,
    pub steam_id: String,
    pub name: String,
    pub games: Vec<SteamGame>,
    pub totals: Vec<Total>,
    /// The ones that aren't in the app.
    pub new: Vec<Found>,
    /// Games in the app that are on the account too.
    pub here: Vec<i64>,
    /// Opened by linking, not from an account that was linked before.
    pub first: bool,
}

fn http() -> &'static reqwest::Client {
    static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            // A redirect would carry the key along to wherever it points.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("HTTP client should build")
    });
    &CLIENT
}

async fn get<T: for<'de> Deserialize<'de>>(key: &str, method: &str, query: &[(&str, &str)]) -> Result<T, String> {
    #[derive(Deserialize)]
    struct Envelope<T> {
        response: T,
    }
    let bad_key = || "Steam didn't accept that key. Check that you copied all of it.".to_string();
    let mut header = reqwest::header::HeaderValue::from_str(key.trim()).map_err(|_| bad_key())?;
    header.set_sensitive(true);
    let response = http()
        .get(format!("{API_URL}/{method}/"))
        .header("x-webapi-key", header)
        .query(query)
        .send()
        .await
        .map_err(|_| "Couldn't reach Steam. Check your internet connection.".to_string())?;
    match response.status().as_u16() {
        200 => {}
        401 | 403 => return Err(bad_key()),
        429 => return Err("Steam is getting too many requests. Try again in a few minutes.".into()),
        code => return Err(format!("Steam isn't answering right now ({code}). Try again later.")),
    }
    let body: Envelope<T> = response.json().await.map_err(|_| "Steam sent an answer the app couldn't read.".to_string())?;
    Ok(body.response)
}

#[derive(Debug, PartialEq)]
enum Profile {
    Id(String),
    Name(String),
}

/// Takes a profile link, or just the id or name in it.
fn parse_profile(text: &str) -> Option<Profile> {
    let text = text.trim().split(['?', '#']).next().unwrap_or("");
    let parts: Vec<&str> = text.split('/').map(str::trim).filter(|p| !p.is_empty()).collect();
    let after = |word: &str| parts.iter().position(|p| p.eq_ignore_ascii_case(word)).and_then(|i| parts.get(i + 1)).copied();
    let is_id = |s: &str| s.len() == 17 && s.starts_with("7656") && s.bytes().all(|b| b.is_ascii_digit());
    let is_name = |s: &str| s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if let Some(id) = after("profiles") {
        return is_id(id).then(|| Profile::Id(id.to_string()));
    }
    let name = after("id").or(if parts.len() == 1 { Some(parts[0]) } else { None })?;
    if is_id(name) {
        Some(Profile::Id(name.to_string()))
    } else {
        is_name(name).then(|| Profile::Name(name.to_string()))
    }
}

async fn steam_id(key: &str, profile: &str) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Resolved {
        steamid: Option<String>,
    }
    let not_found = || "Steam couldn't find that profile. Open your profile on Steam and copy its link.".to_string();
    match parse_profile(profile).ok_or_else(not_found)? {
        Profile::Id(id) => Ok(id),
        Profile::Name(name) => {
            let found: Resolved = get(key, "ISteamUser/ResolveVanityURL/v1", &[("vanityurl", name.as_str())]).await?;
            found.steamid.ok_or_else(not_found)
        }
    }
}

/// Every game on the account, free ones included once they've been played.
async fn owned_games(key: &str, steam_id: &str) -> Result<Vec<SteamGame>, String> {
    #[derive(Deserialize)]
    struct Owned {
        #[serde(default)]
        games: Vec<SteamGame>,
    }
    let query = [("steamid", steam_id), ("include_appinfo", "true"), ("include_played_free_games", "true")];
    let owned: Owned = get(key, "IPlayerService/GetOwnedGames/v1", &query).await?;
    if owned.games.is_empty() { Err(NO_GAMES.into()) } else { Ok(owned.games) }
}

/// The name on the profile, or None if Steam won't say.
async fn profile_name(key: &str, steam_id: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Player {
        personaname: String,
    }
    #[derive(Deserialize)]
    struct Players {
        players: Vec<Player>,
    }
    let found: Players = get(key, "ISteamUser/GetPlayerSummaries/v2", &[("steamids", steam_id)]).await.ok()?;
    found.players.into_iter().next().map(|p| p.personaname)
}

/// Games that can take hours from Steam: on PC, and not DLC, whose time Steam
/// counts in the base game.
pub fn can_follow(game: &Game) -> bool {
    game.owned_on.contains(&PC) && !game.is_dlc && game.status != Status::Wishlist
}

/// The same for the import, where the user sees each one first. It takes games
/// without a platform too, such as from Backloggd: owning them on Steam means PC.
pub fn could_follow(game: &Game) -> bool {
    can_follow(game) || (game.owned_on.is_empty() && !game.is_dlc && game.status != Status::Wishlist)
}

/// Finds Steam's totals for the games in the app. Known matches don't need
/// IGDB, so they still count when it can't be reached. It's only asked about
/// games it wasn't asked about lately, which is none on most days.
async fn match_games(creds: &Credentials, db: &Db, owned: &[SteamGame]) -> Result<Vec<Total>, String> {
    let library = db.all()?;
    let known = db.steam_lookups()?;
    let new: Vec<i64> = library
        .iter()
        .filter(|g| can_follow(g) && g.steam_appid.is_none())
        .filter_map(|g| g.igdb_id)
        .filter(|id| !known.iter().any(|(k, _)| k == id))
        .collect();
    let mut listed: Vec<(i64, i64)> = known.iter().flat_map(|(id, appids)| appids.iter().map(|a| (*id, *a))).collect();
    // A failed match is tried again next time.
    if let Ok(found) = igdb::steam_ids(creds, &new).await {
        db.save_steam_lookups(&new, &found)?;
        listed.extend(found);
    }
    Ok(totals(&library, owned, &listed, can_follow))
}

/// `listed` holds (IGDB id, Steam app id). A game can have several, such as an
/// older edition; the one that was played most counts.
fn totals(library: &[Game], owned: &[SteamGame], listed: &[(i64, i64)], follows: fn(&Game) -> bool) -> Vec<Total> {
    library
        .iter()
        .filter(|g| follows(g))
        .filter_map(|g| {
            let is_match = |s: &&SteamGame| match g.steam_appid {
                Some(appid) => s.appid == appid,
                None => g.igdb_id.is_some_and(|id| listed.contains(&(id, s.appid))),
            };
            let found = owned.iter().filter(is_match).max_by_key(|s| s.minutes)?;
            Some(Total { id: g.id, appid: found.appid, minutes: found.minutes })
        })
        .collect()
}

/// How the errors start that only time helps with.
pub const NO_MATCHES: &str = "Steam answered, but game search";

/// Checks the key and profile and looks up the games, without saving anything.
pub async fn link(key: String, profile: String, creds: Credentials, db: Db) -> Result<Link, String> {
    if key.trim().is_empty() || profile.trim().is_empty() {
        return Err("Paste both your key and your profile link.".into());
    }
    let key = key.trim().to_string();
    let steam_id = steam_id(&key, &profile).await?;
    let games = owned_games(&key, &steam_id).await?;
    let name = profile_name(&key, &steam_id).await.unwrap_or_else(|| "Your Steam account".into());
    sort_out(Link { key, steam_id, name, games, totals: Vec::new(), new: Vec::new(), here: Vec::new(), first: true }, &creds, &db).await
}

/// The same look at an account that's already linked.
pub async fn look_again(key: String, steam_id: String, name: String, creds: Credentials, db: Db) -> Result<Link, String> {
    let games = owned_games(&key, &steam_id).await?;
    sort_out(Link { key, steam_id, name, games, totals: Vec::new(), new: Vec::new(), here: Vec::new(), first: false }, &creds, &db).await
}

/// Looks the account's games up in IGDB and splits them into the ones in the
/// app and the rest.
async fn sort_out(link: Link, creds: &Credentials, db: &Db) -> Result<Link, String> {
    let appids: Vec<i64> = link.games.iter().map(|g| g.appid).collect();
    let catalog = igdb::games_on_steam(creds, &appids).await.map_err(|e| match e {
        igdb::Error::Limit(until) => format!("{NO_MATCHES} is down until {}, so its games can’t be matched yet.", igdb::clock(until)),
        igdb::Error::Down => format!("{NO_MATCHES} isn’t answering, so its games can’t be matched yet."),
        e => format!("Steam answered, but its games couldn’t be matched. {e}"),
    })?;
    let library = db.all()?;
    let listed: Vec<(i64, i64)> = catalog.iter().map(|(appid, game)| (game.igdb_id, *appid)).collect();
    let totals = totals(&library, &link.games, &listed, could_follow);
    let (new, here) = split(&library, &link.games, &catalog);
    Ok(Link { totals, new, here, ..link })
}

/// The account's games that aren't in the app, most played first and the ones
/// IGDB doesn't know last, and the ids of the ones in the app.
fn split(library: &[Game], owned: &[SteamGame], catalog: &[(i64, SearchResult)]) -> (Vec<Found>, Vec<i64>) {
    let mut listed: HashMap<i64, Vec<&SearchResult>> = HashMap::new();
    for (appid, game) in catalog {
        listed.entry(*appid).or_default().push(game);
    }
    let mut new: Vec<Found> = Vec::new();
    let mut here: Vec<i64> = Vec::new();
    // Editions of one game are one entry: IGDB id -> its place in `new`.
    let mut places: HashMap<i64, usize> = HashMap::new();
    for steam in owned {
        let games = listed.get(&steam.appid).map(Vec::as_slice).unwrap_or_default();
        let known = |g: &&Game| g.steam_appid == Some(steam.appid) || g.igdb_id.is_some_and(|id| games.iter().any(|x| x.igdb_id == id));
        if let Some(game) = library.iter().filter(|g| g.status != Status::Wishlist).find(known) {
            if !here.contains(&game.id) {
                here.push(game.id);
            }
            continue;
        }
        let wished = library.iter().find(known);
        let game = games
            .iter()
            .find(|g| wished.is_some_and(|w| w.igdb_id == Some(g.igdb_id)))
            .or_else(|| games.iter().min_by_key(|g| g.igdb_id));
        if let Some(place) = game.and_then(|g| places.get(&g.igdb_id)) {
            let first = &mut new[*place];
            if steam.minutes > first.minutes {
                (first.appid, first.minutes) = (steam.appid, steam.minutes);
            }
            continue;
        }
        let game = match game {
            Some(g) => {
                places.insert(g.igdb_id, new.len());
                NewGame {
                    igdb_id: Some(g.igdb_id),
                    title: g.title.clone(),
                    cover_url: g.cover_url.clone(),
                    release_year: g.release_year,
                    owned_on: vec![PC],
                    catalog_platforms: g.platforms.iter().map(|(id, _)| *id).collect(),
                }
            }
            None if steam.name.trim().is_empty() => continue,
            None => NewGame { title: steam.name.trim().to_string(), owned_on: vec![PC], ..Default::default() },
        };
        new.push(Found { appid: steam.appid, minutes: steam.minutes, game, wished: wished.map(|w| w.id) });
    }
    new.sort_by_cached_key(|f| (f.game.igdb_id.is_none(), std::cmp::Reverse(f.minutes), f.game.title.to_lowercase()));
    (new, here)
}

/// The regular check: asks Steam and works out the totals to save.
pub async fn check(key: &str, steam_id: &str, creds: &Credentials, db: &Db) -> Result<(Vec<SteamGame>, Vec<Total>), String> {
    let games = owned_games(key, steam_id).await?;
    let totals = match_games(creds, db, &games).await?;
    Ok((games, totals))
}

/// The account's games for picking one by hand, likely ones first.
pub fn likely_first(games: &[SteamGame], title: &str) -> Vec<SteamGame> {
    let words = |s: &str| -> Vec<String> {
        s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2 && *w != "the").map(str::to_string).collect()
    };
    let wanted = words(title);
    let mut list: Vec<SteamGame> = games.iter().filter(|g| g.minutes > 0).cloned().collect();
    list.sort_by_cached_key(|g| {
        let shared = words(&g.name).iter().filter(|w| wanted.contains(w)).count();
        (std::cmp::Reverse(shared), g.name.to_lowercase())
    });
    list
}

/// Whether the hours are still the user's to fill: nothing typed in yet.
pub fn is_blank(game: &Game) -> bool {
    game.hours.is_none_or(|h| h <= 0.0) && game.hours_from != HoursFrom::Steam
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_links() {
        let id = || Some(Profile::Id("76561197960287930".into()));
        let name = |n: &str| Some(Profile::Name(n.into()));
        assert_eq!(parse_profile("https://steamcommunity.com/profiles/76561197960287930/"), id());
        assert_eq!(parse_profile(" 76561197960287930 "), id());
        assert_eq!(parse_profile("steamcommunity.com/id/gabelogannewell/games/?tab=all"), name("gabelogannewell"));
        assert_eq!(parse_profile("gabe_l-n"), name("gabe_l-n"));
        for bad in ["", "https://steamcommunity.com/", "steamcommunity.com/profiles/123", "steamcommunity.com/id/", "two words"] {
            assert_eq!(parse_profile(bad), None, "{bad}");
        }
    }

    #[test]
    fn likely_games_come_first() {
        let game = |appid, name: &str, minutes| SteamGame { appid, name: name.into(), minutes };
        let list = [game(1, "Among Us", 5), game(2, "Sonic Adventure™ 2", 60), game(3, "Never Played", 0), game(4, "Sonic Generations", 9)];
        let order: Vec<i64> = likely_first(&list, "Sonic Adventure 2: Battle").iter().map(|g| g.appid).collect();
        assert_eq!(order, [2, 4, 1]);
    }

    #[test]
    fn games_match_by_id() {
        let dir = std::env::temp_dir().join(format!("game-tracker-steam-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = Db::new(dir.join("games.sqlite"));
        db.init().unwrap();
        let add = |igdb_id, platform| {
            let game = crate::db::NewGame { igdb_id: Some(igdb_id), title: igdb_id.to_string(), owned_on: vec![platform], ..Default::default() };
            db.insert(&game, Status::Playing).unwrap()
        };
        let (portal, other, _switch) = (add(1, PC), add(2, PC), add(3, 130));
        let owned = [(400, 10), (401, 99), (500, 5), (600, 70)].map(|(appid, minutes)| SteamGame { appid, name: String::new(), minutes });
        let library = db.all().unwrap();
        // Two editions of one game, one Steam game nobody listed, and a Switch copy.
        let found = totals(&library, &owned, &[(1, 400), (1, 401), (2, 999), (3, 600)], could_follow);
        assert_eq!(found, [Total { id: portal, appid: 401, minutes: 99 }]);
        // One picked by hand needs no list.
        let picked: Vec<Game> = library.into_iter().map(|g| if g.id == other { Game { steam_appid: Some(500), ..g } } else { g }).collect();
        assert_eq!(totals(&picked, &owned, &[], can_follow), [Total { id: other, appid: 500, minutes: 5 }]);
        // And it wins over the one IGDB lists.
        assert_eq!(totals(&picked, &owned, &[(2, 600)], can_follow), [Total { id: other, appid: 500, minutes: 5 }]);
    }

    #[test]
    fn the_account_splits_into_new_and_here() {
        let dir = std::env::temp_dir().join(format!("game-tracker-split-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = Db::new(dir.join("games.sqlite"));
        db.init().unwrap();
        let add = |igdb_id, platform, status| {
            let game = NewGame { igdb_id: Some(igdb_id), title: igdb_id.to_string(), owned_on: vec![platform], ..Default::default() };
            db.insert(&game, status).unwrap()
        };
        let on_pc = add(1, PC, Status::Finished);
        let on_switch = add(2, 130, Status::Backlog);
        let wished = add(3, PC, Status::Wishlist);
        let by_hand = add(4, PC, Status::Playing);
        let library: Vec<Game> =
            db.all().unwrap().into_iter().map(|g| if g.id == by_hand { Game { steam_appid: Some(40), ..g } } else { g }).collect();
        let steam = |appid, minutes| SteamGame { appid, name: format!("Steam {appid}"), minutes };
        let igdb = |id: i64| SearchResult { igdb_id: id, title: format!("IGDB {id}"), release_year: Some(2011), cover_url: None, platforms: vec![(PC, "PC".into())] };
        let owned = [steam(10, 5), steam(20, 5), steam(30, 0), steam(40, 9), steam(50, 60), steam(51, 600), steam(60, 900), steam(70, 0), SteamGame { appid: 80, name: String::new(), minutes: 7 }];
        // 50 and 51 are editions of one game, and nobody lists 60 and 80.
        let catalog = [(10, igdb(1)), (20, igdb(2)), (30, igdb(33)), (30, igdb(3)), (40, igdb(44)), (50, igdb(5)), (51, igdb(5)), (70, igdb(7))];
        let (new, here) = split(&library, &owned, &catalog);
        assert_eq!(here, [on_pc, on_switch, by_hand]);
        let seen: Vec<_> = new.iter().map(|f| (f.appid, f.minutes, f.game.title.as_str(), f.wished)).collect();
        assert_eq!(seen, [(51, 600, "IGDB 5", None), (30, 0, "IGDB 3", Some(wished)), (70, 0, "IGDB 7", None), (60, 900, "Steam 60", None)]);
        assert_eq!((first_place(600), first_place(2), first_place(0)), (Status::Finished, Status::Backlog, Status::Backlog));
        assert!(new.iter().all(|f| f.game.owned_on == [PC]));

        // One of them comes in some other way, without a platform.
        let added = db.insert(&NewGame { igdb_id: Some(5), title: "IGDB 5".into(), ..Default::default() }, Status::Finished).unwrap();
        let mut link = Link { new, here, ..Default::default() };
        link.recheck(&db.all().unwrap());
        assert_eq!((link.new.len(), link.here.contains(&added)), (3, true));
        assert_eq!(link.totals, [Total { id: added, appid: 51, minutes: 600 }]);
    }

    #[test]
    fn answers_can_be_read() {
        #[derive(Deserialize)]
        struct Owned {
            #[serde(default)]
            games: Vec<SteamGame>,
        }
        let some: Owned = serde_json::from_str(r#"{"game_count":1,"games":[{"appid":620,"name":"Portal 2","playtime_forever":605,"img_icon_url":"x"}]}"#).unwrap();
        assert_eq!(some.games, [SteamGame { appid: 620, name: "Portal 2".into(), minutes: 605 }]);
        // What Steam sends when it won't show the games.
        assert!(serde_json::from_str::<Owned>("{}").unwrap().games.is_empty());
    }
}
