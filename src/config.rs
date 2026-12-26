//! App settings, stored as JSON in the OS config folder (never in the repo).
//!
//! Linux:   ~/.config/gametracker/config.json
//! macOS:   ~/Library/Application Support/GameTracker/config.json
//! Windows: %APPDATA%\GameTracker\config\config.json

use std::path::PathBuf;

use directories::{ProjectDirs, UserDirs};
use serde::{Deserialize, Serialize};

pub const DB_FILE_NAME: &str = "games.sqlite";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RatingDisplay {
    /// Show the stored value as-is: 7/10.
    #[default]
    OutOfTen,
    /// Show half the stored value as stars: 7 -> 3.5 stars.
    Stars,
    /// Show a named rank for each score: 7 -> Prized.
    Ranks,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Folder that holds the database, backups and exports.
    pub data_folder: Option<PathBuf>,
    /// Twitch developer app credentials, used for IGDB.
    pub igdb_client_id: String,
    pub igdb_client_secret: String,
    /// The optional Steam link: the user's own Web API key and account.
    pub steam_key: String,
    pub steam_id: String,
    pub steam_name: String,
    /// Linked, but the hours to fill in were never confirmed. Until then a
    /// check doesn't fill in any.
    pub steam_hours_later: bool,
    pub rating_display: RatingDisplay,
    /// Ranks are written here, not in `rating_display`: versions before 0.6
    /// drop the whole file, keys and all, over a word they don't know.
    /// Swords had this place in 0.6 and 0.7, so whoever picked them gets ranks.
    #[serde(rename = "swords")]
    ranks: bool,
    /// Set once the first-launch guide was finished or skipped. Before 0.8 it
    /// only asked about platforms.
    pub platforms_asked: bool,
    /// The Hours switch. Stored inverted so that a config written before the
    /// switch existed loads with hours shown.
    pub hide_hours: bool,
    /// Light strip round the cabinet in the share picture. Off until turned on.
    pub share_light_strip: bool,
    /// Title on the share picture. Empty means "My rankings".
    pub share_title: String,
    /// Turns off motion. Stored inverted, like the Hours switch.
    pub no_animations: bool,
    /// Offers versions that are still being tried out (src/update.rs).
    pub test_versions: bool,
    /// The version of the app that last saved this. Empty before 0.9.0.
    pub saved_by: String,
}

impl Config {
    fn config_file() -> Option<PathBuf> {
        ProjectDirs::from("", "", "GameTracker").map(|dirs| dirs.config_dir().join("config.json"))
    }

    /// Loads the config, falling back to defaults if it is missing or unreadable.
    pub fn load() -> Self {
        Self::config_file()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| Self::from_json(&text))
            .unwrap_or_default()
    }

    fn from_json(text: &str) -> Option<Self> {
        let mut config: Config = serde_json::from_str(text).ok()?;
        if config.ranks {
            config.rating_display = RatingDisplay::Ranks;
        }
        Some(config)
    }

    fn to_json(&self) -> Result<String, String> {
        let mut config = self.clone();
        config.saved_by = crate::update::VERSION.to_string();
        config.ranks = config.rating_display == RatingDisplay::Ranks;
        if config.ranks {
            config.rating_display = RatingDisplay::OutOfTen;
        }
        serde_json::to_string_pretty(&config).map_err(|e| e.to_string())
    }

    pub fn save(&self) -> Result<(), String> {
        let failed = |e: std::io::Error| format!("Could not save settings: {e}");
        let path = Self::config_file().ok_or("Could not find a config folder on this system")?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(failed)?;
        }
        std::fs::write(path, self.to_json()?).map_err(failed)
    }

    /// The chosen data folder, or Documents/GameTracker if none was chosen yet.
    pub fn data_folder(&self) -> PathBuf {
        if let Some(folder) = &self.data_folder {
            return folder.clone();
        }
        let base = UserDirs::new()
            .and_then(|dirs| dirs.document_dir().map(|d| d.to_path_buf()))
            .or_else(|| UserDirs::new().map(|dirs| dirs.home_dir().to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("GameTracker")
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_folder().join(DB_FILE_NAME)
    }

    pub fn backups_folder(&self) -> PathBuf {
        self.data_folder().join("backups")
    }

    pub fn has_steam(&self) -> bool {
        !self.steam_key.is_empty() && !self.steam_id.is_empty()
    }

    pub fn has_igdb_credentials(&self) -> bool {
        !self.igdb_client_id.trim().is_empty() && !self.igdb_client_secret.trim().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swords_turn_into_ranks() {
        let config = Config::from_json(r#"{"steam_id": "7", "rating_display": "OutOfTen", "swords": true}"#).unwrap();
        assert_eq!((config.rating_display, config.steam_id.as_str()), (RatingDisplay::Ranks, "7"));
    }

    #[test]
    fn older_versions_can_read_a_config_with_ranks() {
        let mut config = Config { rating_display: RatingDisplay::Ranks, steam_id: "7".into(), ..Default::default() };
        let text = config.to_json().unwrap();
        assert!(text.contains(r#""rating_display": "OutOfTen""#) && !text.contains("Ranks"));
        let back = Config::from_json(&text).unwrap();
        assert_eq!((back.rating_display, back.steam_id.as_str()), (RatingDisplay::Ranks, "7"));
        // And picking stars afterwards sticks.
        config = back;
        config.rating_display = RatingDisplay::Stars;
        assert_eq!(Config::from_json(&config.to_json().unwrap()).unwrap().rating_display, RatingDisplay::Stars);
    }
}
