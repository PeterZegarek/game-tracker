//! Gaming platforms: a built-in list of common ones, compatibility rules, and
//! helpers for deciding where a game can be played.
//!
//! Platform ids are IGDB's, so they line up with each game's catalog data.
//! The full IGDB list can be fetched into the database (Settings › Test
//! connection) and is used for "add another platform" and to correct a
//! built-in id if IGDB ever differs from the table below.

use crate::db::MyPlatform;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Builtin {
    pub igdb_id: i64,
    pub name: &'static str,
    pub abbreviation: &'static str,
    pub note: &'static str,
}

/// Shown first in the picker. Ids are IGDB platform ids.
pub const COMMON: &[Builtin] = &[
    Builtin { igdb_id: 6, name: "PC (Microsoft Windows)", abbreviation: "PC", note: "Steam and other PC stores" },
    Builtin { igdb_id: 508, name: "Nintendo Switch 2", abbreviation: "NS2", note: "Also plays most Switch games" },
    Builtin { igdb_id: 130, name: "Nintendo Switch", abbreviation: "NS", note: "Original, Lite and OLED" },
    Builtin { igdb_id: 167, name: "PlayStation 5", abbreviation: "PS5", note: "Plays most PS4 games" },
    Builtin { igdb_id: 48, name: "PlayStation 4", abbreviation: "PS4", note: "" },
    Builtin { igdb_id: 169, name: "Xbox Series X|S", abbreviation: "XSX", note: "Plays most Xbox One games" },
    Builtin { igdb_id: 49, name: "Xbox One", abbreviation: "XB1", note: "" },
    Builtin { igdb_id: 14, name: "Mac", abbreviation: "Mac", note: "" },
    Builtin { igdb_id: 39, name: "iOS", abbreviation: "iOS", note: "iPhone and iPad" },
    Builtin { igdb_id: 34, name: "Android", abbreviation: "Android", note: "" },
    Builtin { igdb_id: 41, name: "Wii U", abbreviation: "Wii U", note: "" },
    Builtin { igdb_id: 37, name: "Nintendo 3DS", abbreviation: "3DS", note: "" },
];

/// Newer hardware that runs an older platform's games. IGDB doesn't record
/// this, so it lives here. Matched by name so a changed id still works.
const PLAYS_ALSO: &[(&str, &str)] = &[
    ("Nintendo Switch 2", "Nintendo Switch"),
    ("PlayStation 5", "PlayStation 4"),
    ("Xbox Series X|S", "Xbox One"),
];

/// Colors for platform tags, assigned in the order platforms were picked.
const TAG_COLORS: &[&str] = &["#7C9CFF", "#F28B6A", "#E77A7A", "#6FC3A8", "#C79BF2", "#E7C56E", "#8FB8D8"];
const RETIRED_COLOR: &str = "#9298A8";

pub fn tag_color(index: usize, platform: &MyPlatform) -> &'static str {
    if platform.used_to_own {
        RETIRED_COLOR
    } else {
        TAG_COLORS[index % TAG_COLORS.len()]
    }
}

/// The color of a platform's badge: its own for the common ones.
pub fn badge_color(platform: &MyPlatform) -> &'static str {
    match platform.igdb_id {
        6 => "#6c8cff",
        508 => "#ff6d5a",
        130 => "#e4414b",
        167 => "#3f7be8",
        48 => "#2f5fc0",
        169 => "#3f9a4b",
        49 => "#4f8f57",
        14 => "#9a9fb2",
        39 => "#8d93a8",
        34 => "#5fae62",
        41 => "#35a8c9",
        37 => "#2fa7b5",
        _ => crate::cover_color::NEUTRAL,
    }
}

/// The older platform this one also plays, if any (by name).
pub fn also_plays(name: &str) -> Option<&'static str> {
    PLAYS_ALSO.iter().find(|(newer, _)| *newer == name).map(|(_, older)| *older)
}

/// Every platform id whose games `platform` can run: itself, plus an older
/// platform it is backward compatible with. `id_for_name` resolves names.
pub fn playable_ids(platform: &MyPlatform, id_for_name: impl Fn(&str) -> Option<i64>) -> Vec<i64> {
    let mut ids = vec![platform.igdb_id];
    if let Some(id) = also_plays(&platform.name).and_then(id_for_name) {
        ids.push(id);
    }
    ids
}

pub fn builtin_id_for_name(name: &str) -> Option<i64> {
    COMMON.iter().find(|b| b.name == name).map(|b| b.igdb_id)
}

pub fn builtin_by_id(id: i64) -> Option<&'static Builtin> {
    COMMON.iter().find(|b| b.igdb_id == id)
}

/// The name people use day to day: "PC", "Switch 2", "PlayStation 5".
pub fn everyday_name(platform: &MyPlatform) -> String {
    let name = match platform.igdb_id {
        6 => "PC",
        508 => "Switch 2",
        130 => "Switch",
        39 => "iPhone and iPad",
        167 => "PlayStation 5",
        48 => "PlayStation 4",
        169 => "Xbox Series X|S",
        49 => "Xbox One",
        14 => "Mac",
        34 => "Android",
        41 => "Wii U",
        37 => "Nintendo 3DS",
        _ => "",
    };
    if !name.is_empty() {
        return name.to_string();
    }
    let name = platform.name.trim();
    if name.is_empty() { platform.abbreviation.clone() } else { name.to_string() }
}

/// "130,6" -> [130, 6]
pub fn parse_ids(text: &str) -> Vec<i64> {
    text.split(',').filter_map(|s| s.trim().parse().ok()).collect()
}

pub fn join_ids(ids: &[i64]) -> String {
    ids.iter().map(|id| id.to_string()).collect::<Vec<_>>().join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mine(id: i64, name: &str) -> MyPlatform {
        MyPlatform { igdb_id: id, name: name.into(), abbreviation: String::new(), used_to_own: false }
    }

    #[test]
    fn switch_2_plays_switch_games() {
        let ids = playable_ids(&mine(508, "Nintendo Switch 2"), builtin_id_for_name);
        assert_eq!(ids, [508, 130]);
        assert_eq!(playable_ids(&mine(130, "Nintendo Switch"), builtin_id_for_name), [130]);
    }

    #[test]
    fn ids_round_trip() {
        assert_eq!(parse_ids(&join_ids(&[130, 6])), [130, 6]);
        assert!(parse_ids("").is_empty());
    }
}
