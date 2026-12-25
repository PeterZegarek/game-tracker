//! "Report an issue": opens GitHub's form for a new issue with the versions
//! filled in, and the error if there was one. The app itself sends nothing.

use directories::UserDirs;

use crate::config::Config;

/// Where issues go: next to the releases.
fn address() -> String {
    crate::update::RELEASES.replace("/releases", "/issues/new")
}

/// Windows cuts web addresses off at about 2,000 characters. These are for the
/// error and the title once encoded, where one letter can take up nine.
const MAX_ERROR: usize = 1100;
const MAX_TITLE: usize = 300;

/// The address of a filled in form. Asks Windows for its version, so it's a
/// little slow.
pub fn issue_url(config: &Config, error: Option<&str>) -> String {
    let error = error.map(|e| without_private(e, config));
    form(error.as_deref(), &format!("Game Tracker {}, {}", crate::update::VERSION, system()))
}

fn form(error: Option<&str>, versions: &str) -> String {
    let body = match error {
        Some(error) => format!("The app said: {}\n\nWhat were you doing when it happened?\n\n\n\n{versions}", shortened(error, MAX_ERROR)),
        None => format!("What happened, or what would you like to see?\n\n\n\n{versions}"),
    };
    let mut url = format!("{}?body={}", address(), encoded(&body));
    if let Some(error) = error {
        // Up to the details, such as "Could not save settings".
        let title = error.split(": ").next().unwrap_or(error);
        url.push_str(&format!("&title={}", encoded(&shortened(title, MAX_TITLE))));
    }
    url
}

/// Errors can name folders, which can hold the user's name, and issues are
/// public. Keys never belong in an error, so this is a second lock on them.
fn without_private(error: &str, config: &Config) -> String {
    let home = UserDirs::new().map(|dirs| dirs.home_dir().display().to_string());
    let folder = config.data_folder.as_ref().map(|f| f.display().to_string());
    let private = [
        (folder.as_deref(), "[data folder]"),
        (home.as_deref(), "[home]"),
        (Some(config.igdb_client_id.as_str()), "[key]"),
        (Some(config.igdb_client_secret.as_str()), "[key]"),
        (Some(config.steam_key.as_str()), "[key]"),
        (Some(config.steam_id.as_str()), "[account]"),
    ];
    let mut text = error.to_string();
    for (secret, instead) in private {
        // Anything shorter is a leftover, and would blank out normal words.
        if let Some(secret) = secret.filter(|s| s.len() > 3) {
            text = text.replace(secret, instead);
        }
    }
    text
}

fn shortened(text: &str, max: usize) -> String {
    let mut length = 0;
    let fits = |c: &char| {
        length += encoded(c.encode_utf8(&mut [0; 4])).len();
        length <= max
    };
    let short: String = text.chars().take_while(fits).collect();
    if short.len() < text.len() { short + "…" } else { short }
}

fn encoded(text: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.');
    text.bytes().map(|b| if plain(b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Such as "Windows 11 (26100)".
#[cfg(windows)]
fn system() -> String {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let answer = std::process::Command::new("cmd").args(["/C", "ver"]).creation_flags(CREATE_NO_WINDOW).output();
    answer.ok().and_then(|o| windows_name(&String::from_utf8_lossy(&o.stdout))).unwrap_or_else(|| "Windows".to_string())
}

#[cfg(not(windows))]
fn system() -> String {
    std::env::consts::OS.to_string()
}

/// Reads "Microsoft Windows [Version 10.0.26100.2605]". Windows 11 still calls
/// itself 10, so the build number has to tell. The words around the numbers
/// are in the user's language.
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_name(answer: &str) -> Option<String> {
    let mut parts = answer.split(|c: char| !c.is_ascii_digit() && c != '.').find(|s| s.starts_with("10.0."))?.split('.').skip(2);
    let build: u32 = parts.next()?.parse().ok()?;
    Some(format!("Windows {} ({build})", if build >= 22000 { 11 } else { 10 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_form_is_filled_in() {
        let url = form(Some("Could not save settings: Access is denied. (os error 5)"), "Game Tracker 1.0.0, Windows 11 (26100)");
        assert!(url.starts_with("https://github.com/PeterZegarek/game-tracker/issues/new?body=The%20app%20said%3A%20Could"));
        assert!(url.ends_with("&title=Could%20not%20save%20settings"));
        assert!(url.contains("Game%20Tracker%201.0.0%2C%20Windows%2011%20%2826100%29"));
        assert!(!form(None, "x").contains("title="));
        assert!(form(Some(&"ошибка ".repeat(900)), "Game Tracker 1.0.0, Windows 11 (26100)").len() < 2000);
        assert_eq!(shortened("abc", 3), "abc");
        assert_eq!(encoded("é&\n"), "%C3%A9%26%0A");
    }

    #[test]
    fn private_things_stay_out() {
        let home = UserDirs::new().unwrap().home_dir().display().to_string();
        let mut config = Config::default();
        config.data_folder = Some("/games/Sam".into());
        config.igdb_client_secret = "s3cret".into();
        config.steam_key = "x".into();
        let text = without_private(&format!("No room in /games/Sam/covers or {home}/x, s3cret"), &config);
        assert_eq!(text, "No room in [data folder]/covers or [home]/x, [key]");
    }

    #[cfg(windows)]
    #[test]
    fn windows_says_its_version() {
        assert!(system().starts_with("Windows 1") && system().ends_with(')'), "{}", system());
    }

    #[test]
    fn windows_versions_are_named() {
        assert_eq!(windows_name("\r\nMicrosoft Windows [Version 10.0.26100.2605]\r\n").as_deref(), Some("Windows 11 (26100)"));
        assert_eq!(windows_name("Microsoft Windows [versão 10.0.19045.1]").as_deref(), Some("Windows 10 (19045)"));
        assert_eq!(windows_name("?"), None);
    }
}
