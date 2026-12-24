//! Backups and exports. Files are written next to the database:
//!   <data folder>/backups/games-2026-12-21_154700.sqlite
//!   <data folder>/exports/games-2026-12-21_154700.csv / .json

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::db::{Db, Game};

fn timestamp() -> String {
    chrono::Local::now().format("%Y-%m-%d_%H%M%S").to_string()
}

fn output_path(data_folder: &Path, subfolder: &str, extension: &str) -> Result<PathBuf, String> {
    let dir = data_folder.join(subfolder);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = timestamp();
    let mut path = dir.join(format!("games-{stamp}.{extension}"));
    // Two saves in the same second (say, two quick clicks on Back up) get -2, -3, ...
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("games-{stamp}-{n}.{extension}"));
        n += 1;
    }
    Ok(path)
}

/// Writes a dated copy of the database to the backups folder.
pub fn backup(db: &Db, data_folder: &Path) -> Result<PathBuf, String> {
    let path = output_path(data_folder, "backups", "sqlite")?;
    db.backup_to(&path)?;
    Ok(path)
}

pub fn export_json(db: &Db, data_folder: &Path) -> Result<PathBuf, String> {
    let games = db.all()?;
    let path = output_path(data_folder, "exports", "json")?;
    let text = serde_json::to_string_pretty(&games).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path)
}

/// A flat row for spreadsheets: hours instead of seconds, plain text values.
#[derive(Serialize)]
struct CsvRow<'a> {
    title: &'a str,
    status: &'a str,
    owned_on: String,
    rating_1_to_10: Option<i64>,
    rank_within_rating: Option<i64>,
    hours: Option<f64>,
    hours_category: &'a str,
    completed_100: bool,
    start_date: &'a str,
    end_date: &'a str,
    is_dlc: bool,
    release_year: Option<i32>,
    igdb_id: Option<i64>,
    typical_hours_rushed: Option<f64>,
    typical_hours_normal: Option<f64>,
    typical_hours_completionist: Option<f64>,
    typical_hours_reports: Option<i64>,
    my_estimate_hours: Option<f64>,
    thoughts: &'a str,
}

fn hours(seconds: Option<i64>) -> Option<f64> {
    seconds.map(|s| (s as f64 / 3600.0 * 10.0).round() / 10.0)
}

pub fn export_csv(db: &Db, data_folder: &Path) -> Result<PathBuf, String> {
    let games: Vec<Game> = db.all()?;
    let mine = db.my_platforms()?;
    let platform_name = |id: i64| {
        mine.iter()
            .find(|p| p.igdb_id == id)
            .map(|p| p.name.clone())
            .or_else(|| crate::platforms::builtin_by_id(id).map(|b| b.name.to_string()))
            .unwrap_or_else(|| format!("IGDB platform {id}"))
    };
    let path = output_path(data_folder, "exports", "csv")?;
    let mut file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    // A byte-order mark makes Excel read the file as UTF-8 (accents, ½, ★).
    std::io::Write::write_all(&mut file, b"\xEF\xBB\xBF").map_err(|e| e.to_string())?;
    let mut writer = csv::Writer::from_writer(file);
    for g in &games {
        writer
            .serialize(CsvRow {
                title: &g.title,
                status: g.status.as_str(),
                owned_on: g.owned_on.iter().map(|id| platform_name(*id)).collect::<Vec<_>>().join(", "),
                rating_1_to_10: g.rating,
                rank_within_rating: g.rank_in_score.map(|r| r + 1),
                hours: g.hours,
                hours_category: g.hours_category.map_or("", |c| c.label()),
                completed_100: g.completed_100,
                start_date: g.start_date.as_deref().unwrap_or(""),
                end_date: g.end_date.as_deref().unwrap_or(""),
                is_dlc: g.is_dlc,
                release_year: g.release_year,
                igdb_id: g.igdb_id,
                typical_hours_rushed: hours(g.ttb_hastily),
                typical_hours_normal: hours(g.ttb_normally),
                typical_hours_completionist: hours(g.ttb_completely),
                typical_hours_reports: g.ttb_count,
                my_estimate_hours: g.my_estimate,
                thoughts: &g.thoughts,
            })
            .map_err(|e| e.to_string())?;
    }
    writer.flush().map_err(|e| e.to_string())?;
    Ok(path)
}
