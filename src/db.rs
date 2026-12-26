//! SQLite storage. One row per game; everything the user writes lives here.
//!
//! A new connection is opened for each operation. That keeps the code simple,
//! and SQLite opens a local file in well under a millisecond.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;
use std::fmt;
use std::path::{Path, PathBuf};

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::platforms::{join_ids, parse_ids};
use crate::steam::Total;

pub type DbResult<T> = Result<T, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Playing,
    Backlog,
    Wishlist,
    Paused,
    Finished,
    Dropped,
}

impl Status {
    pub const ALL: [Status; 6] = [
        Status::Playing,
        Status::Backlog,
        Status::Wishlist,
        Status::Paused,
        Status::Finished,
        Status::Dropped,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Status::Playing => "playing",
            Status::Backlog => "backlog",
            Status::Wishlist => "wishlist",
            Status::Paused => "paused",
            Status::Finished => "finished",
            Status::Dropped => "dropped",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Status::Playing => "Playing",
            Status::Backlog => "Backlog",
            Status::Wishlist => "Wishlist",
            Status::Paused => "Paused",
            Status::Finished => "Finished",
            Status::Dropped => "Dropped",
        }
    }

    pub fn parse(s: &str) -> Option<Status> {
        Status::ALL.into_iter().find(|status| status.as_str() == s)
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Which kind of run the logged hours describe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoursCategory {
    Main,
    MainExtras,
    Completionist,
}

impl HoursCategory {
    pub const ALL: [HoursCategory; 3] = [
        HoursCategory::Main,
        HoursCategory::MainExtras,
        HoursCategory::Completionist,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            HoursCategory::Main => "main",
            HoursCategory::MainExtras => "main_extras",
            HoursCategory::Completionist => "completionist",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            HoursCategory::Main => "Main",
            HoursCategory::MainExtras => "Main and extras",
            HoursCategory::Completionist => "Completionist",
        }
    }

    pub fn parse(s: &str) -> Option<HoursCategory> {
        HoursCategory::ALL.into_iter().find(|c| c.as_str() == s)
    }
}

/// Where a game's hours come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoursFrom {
    /// Never filled in. Starts following Steam once Steam has hours for it.
    #[default]
    Nowhere,
    /// Follows Steam's total.
    Steam,
    /// Typed, or cleared, by the user. Steam leaves it alone.
    Typed,
}

impl HoursFrom {
    fn as_str(self) -> &'static str {
        match self {
            HoursFrom::Nowhere => "",
            HoursFrom::Steam => "steam",
            HoursFrom::Typed => "typed",
        }
    }

    fn parse(s: &str) -> HoursFrom {
        match s {
            "steam" => HoursFrom::Steam,
            "typed" => HoursFrom::Typed,
            _ => HoursFrom::Nowhere,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Game {
    pub id: i64,
    pub igdb_id: Option<i64>,
    pub title: String,
    pub cover_url: Option<String>,
    pub release_year: Option<i32>,
    /// IGDB ids of the platforms the user has it on (one entry however many).
    pub owned_on: Vec<i64>,
    /// IGDB ids of every platform the catalog lists for it.
    pub catalog_platforms: Vec<i64>,
    pub status: Status,
    /// Priority in the backlog: lower comes first.
    pub backlog_pos: Option<i64>,
    /// 1 to 10. Shown as 0.5 to 5 stars when that display is chosen.
    pub rating: Option<i64>,
    /// Order among games with the same rating: lower is better.
    pub rank_in_score: Option<i64>,
    pub hours: Option<f64>,
    pub hours_category: Option<HoursCategory>,
    pub thoughts: String,
    /// Dates are stored as YYYY-MM-DD text, which is what HTML date inputs use.
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub completed_100: bool,
    pub is_dlc: bool,
    /// For DLC tracked as its own entry: the base game it belongs to.
    pub parent_id: Option<i64>,
    /// Your own guess at how many hours it takes, for a game you haven't finished.
    pub my_estimate: Option<f64>,
    pub created_at: String,
    pub updated_at: String,
    /// The box color, from the cover art (see `cover_color`). None until found.
    pub cover_color: Option<String>,
    pub hours_from: HoursFrom,
    /// The game on Steam it's matched to, and Steam's total at the last check.
    pub steam_appid: Option<i64>,
    pub steam_minutes: Option<i64>,
    /// The year it was finished, picked without a date. A finish date sets the
    /// year instead, and this goes when one is saved. See `year`.
    pub finish_year: Option<i32>,
}

impl Game {
    /// Whether the finish date decides the year.
    pub fn has_end_date(&self) -> bool {
        non_empty(&self.end_date).is_some()
    }

    /// The year it was finished: from the finish date, or else the one picked.
    pub fn year(&self) -> Option<i32> {
        match non_empty(&self.end_date) {
            Some(date) => date.split('-').next()?.parse().ok(),
            None => self.finish_year,
        }
    }

    /// Whether it stands on Rankings, which is where years show.
    pub fn on_rankings(&self) -> bool {
        self.rating.is_some() || self.status == Status::Finished
    }

    /// Steam's total in hours, to a tenth. None if it was never played there.
    pub fn steam_hours(&self) -> Option<f64> {
        self.steam_minutes.and_then(crate::steam::hours)
    }
}

/// Copies Steam's total into the hours of games that follow it.
const FOLLOW_STEAM: &str = "UPDATE games SET hours = ROUND(steam_minutes / 6.0) / 10.0
    WHERE hours_from = 'steam' AND steam_minutes >= 3";

/// What we know about a game when adding it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NewGame {
    pub igdb_id: Option<i64>,
    pub title: String,
    pub cover_url: Option<String>,
    pub release_year: Option<i32>,
    pub owned_on: Vec<i64>,
    pub catalog_platforms: Vec<i64>,
}

/// A game to bring in from Steam.
#[derive(Debug, Clone, PartialEq)]
pub struct SteamImport {
    pub game: NewGame,
    pub status: Status,
    pub appid: i64,
    pub minutes: i64,
    /// Whether its hours follow Steam. Otherwise they stay blank.
    pub hours: bool,
    /// The wishlist entry that becomes this game.
    pub wished: Option<i64>,
}

/// A game to bring in from Backloggd.
#[derive(Debug, Clone, PartialEq)]
pub struct BackloggdImport {
    pub game: NewGame,
    pub status: Status,
    pub rating: Option<i64>,
}

/// Everything about a deleted game, to put it back with `restore`.
#[derive(Debug, Clone, PartialEq)]
pub struct Deleted {
    /// Its whole row, by column, so nothing can be forgotten.
    row: Vec<(String, Value)>,
    /// DLC that belonged to it. Deleting it cleared that.
    dlc: Vec<i64>,
}

/// A platform the user picked in "What do you play on?".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MyPlatform {
    pub igdb_id: i64,
    pub name: String,
    pub abbreviation: String,
    /// Kept on old games, no longer offered for new ones.
    pub used_to_own: bool,
}

/// Columns that hold a manual sort order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortColumn {
    Backlog,
    RankInScore,
}

impl SortColumn {
    fn column(self) -> &'static str {
        match self {
            SortColumn::Backlog => "backlog_pos",
            SortColumn::RankInScore => "rank_in_score",
        }
    }
}

/// Each entry upgrades the schema by one version. Never edit an entry once
/// released; add a new one instead.
const MIGRATIONS: &[&str] = &[
    // v1
    "CREATE TABLE games (
        id              INTEGER PRIMARY KEY,
        igdb_id         INTEGER UNIQUE,
        title           TEXT NOT NULL,
        cover_url       TEXT,
        release_year    INTEGER,
        platforms       TEXT NOT NULL DEFAULT '',
        status          TEXT NOT NULL CHECK (status IN
                            ('playing','backlog','wishlist','paused','finished','dropped')),
        backlog_pos     INTEGER,
        rating          INTEGER CHECK (rating BETWEEN 1 AND 10),
        rank_in_score   INTEGER,
        hours           REAL,
        hours_category  TEXT CHECK (hours_category IN ('main','main_extras','completionist')),
        thoughts        TEXT NOT NULL DEFAULT '',
        start_date      TEXT,
        end_date        TEXT,
        completed_100   INTEGER NOT NULL DEFAULT 0,
        is_dlc          INTEGER NOT NULL DEFAULT 0,
        parent_id       INTEGER REFERENCES games(id) ON DELETE SET NULL,
        ttb_hastily     INTEGER,
        ttb_normally    INTEGER,
        ttb_completely  INTEGER,
        created_at      TEXT NOT NULL DEFAULT (datetime('now')),
        updated_at      TEXT NOT NULL DEFAULT (datetime('now'))
    );
    CREATE INDEX games_status ON games(status);",
    // v2: platforms. `owned_on` = platforms the user has it on, `catalog_platforms` =
    // every platform IGDB lists for it. Both are comma-separated IGDB platform ids.
    "ALTER TABLE games ADD COLUMN owned_on TEXT NOT NULL DEFAULT '';
    ALTER TABLE games ADD COLUMN catalog_platforms TEXT NOT NULL DEFAULT '';
    CREATE TABLE my_platforms (
        igdb_id      INTEGER PRIMARY KEY,
        name         TEXT NOT NULL,
        abbreviation TEXT NOT NULL,
        used_to_own  INTEGER NOT NULL DEFAULT 0,
        position     INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE catalog_platform_cache (
        igdb_id      INTEGER PRIMARY KEY,
        name         TEXT NOT NULL,
        abbreviation TEXT NOT NULL DEFAULT ''
    );",
    // v3: the color picked from the cover art, as "#rrggbb". NULL until found.
    "ALTER TABLE games ADD COLUMN cover_color TEXT;",
    // v4: your own estimate in hours. The ttb columns held IGDB's times until
    // 0.8.4 and aren't used now, but older versions of the app still expect them.
    // backlog_pos now orders every list, so places left over from the backlog go.
    "ALTER TABLE games ADD COLUMN ttb_count INTEGER;
    ALTER TABLE games ADD COLUMN my_estimate REAL;
    UPDATE games SET backlog_pos = NULL WHERE status <> 'backlog';",
    // v5: hours that follow Steam. Everything already filled in was typed.
    "ALTER TABLE games ADD COLUMN hours_from TEXT NOT NULL DEFAULT '';
    ALTER TABLE games ADD COLUMN steam_appid INTEGER;
    ALTER TABLE games ADD COLUMN steam_minutes INTEGER;
    UPDATE games SET hours_from = 'typed' WHERE hours IS NOT NULL;",
    // v6: a year picked for a game without a finish date.
    "ALTER TABLE games ADD COLUMN finish_year INTEGER;",
    // v7: the Steam app ids IGDB listed for a game, "" for none, so not every
    // check has to ask again.
    "CREATE TABLE steam_lookups (
        igdb_id  INTEGER PRIMARY KEY,
        appids   TEXT NOT NULL,
        asked_on TEXT NOT NULL DEFAULT CURRENT_DATE
    );",
];

const SELECT_GAME: &str = "SELECT id, igdb_id, title, cover_url, release_year, owned_on, catalog_platforms, status,
    backlog_pos, rating, rank_in_score, hours, hours_category, thoughts, start_date, end_date,
    completed_100, is_dlc, parent_id, my_estimate,
    created_at, updated_at, cover_color, hours_from, steam_appid, steam_minutes, finish_year FROM games";

fn game_from_row(row: &Row) -> rusqlite::Result<Game> {
    let status: String = row.get("status")?;
    let category: Option<String> = row.get("hours_category")?;
    Ok(Game {
        id: row.get("id")?,
        igdb_id: row.get("igdb_id")?,
        title: row.get("title")?,
        cover_url: row.get("cover_url")?,
        release_year: row.get("release_year")?,
        owned_on: parse_ids(&row.get::<_, String>("owned_on")?),
        catalog_platforms: parse_ids(&row.get::<_, String>("catalog_platforms")?),
        status: Status::parse(&status).unwrap_or(Status::Backlog),
        backlog_pos: row.get("backlog_pos")?,
        rating: row.get("rating")?,
        rank_in_score: row.get("rank_in_score")?,
        hours: row.get("hours")?,
        hours_category: category.as_deref().and_then(HoursCategory::parse),
        thoughts: row.get("thoughts")?,
        start_date: row.get("start_date")?,
        end_date: row.get("end_date")?,
        completed_100: row.get("completed_100")?,
        is_dlc: row.get("is_dlc")?,
        parent_id: row.get("parent_id")?,
        my_estimate: row.get("my_estimate")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
        cover_color: row.get("cover_color")?,
        hours_from: HoursFrom::parse(&row.get::<_, String>("hours_from")?),
        steam_appid: row.get("steam_appid")?,
        steam_minutes: row.get("steam_minutes")?,
        finish_year: row.get("finish_year")?,
    })
}

fn err(e: rusqlite::Error) -> String {
    e.to_string()
}

/// The words for adding a game twice.
fn already_here(e: rusqlite::Error) -> String {
    match e {
        rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::ConstraintViolation => {
            "That game is already in your library".to_string()
        }
        other => other.to_string(),
    }
}

/// The order to add several games in, and whether each gets a place. Backlog
/// and Now playing have places. The other lists show the newest first, so those
/// go in backwards to stand in the order they were shown in.
fn in_order<T>(games: &[T], status: impl Fn(&T) -> Status) -> Vec<(&T, bool)> {
    let (placed, others): (Vec<&T>, Vec<&T>) = games.iter().partition(|g| matches!(status(g), Status::Backlog | Status::Playing));
    placed.into_iter().map(|g| (g, true)).chain(others.into_iter().rev().map(|g| (g, false))).collect()
}

/// Empty strings from form fields become NULL.
fn non_empty(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Db {
    path: PathBuf,
}

/// Saving straight into games.sqlite waits for the disk several times, about a
/// quarter of a second on a hard disk, with the window frozen meanwhile. So
/// saves go to games.sqlite-wal first, in order, which is quick and survives
/// the app closing or crashing. Only a power cut can lose the last second or
/// so, never damage the file. A thread moves them into games.sqlite about a
/// second after the last one and empties the -wal file, so games.sqlite stays
/// the one file that matters.
struct Keeper {
    /// Told about every save.
    saved: Sender<()>,
    thread: JoinHandle<()>,
}

static KEEPERS: Mutex<BTreeMap<PathBuf, Keeper>> = Mutex::new(BTreeMap::new());

/// How long it has to be quiet before saves are moved.
const QUIET: Duration = Duration::from_secs(1);

/// Runs until the keeper is released. Holding `conn` open also keeps SQLite
/// from doing the move itself every time the app closes a connection.
fn keep(conn: Connection, saves: Receiver<()>) {
    let _ = conn.busy_timeout(Duration::from_millis(100));
    // Whatever was left when the app last closed.
    let mut moved = move_saves(&conn);
    loop {
        let next = if moved { saves.recv().map_err(|_| RecvTimeoutError::Disconnected) } else { saves.recv_timeout(QUIET) };
        match next {
            Ok(()) => moved = false,
            Err(RecvTimeoutError::Timeout) => moved = move_saves(&conn),
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    move_saves(&conn);
}

/// False when something else was using the file; then it's tried again.
fn move_saves(conn: &Connection) -> bool {
    // The slow part, which lets the app save meanwhile. Then emptying is quick.
    let _ = conn.query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |_| Ok(()));
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get::<_, i64>(0)).is_ok_and(|busy| busy == 0)
}

fn is_wal(conn: &Connection) -> bool {
    conn.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0)).is_ok_and(|mode| mode == "wal")
}

impl Db {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Db { path: path.into() }
    }

    #[cfg(test)]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn connect(&self) -> DbResult<Connection> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut conn = Connection::open(&self.path).map_err(err)?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")
            .map_err(err)?;
        if let Some(keeper) = KEEPERS.lock().unwrap_or_else(|e| e.into_inner()).get(&self.path) {
            // The keeper does the waiting for the disk and the moving.
            conn.execute_batch("PRAGMA synchronous = OFF; PRAGMA wal_autocheckpoint = 0;").map_err(err)?;
            let saved = keeper.saved.clone();
            let _ = conn.commit_hook(Some(move || {
                let _ = saved.send(());
                false // don't stop the save
            }));
        }
        Ok(conn)
    }

    /// Switches to WAL mode and starts this file's keeper. Folders that can't
    /// do WAL, such as some network drives, keep saving the slower way.
    fn start_keeper(&self) {
        let mut keepers = KEEPERS.lock().unwrap_or_else(|e| e.into_inner());
        if keepers.contains_key(&self.path) {
            return;
        }
        let Ok(conn) = Connection::open(&self.path) else { return };
        let _ = conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()));
        if !is_wal(&conn) {
            return;
        }
        let (saved, saves) = channel();
        let thread = std::thread::spawn(move || keep(conn, saves));
        keepers.insert(self.path.clone(), Keeper { saved, thread });
    }

    /// Writes everything into the one file and lets go of it, before it's
    /// replaced or removed. `init` picks it up again.
    pub fn release(&self) {
        let keeper = KEEPERS.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.path);
        if let Some(Keeper { saved, thread }) = keeper {
            drop(saved);
            let _ = thread.join();
        }
    }

    /// Creates the database if needed and applies any pending migrations.
    pub fn init(&self) -> DbResult<()> {
        let mut conn = self.connect()?;
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(err)?;
        for (index, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
            let tx = conn.transaction().map_err(err)?;
            tx.execute_batch(sql).map_err(err)?;
            tx.execute_batch(&format!("PRAGMA user_version = {}", index + 1))
                .map_err(err)?;
            tx.commit().map_err(err)?;
        }
        drop(conn);
        self.start_keeper();
        Ok(())
    }

    pub fn get(&self, id: i64) -> DbResult<Option<Game>> {
        let conn = self.connect()?;
        conn.query_row(&format!("{SELECT_GAME} WHERE id = ?1"), [id], game_from_row)
            .optional()
            .map_err(err)
    }

    pub fn all(&self) -> DbResult<Vec<Game>> {
        self.query(&format!("{SELECT_GAME} ORDER BY title COLLATE NOCASE"), [])
    }

    pub fn by_status(&self, status: Status) -> DbResult<Vec<Game>> {
        let order = match status {
            Status::Backlog => "backlog_pos IS NULL, backlog_pos, id",
            Status::Finished => "rating IS NULL, rating DESC, rank_in_score, title COLLATE NOCASE",
            // The last one started goes last, on the dashed spot where it was
            // dropped. Games from before 0.4.0 have no place and go by start date.
            Status::Playing => "backlog_pos IS NOT NULL, backlog_pos, start_date IS NOT NULL, start_date, id",
            // The order you dragged them into, with newcomers in front.
            _ => "backlog_pos IS NOT NULL, backlog_pos, updated_at DESC, id DESC",
        };
        self.query(
            &format!("{SELECT_GAME} WHERE status = ?1 ORDER BY {order}"),
            [status.as_str()],
        )
    }

    /// Every rated game, best first: by score, then by manual rank within the score.
    pub fn ranked(&self) -> DbResult<Vec<Game>> {
        self.query(
            &format!(
                "{SELECT_GAME} WHERE rating IS NOT NULL
                 ORDER BY rating DESC, rank_in_score IS NULL, rank_in_score, title COLLATE NOCASE"
            ),
            [],
        )
    }

    fn query(&self, sql: &str, params: impl rusqlite::Params) -> DbResult<Vec<Game>> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare(sql).map_err(err)?;
        let rows = stmt.query_map(params, game_from_row).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    /// Adds a game. New backlog games go to the bottom of the backlog.
    pub fn insert(&self, game: &NewGame, status: Status) -> DbResult<i64> {
        let conn = self.connect()?;
        let backlog_pos = match status {
            Status::Backlog | Status::Playing => Some(next_position(&conn, SortColumn::Backlog, None)?),
            _ => None,
        };
        // Same as starting a game later: it starts today.
        let start_date = (status == Status::Playing).then(|| chrono::Local::now().format("%Y-%m-%d").to_string());
        conn.execute(
            "INSERT INTO games (igdb_id, title, cover_url, release_year, owned_on, catalog_platforms,
                                status, backlog_pos, start_date)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                game.igdb_id,
                game.title.trim(),
                game.cover_url,
                game.release_year,
                join_ids(&game.owned_on),
                join_ids(&game.catalog_platforms),
                status.as_str(),
                backlog_pos,
                start_date
            ],
        )
        .map_err(already_here)?;
        Ok(conn.last_insert_rowid())
    }

    /// Saves every user-editable field. Keeps sort positions consistent:
    /// a game that enters the backlog goes to its bottom, and a game whose
    /// rating changes goes to the bottom of its new score.
    pub fn update(&self, game: &Game) -> DbResult<()> {
        let old = self.get(game.id)?.ok_or("Game not found")?;
        let mut conn = self.connect()?;

        // Sort positions always come from the database, not from `game`: an
        // edit panel opened before a drag or Up/Down holds stale positions.
        // A finished game only has a place on the Not rated shelf.
        let same_list = game.status == old.status && (game.status != Status::Finished || game.rating == old.rating);
        let mut backlog_pos = old.backlog_pos.filter(|_| same_list);
        let started = game.status == Status::Playing && old.status != Status::Playing;
        if started || (game.status == Status::Backlog && backlog_pos.is_none()) {
            backlog_pos = Some(next_position(&conn, SortColumn::Backlog, None)?);
        }

        let mut rank_in_score = old.rank_in_score;
        if game.rating != old.rating || (game.rating.is_some() && rank_in_score.is_none()) {
            rank_in_score = match game.rating {
                Some(score) => Some(next_position(&conn, SortColumn::RankInScore, Some(score))?),
                None => None,
            };
        }

        // Starting a game stamps today's date unless one was already set.
        let mut start_date = non_empty(&game.start_date).map(str::to_string);
        if started && start_date.is_none() {
            start_date = Some(chrono::Local::now().format("%Y-%m-%d").to_string());
        }

        // Hours nobody touched stay as they are in the database, where a check
        // with Steam may have filled them in since `game` was read.
        let (hours, hours_from) = match (game.hours_from, game.hours) {
            (HoursFrom::Nowhere, None) => (old.hours, old.hours_from),
            (HoursFrom::Nowhere, Some(h)) => (Some(h), HoursFrom::Typed),
            (from, hours) => (hours, from),
        };

        let tx = conn.transaction().map_err(err)?;
        tx.execute(
            "UPDATE games SET
                title = ?2, owned_on = ?3, status = ?4, backlog_pos = ?5, rating = ?6,
                rank_in_score = ?7, hours = ?8, hours_category = ?9, thoughts = ?10,
                start_date = ?11, end_date = ?12, completed_100 = ?13, is_dlc = ?14,
                parent_id = ?15, cover_color = COALESCE(?16, cover_color),
                my_estimate = ?17, hours_from = ?18, steam_appid = ?19,
                steam_minutes = CASE WHEN steam_appid IS ?19 THEN steam_minutes ELSE ?20 END,
                finish_year = ?21,
                updated_at = datetime('now')
             WHERE id = ?1",
            params![
                game.id,
                game.title.trim(),
                join_ids(&game.owned_on),
                game.status.as_str(),
                backlog_pos,
                game.rating,
                rank_in_score,
                hours,
                game.hours_category.map(HoursCategory::as_str),
                game.thoughts,
                start_date,
                non_empty(&game.end_date),
                game.completed_100,
                game.is_dlc,
                if game.is_dlc { game.parent_id } else { None },
                game.cover_color,
                game.my_estimate,
                hours_from.as_str(),
                // None is a copy from before a check matched it.
                game.steam_appid.or(old.steam_appid),
                game.steam_minutes,
                game.finish_year.filter(|_| !game.has_end_date()),
            ],
        )
        .map_err(err)?;
        tx.execute(&format!("{FOLLOW_STEAM} AND id = ?1"), [game.id]).map_err(err)?;
        tx.commit().map_err(err)
    }

    // ---- Steam ----

    /// Stores what Steam says, all in one save. With `start`, blank games that
    /// were never touched start following. Returns whether anything changed.
    pub fn save_steam(&self, totals: &[Total], start: bool) -> DbResult<bool> {
        let mut conn = self.connect()?;
        let tx = conn.transaction().map_err(err)?;
        let changed = store_totals(&tx, totals, start)?;
        tx.commit().map_err(err)?;
        Ok(changed)
    }

    /// The end of the Steam import, all in one save: adds `games`, lets the
    /// ones in `fill` follow Steam and leaves the hours of the ones in `leave`.
    pub fn import_steam(&self, games: &[SteamImport], totals: &[Total], fill: &[i64], leave: &[i64]) -> DbResult<()> {
        let mut conn = self.connect()?;
        let tx = conn.transaction().map_err(err)?;
        for (game, has_place) in in_order(games, |g| g.status) {
            let place = if has_place { Some(next_position(&tx, SortColumn::Backlog, None)?) } else { None };
            add_from_steam(&tx, game, place)?;
        }
        for (ids, from) in [(fill, HoursFrom::Steam), (leave, HoursFrom::Typed)] {
            for id in ids {
                tx.execute("UPDATE games SET hours_from = ?2 WHERE id = ?1", params![id, from.as_str()]).map_err(err)?;
            }
        }
        // Games without a platform, such as from Backloggd, are on PC from
        // here on, or the next checks would pass them over.
        for id in fill {
            tx.execute("UPDATE games SET owned_on = ?2 WHERE id = ?1 AND owned_on = ''", params![id, join_ids(&[crate::steam::PC])]).map_err(err)?;
        }
        store_totals(&tx, totals, true)?;
        // Also when no total changed, for the games that were just added.
        tx.execute(FOLLOW_STEAM, []).map_err(err)?;
        tx.commit().map_err(err)
    }

    /// Makes a game follow Steam, in place of a typed number.
    pub fn follow_steam(&self, id: i64) -> DbResult<()> {
        let conn = self.connect()?;
        conn.execute("UPDATE games SET hours_from = 'steam', hours = ROUND(steam_minutes / 6.0) / 10.0 WHERE id = ?1 AND steam_minutes >= 3", [id])
            .map_err(err)?;
        Ok(())
    }

    /// Hours stay and count as typed from now on. Blank ones can be filled in
    /// again if Steam is linked again. Matches are kept.
    pub fn unlink_steam(&self) -> DbResult<()> {
        let conn = self.connect()?;
        conn.execute("UPDATE games SET steam_minutes = NULL, hours_from = CASE WHEN hours IS NULL THEN '' ELSE 'typed' END", [])
            .map_err(err)?;
        Ok(())
    }

    /// Stores the color found in a game's cover. Leaves `updated_at` alone,
    /// because the Paused, Wishlist and Dropped shelves sort by it.
    pub fn set_cover_colors(&self, colors: &[(i64, String)]) -> DbResult<()> {
        let mut conn = self.connect()?;
        let tx = conn.transaction().map_err(err)?;
        for (id, color) in colors {
            tx.execute("UPDATE games SET cover_color = ?2 WHERE id = ?1", params![id, color])
                .map_err(err)?;
        }
        tx.commit().map_err(err)
    }

    /// Games that have cover art but no color yet: (id, cover url).
    pub fn missing_colors(&self) -> DbResult<Vec<(i64, String)>> {
        let conn = self.connect()?;
        let mut stmt = conn
            .prepare("SELECT id, cover_url FROM games WHERE cover_url IS NOT NULL AND cover_color IS NULL")
            .map_err(err)?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    /// Stores a manual order: the first id gets position 0, the next 1, and so on.
    pub fn reorder(&self, column: SortColumn, ids_in_order: &[i64]) -> DbResult<()> {
        let mut conn = self.connect()?;
        let tx = conn.transaction().map_err(err)?;
        {
            let sql = format!("UPDATE games SET {} = ?1 WHERE id = ?2", column.column());
            let mut stmt = tx.prepare(&sql).map_err(err)?;
            for (position, id) in ids_in_order.iter().enumerate() {
                stmt.execute(params![position as i64, id]).map_err(err)?;
            }
        }
        tx.commit().map_err(err)
    }

    /// Puts games in a year. Ones with a finish date keep the year it sets.
    pub fn set_finish_year(&self, ids: &[i64], year: i32) -> DbResult<()> {
        let mut conn = self.connect()?;
        let tx = conn.transaction().map_err(err)?;
        for id in ids {
            tx.execute("UPDATE games SET finish_year = ?2 WHERE id = ?1 AND COALESCE(end_date, '') = ''", params![id, year]).map_err(err)?;
        }
        tx.commit().map_err(err)
    }

    pub fn delete(&self, id: i64) -> DbResult<Deleted> {
        let mut conn = self.connect()?;
        let tx = conn.transaction().map_err(err)?;
        let deleted = {
            let mut stmt = tx.prepare("SELECT * FROM games WHERE id = ?1").map_err(err)?;
            let columns: Vec<String> = stmt.column_names().map(str::to_string).collect();
            let row = stmt
                .query_row([id], |r| columns.iter().enumerate().map(|(i, name)| Ok((name.clone(), r.get(i)?))).collect())
                .optional()
                .map_err(err)?
                .ok_or("Game not found")?;
            let mut stmt = tx.prepare("SELECT id FROM games WHERE parent_id = ?1").map_err(err)?;
            let dlc = stmt.query_map([id], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
            Deleted { row, dlc }
        };
        tx.execute("DELETE FROM games WHERE id = ?1", [id]).map_err(err)?;
        tx.commit().map_err(err)?;
        Ok(deleted)
    }

    /// Puts a deleted game back exactly as it was, its place included.
    pub fn restore(&self, deleted: &Deleted) -> DbResult<()> {
        let mut conn = self.connect()?;
        let tx = conn.transaction().map_err(err)?;
        let exists = |id: &Value| tx.query_row("SELECT EXISTS (SELECT 1 FROM games WHERE id = ?1)", [id], |r| r.get::<_, bool>(0)).map_err(err);
        let mut row = deleted.row.clone();
        for (name, value) in &mut row {
            // A game added since can have taken its number, and the game a DLC
            // belongs to can be gone as well.
            if (name == "id" && exists(value)?) || (name == "parent_id" && !exists(value)?) {
                *value = Value::Null;
            }
        }
        let names: Vec<&str> = row.iter().map(|(name, _)| name.as_str()).collect();
        let marks = vec!["?"; row.len()].join(", ");
        tx.execute(
            &format!("INSERT INTO games ({}) VALUES ({marks})", names.join(", ")),
            rusqlite::params_from_iter(row.iter().map(|(_, value)| value)),
        )
        .map_err(already_here)?;
        let id = tx.last_insert_rowid();
        for dlc in &deleted.dlc {
            tx.execute("UPDATE games SET parent_id = ?2 WHERE id = ?1 AND parent_id IS NULL", [*dlc, id]).map_err(err)?;
        }
        tx.commit().map_err(err)
    }

    // ---- Backloggd ----

    /// Adds games from Backloggd, all in one save. Rated ones line up after the
    /// games with their score, in the order given.
    pub fn import_backloggd(&self, games: &[BackloggdImport]) -> DbResult<()> {
        let mut conn = self.connect()?;
        let tx = conn.transaction().map_err(err)?;
        // Rated ones have a place in their score, so those go in forwards.
        let (rated, others): (Vec<_>, Vec<_>) = games.iter().cloned().partition(|g| g.rating.is_some());
        for (import, has_place) in rated.iter().map(|g| (g, false)).chain(in_order(&others, |g| g.status)) {
            let place = if has_place { Some(next_position(&tx, SortColumn::Backlog, None)?) } else { None };
            let rank = match import.rating {
                Some(score) => Some(next_position(&tx, SortColumn::RankInScore, Some(score))?),
                None => None,
            };
            let game = &import.game;
            tx.execute(
                "INSERT INTO games (igdb_id, title, cover_url, release_year, owned_on, catalog_platforms,
                                    status, backlog_pos, rating, rank_in_score)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    game.igdb_id,
                    game.title.trim(),
                    game.cover_url,
                    game.release_year,
                    join_ids(&game.owned_on),
                    join_ids(&game.catalog_platforms),
                    import.status.as_str(),
                    place,
                    import.rating,
                    rank,
                ],
            )
            .map_err(err)?;
        }
        tx.commit().map_err(err)
    }

    /// Finished games with no score yet: the tray under the wall.
    pub fn unrated_finished(&self) -> DbResult<Vec<Game>> {
        self.query(
            &format!("{SELECT_GAME} WHERE status = 'finished' AND rating IS NULL
                 ORDER BY backlog_pos IS NOT NULL, backlog_pos, updated_at DESC, id DESC"),
            [],
        )
    }

    pub fn set_status(&self, id: i64, status: Status) -> DbResult<()> {
        let mut game = self.get(id)?.ok_or("Game not found")?;
        game.status = status;
        self.update(&game)
    }

    /// Gives a game a score (or none) and puts it just before `before`
    /// within that score, or at the end when `before` is None.
    pub fn place_in_score(&self, id: i64, score: Option<i64>, before: Option<i64>) -> DbResult<()> {
        let mut game = self.get(id)?.ok_or("Game not found")?;
        if game.rating != score {
            game.rating = score;
            if game.status != Status::Finished && game.status != Status::Dropped && score.is_some() {
                // Dropping the game you're playing on a score finishes it today.
                if game.status == Status::Playing && game.year().is_none() {
                    game.end_date = Some(chrono::Local::now().format("%Y-%m-%d").to_string());
                }
                game.status = Status::Finished;
            }
            self.update(&game)?;
        }
        let Some(score) = score else {
            let mut ids: Vec<i64> = self.unrated_finished()?.into_iter().map(|g| g.id).filter(|g| *g != id).collect();
            let index = before.and_then(|b| ids.iter().position(|x| *x == b)).unwrap_or(ids.len());
            ids.insert(index, id);
            return self.reorder(SortColumn::Backlog, &ids);
        };
        let mut ids: Vec<i64> = self
            .ranked()?
            .into_iter()
            .filter(|g| g.rating == Some(score) && g.id != id)
            .map(|g| g.id)
            .collect();
        let index = before.and_then(|b| ids.iter().position(|x| *x == b)).unwrap_or(ids.len());
        ids.insert(index, id);
        self.reorder(SortColumn::RankInScore, &ids)
    }

    /// Moves a game one place up (-1) or down (+1) among games with its score.
    pub fn nudge_rank(&self, id: i64, delta: i64) -> DbResult<()> {
        let game = self.get(id)?.ok_or("Game not found")?;
        let Some(score) = game.rating else { return Ok(()) };
        let mut ids: Vec<i64> = self
            .ranked()?
            .into_iter()
            .filter(|g| g.rating == Some(score))
            .map(|g| g.id)
            .collect();
        let Some(from) = ids.iter().position(|x| *x == id) else { return Ok(()) };
        let to = (from as i64 + delta).clamp(0, ids.len() as i64 - 1) as usize;
        let moved = ids.remove(from);
        ids.insert(to, moved);
        self.reorder(SortColumn::RankInScore, &ids)
    }

    /// Changes status by dropping a game on a shelf. It lands just before
    /// `before`, or at the end. Now playing sorts itself by start date.
    pub fn place_in_status(&self, id: i64, status: Status, before: Option<i64>) -> DbResult<()> {
        let game = self.get(id)?.ok_or("Game not found")?;
        if game.status != status {
            self.set_status(id, status)?;
        }
        if matches!(status, Status::Playing | Status::Finished) {
            return Ok(());
        }
        let mut ids: Vec<i64> = self
            .by_status(status)?
            .into_iter()
            .filter(|g| g.id != id)
            .map(|g| g.id)
            .collect();
        let index = before.and_then(|b| ids.iter().position(|x| *x == b)).unwrap_or(ids.len());
        ids.insert(index, id);
        self.reorder(SortColumn::Backlog, &ids)
    }

    // ---- Platforms ----

    pub fn my_platforms(&self) -> DbResult<Vec<MyPlatform>> {
        let conn = self.connect()?;
        let mut stmt = conn
            .prepare("SELECT igdb_id, name, abbreviation, used_to_own FROM my_platforms ORDER BY position")
            .map_err(err)?;
        let rows = stmt
            .query_map([], |row| {
                Ok(MyPlatform {
                    igdb_id: row.get(0)?,
                    name: row.get(1)?,
                    abbreviation: row.get(2)?,
                    used_to_own: row.get(3)?,
                })
            })
            .map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    /// Replaces the whole list, keeping the given order.
    pub fn save_my_platforms(&self, platforms: &[MyPlatform]) -> DbResult<()> {
        let mut conn = self.connect()?;
        let tx = conn.transaction().map_err(err)?;
        tx.execute("DELETE FROM my_platforms", []).map_err(err)?;
        for (position, p) in platforms.iter().enumerate() {
            tx.execute(
                "INSERT INTO my_platforms (igdb_id, name, abbreviation, used_to_own, position)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![p.igdb_id, p.name, p.abbreviation, p.used_to_own, position as i64],
            )
            .map_err(err)?;
        }
        tx.commit().map_err(err)
    }

    /// What IGDB lists on Steam, asked in the last month: (IGDB id, app ids).
    pub fn steam_lookups(&self) -> DbResult<Vec<(i64, Vec<i64>)>> {
        let conn = self.connect()?;
        let mut stmt =
            conn.prepare("SELECT igdb_id, appids FROM steam_lookups WHERE asked_on > date('now', '-30 days')").map_err(err)?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, parse_ids(&r.get::<_, String>(1)?)))).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    /// Notes the answer for every game that was asked about.
    pub fn save_steam_lookups(&self, asked: &[i64], listed: &[(i64, i64)]) -> DbResult<()> {
        let mut conn = self.connect()?;
        let tx = conn.transaction().map_err(err)?;
        for id in asked {
            let appids: Vec<i64> = listed.iter().filter(|(game, _)| game == id).map(|(_, appid)| *appid).collect();
            tx.execute("INSERT OR REPLACE INTO steam_lookups (igdb_id, appids) VALUES (?1, ?2)", params![id, join_ids(&appids)]).map_err(err)?;
        }
        tx.commit().map_err(err)
    }

    pub fn cached_catalog_platforms(&self) -> DbResult<Vec<(i64, String, String)>> {
        let conn = self.connect()?;
        let mut stmt = conn
            .prepare("SELECT igdb_id, name, abbreviation FROM catalog_platform_cache ORDER BY name COLLATE NOCASE")
            .map_err(err)?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    pub fn cache_catalog_platforms(&self, list: &[(i64, String, String)]) -> DbResult<()> {
        let mut conn = self.connect()?;
        let tx = conn.transaction().map_err(err)?;
        tx.execute("DELETE FROM catalog_platform_cache", []).map_err(err)?;
        for (id, name, abbreviation) in list {
            tx.execute(
                "INSERT OR REPLACE INTO catalog_platform_cache (igdb_id, name, abbreviation) VALUES (?1, ?2, ?3)",
                params![id, name, abbreviation],
            )
            .map_err(err)?;
        }
        tx.commit().map_err(err)
    }

    /// Resolves a platform name to an id: the IGDB cache first, then the built-in list.
    pub fn platform_id_for_name(&self, name: &str) -> Option<i64> {
        let conn = self.connect().ok()?;
        conn.query_row("SELECT igdb_id FROM catalog_platform_cache WHERE name = ?1", [name], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
            .or_else(|| crate::platforms::builtin_id_for_name(name))
    }

    /// Replaces the database file with a backup, after saving a safety copy.
    pub fn restore_from(&self, backup: &Path, safety_copy: &Path) -> DbResult<()> {
        // Any schema version is fine (init() upgrades it); it just needs a games table.
        Connection::open_with_flags(backup, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .and_then(|c| c.query_row("SELECT COUNT(*) FROM games", [], |r| r.get::<_, i64>(0)))
            .map_err(|_| "That file isn't a Game Tracker backup".to_string())?;
        if self.path.exists() {
            self.backup_to(safety_copy)?;
            self.release();
            if let Err(e) = std::fs::remove_file(&self.path) {
                self.start_keeper();
                return Err(e.to_string());
            }
        }
        Db::new(backup).backup_to(&self.path)?;
        self.init()
    }

    /// Copies the whole database into a new file, safely even while in use.
    pub fn backup_to(&self, target: &Path) -> DbResult<()> {
        let conn = self.connect()?;
        conn.execute("VACUUM INTO ?1", [target.to_string_lossy()])
            .map_err(err)?;
        Ok(())
    }
}

/// Keeps what Steam says about games in the app, and says whether any of it is
/// new. `start` lets blank ones that were never touched follow Steam.
fn store_totals(conn: &Connection, totals: &[Total], start: bool) -> DbResult<bool> {
    let mut changed = 0;
    for t in totals {
        changed += conn
            .execute(
                "UPDATE games SET steam_appid = ?2, steam_minutes = ?3,
                    hours_from = CASE WHEN ?4 AND hours_from = '' AND hours IS NULL AND ?3 >= 3 THEN 'steam' ELSE hours_from END
                 WHERE id = ?1 AND (steam_appid IS NOT ?2 OR steam_minutes IS NOT ?3
                    OR (?4 AND hours_from = '' AND hours IS NULL AND ?3 >= 3))",
                params![t.id, t.appid, t.minutes, start],
            )
            .map_err(err)?;
    }
    if changed > 0 {
        conn.execute(FOLLOW_STEAM, []).map_err(err)?;
    }
    Ok(changed > 0)
}

/// Its hours are filled in by the FOLLOW_STEAM that ends the import. Steam
/// doesn't say when a game was played, so it gets no dates.
fn add_from_steam(conn: &Connection, import: &SteamImport, place: Option<i64>) -> DbResult<()> {
    let game = &import.game;
    let from = match (import.hours, import.minutes >= 3) {
        (false, _) => HoursFrom::Typed,
        (true, true) => HoursFrom::Steam,
        (true, false) => HoursFrom::Nowhere,
    };
    if let Some(id) = import.wished {
        let mut on: Vec<i64> =
            conn.query_row("SELECT owned_on FROM games WHERE id = ?1", [id], |r| Ok(parse_ids(&r.get::<_, String>(0)?))).map_err(err)?;
        on.extend(game.owned_on.iter().filter(|p| !on.contains(p)).copied().collect::<Vec<_>>());
        conn.execute(
            "UPDATE games SET status = ?2, owned_on = ?3, backlog_pos = ?4, steam_appid = ?5, steam_minutes = ?6,
                hours_from = CASE WHEN hours IS NULL THEN ?7 ELSE hours_from END, updated_at = datetime('now')
             WHERE id = ?1",
            params![id, import.status.as_str(), join_ids(&on), place, import.appid, import.minutes, from.as_str()],
        )
        .map_err(err)?;
        return Ok(());
    }
    conn.execute(
        "INSERT INTO games (igdb_id, title, cover_url, release_year, owned_on, catalog_platforms,
                            status, backlog_pos, hours_from, steam_appid, steam_minutes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            game.igdb_id,
            game.title.trim(),
            game.cover_url,
            game.release_year,
            join_ids(&game.owned_on),
            join_ids(&game.catalog_platforms),
            import.status.as_str(),
            place,
            from.as_str(),
            import.appid,
            import.minutes,
        ],
    )
    .map_err(err)?;
    Ok(())
}

/// One past the largest position, so the item lands at the bottom.
/// For ranks, only games with the same score count.
fn next_position(conn: &Connection, column: SortColumn, score: Option<i64>) -> DbResult<i64> {
    let col = column.column();
    let max: Option<i64> = match score {
        Some(score) => conn.query_row(
            &format!("SELECT MAX({col}) FROM games WHERE rating = ?1"),
            [score],
            |row| row.get(0),
        ),
        None => conn.query_row(&format!("SELECT MAX({col}) FROM games"), [], |row| {
            row.get(0)
        }),
    }
    .map_err(err)?;
    Ok(max.map_or(0, |m| m + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deleted_game_comes_back_whole() {
        let db = temp_db();
        let add = |title: &str| db.insert(&NewGame { igdb_id: Some(title.len() as i64), title: title.into(), ..Default::default() }, Status::Finished).unwrap();
        let ids = [add("a"), add("bb"), add("ccc")];
        for id in ids {
            db.place_in_score(id, Some(8), None).unwrap();
        }
        let dlc = add("four");
        db.update(&Game { is_dlc: true, parent_id: Some(ids[1]), ..db.get(dlc).unwrap().unwrap() }).unwrap();
        let edited = Game { thoughts: "Great".into(), hours: Some(12.5), end_date: Some("2026-01-02".into()), completed_100: true, ..db.get(ids[1]).unwrap().unwrap() };
        db.update(&edited).unwrap();
        db.set_cover_colors(&[(ids[1], "#123456".into())]).unwrap();
        let before = db.all().unwrap();
        let order = db.ranked().unwrap();

        let deleted = db.delete(ids[1]).unwrap();
        assert_eq!((db.get(ids[1]).unwrap(), db.get(dlc).unwrap().unwrap().parent_id), (None, None));
        db.restore(&deleted).unwrap();
        assert_eq!((db.all().unwrap(), db.ranked().unwrap()), (before, order));
        assert_eq!(db.restore(&deleted), Err("That game is already in your library".into()));

        // The last number gets used again, and a base game can go as well.
        let (last, _) = (db.delete(dlc).unwrap(), db.delete(ids[1]).unwrap());
        let new = add("fifth");
        assert_eq!(new, dlc);
        db.restore(&last).unwrap();
        let back = db.all().unwrap().into_iter().find(|g| g.title == "four").unwrap();
        assert!(back.id != new && back.parent_id.is_none());
        assert!(db.delete(999).is_err());
    }

    #[test]
    fn backloggd_games_line_up() {
        let db = temp_db();
        let here = db.insert(&NewGame { title: "Here".into(), ..Default::default() }, Status::Finished).unwrap();
        db.place_in_score(here, Some(9), None).unwrap();
        let new = |title: &str, status, rating| BackloggdImport { game: NewGame { title: title.into(), ..Default::default() }, status, rating };
        let games = [
            new("Z", Status::Finished, Some(9)),
            new("A", Status::Finished, Some(9)),
            new("Ten", Status::Finished, Some(10)),
            new("Later", Status::Backlog, None),
            new("Last", Status::Backlog, None),
        ];
        db.import_backloggd(&games).unwrap();
        let titles = |list: Vec<Game>| list.into_iter().map(|g| g.title).collect::<Vec<_>>();
        assert_eq!(titles(db.ranked().unwrap()), ["Ten", "Here", "Z", "A"]);
        assert_eq!(titles(db.by_status(Status::Backlog).unwrap()), ["Later", "Last"]);
    }

    fn temp_db() -> Db {
        let dir = std::env::temp_dir().join(format!(
            "game-tracker-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let db = Db::new(dir.join("games.sqlite"));
        db.init().unwrap();
        db
    }

    fn add(db: &Db, title: &str, status: Status) -> i64 {
        let game = NewGame {
            title: title.into(),
            ..Default::default()
        };
        db.insert(&game, status).unwrap()
    }

    #[test]
    fn a_finish_date_sets_the_year_and_a_picked_one_gives_way() {
        let db = temp_db();
        let id = add(&db, "A", Status::Finished);
        let get = || db.get(id).unwrap().unwrap();
        assert_eq!(get().year(), None);
        db.set_finish_year(&[id], 2024).unwrap();
        assert_eq!((get().year(), get().has_end_date()), (Some(2024), false));

        let dated = Game { end_date: Some("2025-08-03".into()), ..get() };
        assert_eq!(dated.year(), Some(2025));
        db.update(&dated).unwrap();
        assert_eq!((get().year(), get().finish_year), (Some(2025), None));
        db.set_finish_year(&[id], 2020).unwrap();
        assert_eq!(get().finish_year, None);

        // Clearing the date, which the form does with an empty one, lets go.
        db.update(&Game { end_date: Some(String::new()), ..get() }).unwrap();
        assert_eq!(get().year(), None);
        // A start date alone says nothing.
        db.update(&Game { start_date: Some("2023-01-01".into()), ..get() }).unwrap();
        assert_eq!(get().year(), None);
    }

    #[test]
    fn dropping_a_game_with_a_year_on_a_score_adds_no_date() {
        let db = temp_db();
        let (a, b) = (add(&db, "A", Status::Playing), add(&db, "B", Status::Playing));
        db.set_finish_year(&[a], 2019).unwrap();
        for id in [a, b] {
            db.place_in_score(id, Some(8), None).unwrap();
        }
        assert_eq!((db.get(a).unwrap().unwrap().year(), db.get(a).unwrap().unwrap().has_end_date()), (Some(2019), false));
        assert!(db.get(b).unwrap().unwrap().has_end_date());
    }

    #[test]
    fn saving_a_stale_copy_keeps_the_new_order() {
        let db = temp_db();
        let a = add(&db, "A", Status::Finished);
        let b = add(&db, "B", Status::Finished);
        db.place_in_score(a, Some(9), None).unwrap();
        db.place_in_score(b, Some(9), None).unwrap();
        let stale = db.get(b).unwrap().unwrap(); // edit panel opened here
        db.nudge_rank(b, -1).unwrap(); // then Up
        db.update(&Game { thoughts: "great".into(), ..stale }).unwrap();
        let order: Vec<i64> = db.ranked().unwrap().into_iter().map(|g| g.id).collect();
        assert_eq!(order, [b, a]);
    }

    #[test]
    fn cover_color_keeps_updated_at_and_survives_a_stale_form() {
        let db = temp_db();
        let id = db
            .insert(&NewGame { title: "A".into(), cover_url: Some("https://x/a.jpg".into()), ..Default::default() }, Status::Paused)
            .unwrap();
        let conn = db.connect().unwrap();
        conn.execute("UPDATE games SET updated_at = '2020-01-01 00:00:00'", []).unwrap();
        let stale = db.get(id).unwrap().unwrap(); // form opened before the color was found
        assert_eq!(db.missing_colors().unwrap(), [(id, "https://x/a.jpg".to_string())]);
        db.set_cover_colors(&[(id, "#aa3311".to_string())]).unwrap();
        let game = db.get(id).unwrap().unwrap();
        assert_eq!(game.cover_color.as_deref(), Some("#aa3311"));
        assert_eq!(game.updated_at, "2020-01-01 00:00:00");
        assert!(db.missing_colors().unwrap().is_empty());
        db.update(&stale).unwrap();
        assert_eq!(db.get(id).unwrap().unwrap().cover_color.as_deref(), Some("#aa3311"));
        db.update(&Game { cover_color: Some("#112233".into()), ..stale }).unwrap();
        assert_eq!(db.get(id).unwrap().unwrap().cover_color.as_deref(), Some("#112233"));
    }

    #[test]
    fn dropping_the_current_game_on_a_score_finishes_it_today() {
        let db = temp_db();
        let id = add(&db, "A", Status::Playing);
        db.place_in_score(id, Some(8), None).unwrap();
        let game = db.get(id).unwrap().unwrap();
        assert_eq!(game.status, Status::Finished);
        assert!(game.end_date.is_some());
    }

    #[test]
    fn now_playing_is_newest_start_last() {
        let db = temp_db();
        let old = add(&db, "Old", Status::Playing);
        let undated = add(&db, "Undated", Status::Playing);
        let new = add(&db, "New", Status::Playing);
        let conn = db.connect().unwrap();
        // Saved before 0.4.0, so without a place.
        conn.execute("UPDATE games SET backlog_pos = NULL", []).unwrap();
        conn.execute("UPDATE games SET start_date = '2026-11-01' WHERE id = ?1", [old]).unwrap();
        conn.execute("UPDATE games SET start_date = '2026-12-14' WHERE id = ?1", [new]).unwrap();
        conn.execute("UPDATE games SET start_date = NULL WHERE id = ?1", [undated]).unwrap();
        // Editing a game must not move it.
        conn.execute("UPDATE games SET updated_at = '2099-01-01' WHERE id = ?1", [old]).unwrap();
        let order = || db.by_status(Status::Playing).unwrap().iter().map(|g| g.id).collect::<Vec<_>>();
        assert_eq!(order(), [undated, old, new]);
        // One added now goes last, and so does a paused one picked up again,
        // which keeps the day it was first started.
        let added = add(&db, "Added", Status::Playing);
        assert!(db.get(added).unwrap().unwrap().start_date.is_some());
        db.set_status(old, Status::Paused).unwrap();
        db.place_in_status(old, Status::Playing, None).unwrap();
        assert_eq!(order(), [undated, new, added, old]);
        assert_eq!(db.get(old).unwrap().unwrap().start_date.as_deref(), Some("2026-11-01"));
    }

    #[test]
    fn starting_a_game_stamps_the_start_date() {
        let db = temp_db();
        let id = add(&db, "A", Status::Backlog);
        db.place_in_status(id, Status::Playing, None).unwrap();
        assert!(db.get(id).unwrap().unwrap().start_date.is_some());
    }

    #[test]
    fn steam_answers_are_kept_a_month() {
        let db = temp_db();
        db.save_steam_lookups(&[72, 73], &[(72, 620), (72, 621)]).unwrap();
        assert_eq!(db.steam_lookups().unwrap(), [(72, vec![620, 621]), (73, vec![])]);
        db.connect().unwrap().execute("UPDATE steam_lookups SET asked_on = date('now', '-31 days') WHERE igdb_id = 73", []).unwrap();
        assert_eq!(db.steam_lookups().unwrap(), [(72, vec![620, 621])]);
        db.save_steam_lookups(&[73], &[(73, 9)]).unwrap();
        assert_eq!(db.steam_lookups().unwrap(), [(72, vec![620, 621]), (73, vec![9])]);
    }

    #[test]
    fn restore_accepts_an_old_schema_backup() {
        let db = temp_db();
        let old = Db::new(db.path().with_file_name("old.sqlite"));
        let conn = old.connect().unwrap();
        conn.execute_batch(MIGRATIONS[0]).unwrap();
        conn.execute_batch("PRAGMA user_version = 1; INSERT INTO games (title, status) VALUES ('Old', 'backlog');").unwrap();
        drop(conn);
        db.restore_from(old.path(), &db.path().with_file_name("safety.sqlite")).unwrap();
        assert_eq!(db.all().unwrap()[0].title, "Old");
        assert!(db.my_platforms().unwrap().is_empty());
    }

    #[test]
    fn hours_follow_steam_until_typed() {
        let db = temp_db();
        let [blank, typed, skipped, unplayed] = ["Blank", "Typed", "Skipped", "Unplayed"].map(|t| add(&db, t, Status::Playing));
        let mut game = db.get(typed).unwrap().unwrap();
        game.hours = Some(12.5);
        db.update(&game).unwrap();
        let total = |id, minutes| Total { id, appid: id * 10, minutes };
        let totals = [total(blank, 61), total(typed, 3000), total(skipped, 90), total(unplayed, 0)];
        db.import_steam(&[], &totals, &[blank], &[skipped]).unwrap();
        let hours = |id| { let g = db.get(id).unwrap().unwrap(); (g.hours, g.hours_from) };
        assert_eq!(hours(blank), (Some(1.0), HoursFrom::Steam));
        assert_eq!(hours(typed), (Some(12.5), HoursFrom::Typed));
        assert_eq!(hours(skipped), (None, HoursFrom::Typed));
        assert_eq!(hours(unplayed), (None, HoursFrom::Nowhere));

        // A page opened before the next check is saved after it.
        let stale = db.get(blank).unwrap().unwrap();
        let stale_unplayed = db.get(unplayed).unwrap().unwrap();
        assert!(db.save_steam(&[total(blank, 120), total(typed, 3060), total(skipped, 95), total(unplayed, 30)], true).unwrap());
        assert!(!db.save_steam(&[total(blank, 120), total(unplayed, 30)], true).unwrap());
        db.update(&Game { status: Status::Finished, ..stale }).unwrap();
        db.update(&stale_unplayed).unwrap();
        assert_eq!(hours(blank), (Some(2.0), HoursFrom::Steam));
        assert_eq!(hours(unplayed), (Some(0.5), HoursFrom::Steam));
        assert_eq!(hours(typed), (Some(12.5), HoursFrom::Typed));
        assert_eq!(hours(skipped), (None, HoursFrom::Typed));

        // Typed over, then given back.
        let mut game = db.get(blank).unwrap().unwrap();
        (game.hours, game.hours_from) = (Some(40.0), HoursFrom::Typed);
        db.update(&game).unwrap();
        db.save_steam(&[total(blank, 600)], true).unwrap();
        assert_eq!(hours(blank), (Some(40.0), HoursFrom::Typed));
        db.follow_steam(blank).unwrap();
        assert_eq!(hours(blank), (Some(10.0), HoursFrom::Steam));

        // Picked by hand.
        let mut game = db.get(skipped).unwrap().unwrap();
        (game.steam_appid, game.steam_minutes, game.hours_from) = (Some(7), Some(300), HoursFrom::Steam);
        db.update(&game).unwrap();
        assert_eq!(hours(skipped), (Some(5.0), HoursFrom::Steam));
        // That was the wrong one, so another is picked. Checks keep the pick.
        let mut game = db.get(skipped).unwrap().unwrap();
        (game.steam_appid, game.steam_minutes) = (Some(8), Some(600));
        db.update(&game).unwrap();
        assert_eq!(hours(skipped), (Some(10.0), HoursFrom::Steam));

        db.unlink_steam().unwrap();
        assert_eq!(hours(blank), (Some(10.0), HoursFrom::Typed));
        assert_eq!(db.get(skipped).unwrap().unwrap().steam_appid, Some(8));
        assert_eq!(db.get(blank).unwrap().unwrap().steam_minutes, None);
    }

    #[test]
    fn games_come_in_from_steam() {
        let db = temp_db();
        let old = add(&db, "Old", Status::Backlog);
        let wished = add(&db, "Wished", Status::Wishlist);
        let blank = add(&db, "Blank", Status::Playing);
        let import = |title: &str, status, minutes, hours, wished| SteamImport {
            game: NewGame { title: title.into(), owned_on: vec![6], ..Default::default() },
            status,
            appid: 10,
            minutes,
            hours,
            wished,
        };
        let games = [
            import("Most played", Status::Finished, 600, true, None),
            import("Switched off", Status::Finished, 300, false, None),
            import("Wished", Status::Finished, 90, true, Some(wished)),
            import("First up", Status::Backlog, 0, true, None),
            import("Second up", Status::Backlog, 0, true, None),
        ];
        db.import_steam(&games, &[Total { id: blank, appid: 9, minutes: 120 }], &[blank], &[]).unwrap();
        let titles = |list: Vec<Game>| list.into_iter().map(|g| g.title).collect::<Vec<_>>();
        assert_eq!(titles(db.by_status(Status::Backlog).unwrap()), ["Old", "First up", "Second up"]);
        assert_eq!(titles(db.unrated_finished().unwrap())[..2], ["Most played", "Switched off"]);
        let all = db.all().unwrap();
        assert_eq!(all.len(), 7);
        let hours = |title: &str| { let g = all.iter().find(|g| g.title == title).unwrap(); (g.hours, g.hours_from) };
        assert_eq!(hours("Most played"), (Some(10.0), HoursFrom::Steam));
        assert_eq!(hours("Switched off"), (None, HoursFrom::Typed));
        assert_eq!(hours("First up"), (None, HoursFrom::Nowhere));
        assert_eq!(hours("Blank"), (Some(2.0), HoursFrom::Steam));
        let moved = db.get(wished).unwrap().unwrap();
        assert_eq!((moved.status, moved.owned_on, moved.hours, moved.steam_appid), (Status::Finished, vec![6], Some(1.5), Some(10)));
        assert_eq!(db.get(old).unwrap().unwrap().steam_appid, None);

        // Into an app that had nothing yet.
        let empty = temp_db();
        empty.import_steam(&games[..1], &[], &[], &[]).unwrap();
        assert_eq!(empty.all().unwrap()[0].hours, Some(10.0));

        // One bad game and nothing is saved.
        let twice = SteamImport { game: NewGame { igdb_id: Some(5), title: "Twice".into(), ..Default::default() }, ..games[0].clone() };
        assert!(db.import_steam(&[twice.clone(), twice], &[], &[], &[]).is_err());
        assert_eq!(db.all().unwrap().len(), 7);

        // Not filling in yet: totals are kept, hours stay blank.
        let later = add(&db, "Later", Status::Playing);
        db.save_steam(&[Total { id: later, appid: 11, minutes: 60 }], false).unwrap();
        assert_eq!(db.get(later).unwrap().unwrap().hours, None);
        db.save_steam(&[Total { id: later, appid: 11, minutes: 60 }], true).unwrap();
        assert_eq!(db.get(later).unwrap().unwrap().hours, Some(1.0));
    }

    #[test]
    fn saves_end_up_in_the_one_file() {
        let db = temp_db();
        let wal = PathBuf::from(format!("{}-wal", db.path().display()));
        let size = |p: &Path| std::fs::metadata(p).map_or(0, |m| m.len());
        add(&db, "A", Status::Backlog);
        // Saved, but not moved yet: only the -wal file has it.
        assert!(size(&wal) > 0);
        for _ in 0..100 {
            if size(&wal) == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(size(&wal), 0);
        let copy = db.path().with_file_name("copy.sqlite");
        std::fs::copy(db.path(), &copy).unwrap();
        assert_eq!(Db::new(&copy).all().unwrap().len(), 1);
        // Letting go moves the rest right away and leaves nothing beside it.
        add(&db, "B", Status::Backlog);
        db.release();
        assert!(!wal.exists());
        assert_eq!(db.all().unwrap().len(), 2);
    }

    #[test]
    fn every_list_keeps_the_order_you_drag() {
        let db = temp_db();
        let ids: Vec<i64> = ["A", "B", "C"].iter().map(|t| add(&db, t, Status::Wishlist)).collect();
        let order = |status| db.by_status(status).unwrap().iter().map(|g| g.id).collect::<Vec<_>>();
        assert_eq!(order(Status::Wishlist), [ids[2], ids[1], ids[0]]);
        db.place_in_status(ids[0], Status::Wishlist, Some(ids[2])).unwrap();
        assert_eq!(order(Status::Wishlist), [ids[0], ids[2], ids[1]]);
        // Editing one doesn't move it, and a new one goes in front.
        db.update(&db.get(ids[1]).unwrap().unwrap()).unwrap();
        let new = add(&db, "D", Status::Wishlist);
        assert_eq!(order(Status::Wishlist), [new, ids[0], ids[2], ids[1]]);
        // A place on one list means nothing on the next.
        db.set_status(ids[0], Status::Backlog).unwrap();
        db.set_status(ids[2], Status::Paused).unwrap();
        assert_eq!(db.get(ids[2]).unwrap().unwrap().backlog_pos, None);
        db.place_in_status(ids[1], Status::Backlog, Some(ids[0])).unwrap();
        assert_eq!(order(Status::Backlog), [ids[1], ids[0]]);
    }

    #[test]
    fn unrated_games_keep_the_order_you_drag() {
        let db = temp_db();
        let ids: Vec<i64> = ["A", "B", "C"].iter().map(|t| add(&db, t, Status::Finished)).collect();
        let order = || db.unrated_finished().unwrap().iter().map(|g| g.id).collect::<Vec<_>>();
        assert_eq!(order(), [ids[2], ids[1], ids[0]]);
        db.place_in_score(ids[0], None, Some(ids[1])).unwrap();
        assert_eq!(order(), [ids[2], ids[0], ids[1]]);
        // A scored game dragged down lands where it was dropped.
        db.place_in_score(ids[2], Some(8), None).unwrap();
        db.place_in_score(ids[2], None, Some(ids[1])).unwrap();
        assert_eq!(order(), [ids[0], ids[2], ids[1]]);
    }

    #[test]
    fn backlog_appends_and_reorders() {
        let db = temp_db();
        let a = add(&db, "A", Status::Backlog);
        let b = add(&db, "B", Status::Backlog);
        let c = add(&db, "C", Status::Backlog);
        let titles = |db: &Db| {
            db.by_status(Status::Backlog)
                .unwrap()
                .into_iter()
                .map(|g| g.title)
                .collect::<Vec<_>>()
        };
        assert_eq!(titles(&db), ["A", "B", "C"]);
        db.reorder(SortColumn::Backlog, &[c, a, b]).unwrap();
        assert_eq!(titles(&db), ["C", "A", "B"]);
    }

    #[test]
    fn rating_change_moves_to_bottom_of_new_score() {
        let db = temp_db();
        let a = add(&db, "A", Status::Finished);
        let b = add(&db, "B", Status::Finished);
        for id in [a, b] {
            let mut g = db.get(id).unwrap().unwrap();
            g.rating = Some(8);
            db.update(&g).unwrap();
        }
        let ranked: Vec<_> = db.ranked().unwrap().into_iter().map(|g| g.title).collect();
        assert_eq!(ranked, ["A", "B"]);
        db.reorder(SortColumn::RankInScore, &[b, a]).unwrap();
        let ranked: Vec<_> = db.ranked().unwrap().into_iter().map(|g| g.title).collect();
        assert_eq!(ranked, ["B", "A"]);
    }

    #[test]
    fn place_in_score_inserts_before_target() {
        let db = temp_db();
        let a = add(&db, "A", Status::Finished);
        let b = add(&db, "B", Status::Finished);
        let c = add(&db, "C", Status::Playing);
        db.place_in_score(a, Some(8), None).unwrap();
        db.place_in_score(b, Some(8), None).unwrap();
        db.place_in_score(c, Some(8), Some(b)).unwrap();
        let ranked: Vec<_> = db.ranked().unwrap().into_iter().map(|g| g.title).collect();
        assert_eq!(ranked, ["A", "C", "B"]);
        assert_eq!(db.get(c).unwrap().unwrap().status, Status::Finished);
        db.nudge_rank(b, -1).unwrap();
        let ranked: Vec<_> = db.ranked().unwrap().into_iter().map(|g| g.title).collect();
        assert_eq!(ranked, ["A", "B", "C"]);
        db.place_in_score(a, None, None).unwrap();
        assert_eq!(db.unrated_finished().unwrap().len(), 1);
    }

    #[test]
    fn platforms_save_and_load() {
        let db = temp_db();
        let list = vec![MyPlatform { igdb_id: 130, name: "Nintendo Switch".into(), abbreviation: "NS".into(), used_to_own: false }];
        db.save_my_platforms(&list).unwrap();
        assert_eq!(db.my_platforms().unwrap(), list);
        let game = NewGame { title: "X".into(), owned_on: vec![130, 6], ..Default::default() };
        let id = db.insert(&game, Status::Backlog).unwrap();
        assert_eq!(db.get(id).unwrap().unwrap().owned_on, [130, 6]);
    }

    #[test]
    fn restore_replaces_database() {
        let db = temp_db();
        add(&db, "A", Status::Playing);
        let backup = db.path().with_file_name("b.sqlite");
        db.backup_to(&backup).unwrap();
        add(&db, "B", Status::Playing);
        db.restore_from(&backup, &db.path().with_file_name("safety.sqlite")).unwrap();
        assert_eq!(db.all().unwrap().len(), 1);
    }

    #[test]
    fn duplicate_igdb_id_is_rejected() {
        let db = temp_db();
        let game = NewGame {
            igdb_id: Some(42),
            title: "X".into(),
            ..Default::default()
        };
        db.insert(&game, Status::Backlog).unwrap();
        assert!(db.insert(&game, Status::Wishlist).is_err());
    }

    #[test]
    fn backup_creates_a_copy() {
        let db = temp_db();
        add(&db, "A", Status::Playing);
        let target = db.path().with_file_name("backup.sqlite");
        db.backup_to(&target).unwrap();
        assert_eq!(Db::new(&target).all().unwrap().len(), 1);
    }
}
