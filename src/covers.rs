//! Cover art. Each cover is downloaded from IGDB once and kept in the data
//! folder's `covers` folder, which the share image, the box colors and the
//! screen all read from. Files are named after the last part of the URL.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::StreamExt;

use crate::cover_color;
use crate::db::Db;

/// Where covers are kept.
pub fn cache_dir(data_folder: &Path) -> PathBuf {
    data_folder.join("covers")
}

/// The file a cover is cached as.
pub fn cache_file(url: &str, cache: &Path) -> Option<PathBuf> {
    let name = url.rsplit('/').next()?;
    let safe = !name.is_empty() && !name.starts_with('.') && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    safe.then(|| cache.join(name))
}

pub fn client() -> reqwest::Client {
    static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .unwrap_or_default()
    });
    CLIENT.clone()
}

/// A cover's bytes, from the cache or downloaded into it.
pub async fn fetch(url: &str, cache: &Path) -> Option<Vec<u8>> {
    let file = cache_file(url, cache)?;
    if let Ok(bytes) = std::fs::read(&file) {
        return Some(bytes);
    }
    let bytes = client().get(url).send().await.ok()?.error_for_status().ok()?.bytes().await.ok()?;
    let _ = std::fs::create_dir_all(cache);
    let _ = std::fs::write(&file, &bytes);
    Some(bytes.to_vec())
}

/// IGDB's t_cover_big is 264px wide, but boxes show up to about 360px, so the
/// screen asks for the double-size copy (kept in covers/2x) and falls back to
/// the normal one when that can't be had.
pub async fn fetch_for_screen(url: &str, cache: &Path) -> Option<Vec<u8>> {
    // Remembers covers IGDB has no larger copy of, so they aren't asked for again.
    static NO_2X: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);
    if url.contains("/t_cover_big/") && !NO_2X.lock().is_ok_and(|s| s.contains(url)) {
        let big = url.replace("/t_cover_big/", "/t_cover_big_2x/");
        if let Some(bytes) = fetch(&big, &cache.join("2x")).await {
            return Some(bytes);
        }
        // For the rest of this session, use the normal copy for this one.
        let normal = fetch(url, cache).await;
        if normal.is_some()
            && let Ok(mut set) = NO_2X.lock()
        {
            set.insert(url.to_string());
        }
        return normal;
    }
    fetch(url, cache).await
}

/// Name of the app's own cover route, served by `serve` in the UI.
pub const ROUTE: &str = "gtcover";

/// What an `<img src>` should point at for a cover URL: the normal size,
/// which is plenty for boxes on a shelf and quick to decode.
pub fn screen_src(url: &str) -> String {
    format!("/{ROUTE}/{}", URL_SAFE_NO_PAD.encode(url))
}

/// The same cover at twice the size where IGDB has one, for the big box on
/// a game's page.
pub fn screen_src_big(url: &str) -> String {
    format!("/{ROUTE}/big/{}", URL_SAFE_NO_PAD.encode(url))
}

/// The cover URL behind a `screen_src` or `screen_src_big` path, and whether
/// the big copy was asked for. Only IGDB images are fetched.
pub fn url_from_src(path: &str) -> Option<(String, bool)> {
    let rest = path.trim_start_matches('/').strip_prefix(ROUTE)?.trim_start_matches('/');
    let (encoded, big) = match rest.strip_prefix("big/") {
        Some(encoded) => (encoded, true),
        None => (rest, false),
    };
    let url = String::from_utf8(URL_SAFE_NO_PAD.decode(encoded).ok()?).ok()?;
    url.starts_with("https://images.igdb.com/").then_some((url, big))
}

/// The colors a cached cover offers (best first), for the Edit form. Empty
/// when the cover isn't downloaded yet.
pub fn color_choices(url: &str, cache: &Path) -> Vec<String> {
    cache_file(url, cache)
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|bytes| image::load_from_memory(&bytes).ok())
        .map(|img| cover_color::candidates(&img))
        .unwrap_or_default()
}

/// The color for a cover, downloading it if needed.
pub async fn color(url: &str, cache: &Path) -> Option<String> {
    let bytes = fetch(url, cache).await?;
    // Off the window's thread, so it never freezes meanwhile.
    let color = tokio::task::spawn_blocking(move || {
        let img = image::load_from_memory(&bytes).ok()?;
        Some(cover_color::candidates(&img).swap_remove(0))
    });
    color.await.ok()?
}

/// Finds a color for every game that has a cover and no color yet. Covers that
/// can't be loaded are skipped and tried again next time. Returns how many
/// games got a color.
pub async fn fill_colors(db: Db, cache: PathBuf) -> usize {
    let Ok(missing) = db.missing_colors() else { return 0 };
    let jobs = missing.into_iter().map(|(id, url)| {
        let cache = cache.clone();
        async move { Some((id, color(&url, &cache).await?)) }
    });
    // A few at a time: an import can bring in hundreds of covers.
    let found: Vec<Option<(i64, String)>> = futures_util::stream::iter(jobs).buffer_unordered(8).collect().await;
    let found: Vec<(i64, String)> = found.into_iter().flatten().collect();
    let count = found.len();
    let saved = count > 0 && tokio::task::spawn_blocking(move || db.set_cover_colors(&found).is_ok()).await.unwrap_or(false);
    if saved { count } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_src_round_trips_igdb_urls_only() {
        let url = "https://images.igdb.com/igdb/image/upload/t_cover_big/co8d9t.jpg";
        assert_eq!(url_from_src(&screen_src(url)), Some((url.to_string(), false)));
        assert_eq!(url_from_src(&screen_src_big(url)), Some((url.to_string(), true)));
        assert_eq!(url_from_src(&screen_src("https://example.com/x.jpg")), None);
        assert_eq!(url_from_src("/gtcover/!!"), None);
    }

    #[test]
    fn cache_names_stay_inside_the_folder() {
        let dir = Path::new("/c");
        assert_eq!(cache_file("https://x/t/co1.jpg", dir), Some(dir.join("co1.jpg")));
        assert_eq!(cache_file("https://x/..", dir), None);
        assert_eq!(cache_file("https://x/", dir), None);
    }
}
