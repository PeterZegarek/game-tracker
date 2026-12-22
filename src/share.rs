//! The shareable rankings image: every rated game grouped by score, in rank
//! order, with cover art, "#N" ranks and 100% / DLC badges.
//!
//! Drawn in Rust (not screenshotted from the page) so it looks the same
//! everywhere and can go straight to the clipboard or a PNG file.

use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

use crate::config::RatingDisplay;
use crate::db::Game;

/// Everything is laid out in logical pixels and drawn at this scale, so the
/// image stays sharp on high-DPI screens and when zoomed in.
const SCALE: f32 = 2.0;

const WIDTH: f32 = 1200.0;
const PAD: f32 = 40.0;
const ROW_PAD: f32 = 12.0;
const ROW_GAP: f32 = 12.0;
const LABEL_W: f32 = 92.0;
const COVER_W: f32 = 112.0;
const COVER_H: f32 = 158.0;
const COVER_GAP: f32 = 10.0;
/// Title line under each cover that has art.
const CAPTION_H: f32 = 22.0;
const CELL_H: f32 = COVER_H + CAPTION_H;

const BG: [u8; 3] = [0x12, 0x13, 0x18];
const PANEL: [u8; 3] = [0x1B, 0x1E, 0x27];
const TILE: [u8; 3] = [0x3E, 0x45, 0x60];
const WHITE: [u8; 3] = [0xF2, 0xF3, 0xF6];
const MUTED: [u8; 3] = [0x9A, 0x9F, 0xAE];
const INK: [u8; 3] = [0x12, 0x13, 0x18];
const GOLD: [u8; 3] = [0xF2, 0xB5, 0x4A];
const CHIP: [u8; 3] = [0x0E, 0x0F, 0x13];
const LIGHT: [u8; 3] = [0xE4, 0xE6, 0xEC];

struct Fonts {
    main: FontRef<'static>,
    /// For characters Inter lacks, such as ★.
    fallback: FontRef<'static>,
}

impl Fonts {
    fn load() -> Fonts {
        Fonts {
            main: FontRef::try_from_slice(include_bytes!("../assets/fonts/Inter-Bold.otf")).expect("bundled font"),
            fallback: FontRef::try_from_slice(include_bytes!("../assets/fonts/DejaVuSans-Bold.ttf"))
                .expect("bundled font"),
        }
    }

    fn for_char(&self, c: char) -> &FontRef<'static> {
        if self.main.glyph_id(c).0 == 0 { &self.fallback } else { &self.main }
    }
}

/// Where downloaded covers are kept so later images are instant.
pub fn cover_cache_dir(data_folder: &Path) -> PathBuf {
    data_folder.join("covers")
}

/// Loads each game's cover from the cache, downloading any that are missing.
/// Games whose cover can't be fetched are drawn as a title tile instead.
pub async fn load_covers(games: &[Game], cache: &Path) -> HashMap<i64, RgbaImage> {
    let _ = std::fs::create_dir_all(cache);
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .ok();
    let jobs = games.iter().filter_map(|g| {
        let url = g.cover_url.clone()?;
        let file = cache.join(url.rsplit('/').next()?);
        let client = client.clone();
        let id = g.id;
        Some(async move {
            let bytes = match std::fs::read(&file) {
                Ok(bytes) => bytes,
                Err(_) => {
                    let bytes = client?.get(&url).send().await.ok()?.error_for_status().ok()?.bytes().await.ok()?;
                    let _ = std::fs::write(&file, &bytes);
                    bytes.to_vec()
                }
            };
            let cover = image::load_from_memory(&bytes).ok()?;
            Some((id, cover))
        })
    });
    let loaded = futures_util::future::join_all(jobs).await;
    let (w, h) = (px(COVER_W), px(COVER_H));
    loaded
        .into_iter()
        .flatten()
        .map(|(id, cover)| (id, cover.resize_to_fill(w, h, FilterType::Lanczos3).to_rgba8()))
        .collect()
}

/// Draws the rankings. `ranked` must be best first (as `Db::ranked` returns).
pub fn render(ranked: &[Game], covers: &HashMap<i64, RgbaImage>, display: RatingDisplay, date: &str) -> RgbaImage {
    let fonts = Fonts::load();
    let per_line = ((WIDTH - 2.0 * PAD - LABEL_W - 3.0 * ROW_PAD + COVER_GAP) / (COVER_W + COVER_GAP)).floor() as usize;

    // Scores that have games, with each game's overall rank.
    let numbered: Vec<(usize, &Game)> = ranked.iter().enumerate().map(|(i, g)| (i + 1, g)).collect();
    let rows: Vec<(i64, Vec<(usize, &Game)>)> = (1..=10)
        .rev()
        .filter_map(|score| {
            let games: Vec<_> = numbered.iter().filter(|(_, g)| g.rating == Some(score)).copied().collect();
            (!games.is_empty()).then_some((score, games))
        })
        .collect();

    let header_h = 104.0;
    let row_heights: Vec<f32> = rows
        .iter()
        .map(|(_, games)| {
            let lines = games.len().div_ceil(per_line).max(1) as f32;
            2.0 * ROW_PAD + lines * CELL_H + (lines - 1.0) * COVER_GAP
        })
        .collect();
    let footer_h = 44.0;
    let empty_h = if rows.is_empty() { 80.0 } else { 0.0 };
    let height = PAD + header_h + row_heights.iter().sum::<f32>() + ROW_GAP * rows.len() as f32 + empty_h + footer_h;

    let mut img = RgbaImage::from_pixel(px(WIDTH), px(height), Rgba([BG[0], BG[1], BG[2], 255]));

    // Header
    text(&mut img, &fonts, "My game rankings", PAD, PAD + 36.0, 36.0, WHITE);
    let count = if ranked.len() == 1 { "1 game".to_string() } else { format!("{} games", ranked.len()) };
    text(&mut img, &fonts, &format!("{count} · {date}"), PAD, PAD + 68.0, 17.0, MUTED);

    let mut y = PAD + header_h;
    if rows.is_empty() {
        text(&mut img, &fonts, "No rated games yet.", PAD, y + 30.0, 18.0, MUTED);
    }
    for ((score, games), row_h) in rows.iter().zip(&row_heights) {
        rounded_rect(&mut img, PAD, y, WIDTH - 2.0 * PAD, *row_h, 14.0, PANEL, 1.0);

        // Score block
        let (lx, ly) = (PAD + ROW_PAD, y + ROW_PAD);
        let label_h = CELL_H.min(row_h - 2.0 * ROW_PAD);
        rounded_rect(&mut img, lx, ly, LABEL_W, label_h, 10.0, hex(crate::ui::score_color(*score)), 1.0);
        let size = if display == RatingDisplay::Stars { 18.0 } else { 46.0 };
        if display == RatingDisplay::Stars {
            stars(&mut img, *score, lx + LABEL_W / 2.0, ly + label_h / 2.0 + size * 0.36 - 7.0, 15.0, INK);
        } else {
            let label = score.to_string();
            let w = measure(&fonts, &label, size);
            text(&mut img, &fonts, &label, lx + (LABEL_W - w) / 2.0, ly + label_h / 2.0 + size * 0.36, size, INK);
        }
        let n = if games.len() == 1 { "1 game".to_string() } else { format!("{} games", games.len()) };
        let w = measure(&fonts, &n, 13.0);
        text(&mut img, &fonts, &n, lx + (LABEL_W - w) / 2.0, ly + label_h / 2.0 + size * 0.36 + 22.0, 13.0, INK);

        // Covers, wrapping onto more lines when a score has many games.
        for (i, (rank, game)) in games.iter().enumerate() {
            let col = (i % per_line) as f32;
            let line = (i / per_line) as f32;
            let cx = lx + LABEL_W + 2.0 * ROW_PAD + col * (COVER_W + COVER_GAP);
            let cy = ly + line * (CELL_H + COVER_GAP);
            cover_tile(&mut img, &fonts, game, *rank, covers.get(&game.id), cx, cy);
        }
        y += row_h + ROW_GAP;
    }

    text(&mut img, &fonts, "Made with Game Tracker", PAD, height - 18.0, 13.0, MUTED);
    img
}

fn cover_tile(img: &mut RgbaImage, fonts: &Fonts, game: &Game, rank: usize, cover: Option<&RgbaImage>, x: f32, y: f32) {
    match cover {
        Some(art) => {
            paste_rounded(img, art, x, y, 7.0);
            let title = wrap(fonts, &game.title, 12.0, COVER_W, 1).pop().unwrap_or_default();
            text(img, fonts, &title, x, y + COVER_H + 16.0, 12.0, MUTED);
        }
        None => {
            rounded_rect(img, x, y, COVER_W, COVER_H, 7.0, TILE, 1.0);
            // Title at the bottom, wrapped to the tile width.
            let lines = wrap(fonts, &game.title, 13.0, COVER_W - 14.0, 4);
            let mut ty = y + COVER_H - 9.0 - (lines.len() as f32 - 1.0) * 16.0;
            for line in lines {
                text(img, fonts, &line, x + 7.0, ty, 13.0, WHITE);
                ty += 16.0;
            }
        }
    }
    // A soft shade at the top keeps the chips readable on bright covers.
    if cover.is_some() {
        for i in 0..28 {
            let alpha = 0.45 * (1.0 - i as f32 / 28.0);
            fill_rect(img, x, y + i as f32, COVER_W, 1.0, CHIP, alpha, Some((x, y, COVER_W, COVER_H, 7.0)));
        }
    }

    chip(img, fonts, &format!("#{rank}"), x + 5.0, y + 5.0, CHIP, WHITE);
    let mut right = x + COVER_W - 5.0;
    if game.completed_100 {
        right = chip_right(img, fonts, "100%", right, y + 5.0, GOLD, INK) - 4.0;
    }
    if game.is_dlc {
        chip_right(img, fonts, "DLC", right, y + 5.0, LIGHT, INK);
    }
}

fn chip(img: &mut RgbaImage, fonts: &Fonts, label: &str, x: f32, y: f32, bg: [u8; 3], fg: [u8; 3]) -> f32 {
    let w = measure(fonts, label, 12.0) + 10.0;
    rounded_rect(img, x, y, w, 18.0, 4.0, bg, 1.0);
    text(img, fonts, label, x + 5.0, y + 13.5, 12.0, fg);
    x + w
}

/// A chip whose right edge sits at `right`. Returns its left edge.
fn chip_right(img: &mut RgbaImage, fonts: &Fonts, label: &str, right: f32, y: f32, bg: [u8; 3], fg: [u8; 3]) -> f32 {
    let x = right - (measure(fonts, label, 12.0) + 10.0);
    chip(img, fonts, label, x, y, bg, fg);
    x
}

/// PNG bytes for saving or previewing.
pub fn to_png(img: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    DynamicImage::ImageRgba8(img.clone())
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

pub fn copy_to_clipboard(img: &RgbaImage) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| format!("Couldn't open the clipboard: {e}"))?;
    clipboard
        .set_image(arboard::ImageData {
            width: img.width() as usize,
            height: img.height() as usize,
            bytes: std::borrow::Cow::Borrowed(img.as_raw()),
        })
        .map_err(|e| format!("Couldn't copy the image: {e}"))
}

// ---- Drawing primitives (logical pixels in, scaled to device pixels) ----

fn px(v: f32) -> u32 {
    (v * SCALE).round() as u32
}

fn hex(color: &str) -> [u8; 3] {
    let v = u32::from_str_radix(color.trim_start_matches('#'), 16).unwrap_or(0x888888);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

fn blend(img: &mut RgbaImage, x: i64, y: i64, color: [u8; 3], alpha: f32) {
    if x < 0 || y < 0 || x >= img.width() as i64 || y >= img.height() as i64 || alpha <= 0.0 {
        return;
    }
    let p = img.get_pixel_mut(x as u32, y as u32);
    let a = alpha.min(1.0);
    for (channel, target) in p.0.iter_mut().zip(color) {
        *channel = (*channel as f32 * (1.0 - a) + target as f32 * a).round() as u8;
    }
}

/// How much of the device pixel (px, py) lies inside a rounded rectangle.
fn rounded_coverage(px_: f32, py: f32, (x, y, w, h, r): (f32, f32, f32, f32, f32)) -> f32 {
    let cx = px_.clamp(x + r, x + w - r);
    let cy = py.clamp(y + r, y + h - r);
    let d = ((px_ - cx).powi(2) + (py - cy).powi(2)).sqrt() - r;
    (0.5 - d).clamp(0.0, 1.0)
}

#[allow(clippy::too_many_arguments)] // plain drawing call: position, size, radius, color
fn rounded_rect(img: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, r: f32, color: [u8; 3], alpha: f32) {
    let shape = (x * SCALE, y * SCALE, w * SCALE, h * SCALE, r * SCALE);
    for dy in (y * SCALE).floor() as i64..((y + h) * SCALE).ceil() as i64 {
        for dx in (x * SCALE).floor() as i64..((x + w) * SCALE).ceil() as i64 {
            let cov = rounded_coverage(dx as f32 + 0.5, dy as f32 + 0.5, shape);
            blend(img, dx, dy, color, cov * alpha);
        }
    }
}

/// A plain rectangle, optionally clipped to a rounded rectangle.
#[allow(clippy::too_many_arguments)]
fn fill_rect(img: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, color: [u8; 3], alpha: f32, clip: Option<(f32, f32, f32, f32, f32)>) {
    let clip = clip.map(|(a, b, c, d, e)| (a * SCALE, b * SCALE, c * SCALE, d * SCALE, e * SCALE));
    for dy in (y * SCALE).floor() as i64..((y + h) * SCALE).ceil() as i64 {
        for dx in (x * SCALE).floor() as i64..((x + w) * SCALE).ceil() as i64 {
            let cov = clip.map_or(1.0, |c| rounded_coverage(dx as f32 + 0.5, dy as f32 + 0.5, c));
            blend(img, dx, dy, color, cov * alpha);
        }
    }
}

fn paste_rounded(img: &mut RgbaImage, art: &RgbaImage, x: f32, y: f32, r: f32) {
    let (ox, oy) = ((x * SCALE).round() as i64, (y * SCALE).round() as i64);
    let shape = (ox as f32, oy as f32, art.width() as f32, art.height() as f32, r * SCALE);
    for (ax, ay, p) in art.enumerate_pixels() {
        let (dx, dy) = (ox + ax as i64, oy + ay as i64);
        let cov = rounded_coverage(dx as f32 + 0.5, dy as f32 + 0.5, shape);
        blend(img, dx, dy, [p.0[0], p.0[1], p.0[2]], cov * p.0[3] as f32 / 255.0);
    }
}

/// Draws a score as stars centered on (cx, cy): a half point is the left
/// half of a star, matching the app.
fn stars(img: &mut RgbaImage, score: i64, cx: f32, cy: f32, size: f32, color: [u8; 3]) {
    let (full, half) = ((score / 2) as usize, score % 2 == 1);
    let gap = 2.0;
    let width = full as f32 * (size + gap) + if half { size / 2.0 } else { -gap };
    let mut x = cx - width / 2.0;
    for _ in 0..full {
        star(img, x, cy - size / 2.0, size, false, color);
        x += size + gap;
    }
    if half {
        star(img, x, cy - size / 2.0, size, true, color);
    }
}

/// The same five-pointed star as the app's STAR_PATH, filled with 4x4
/// supersampling for smooth edges. `half` keeps only its left half.
fn star(img: &mut RgbaImage, x: f32, y: f32, size: f32, half: bool, color: [u8; 3]) {
    let pts: Vec<(f32, f32)> = (0..10)
        .map(|i| {
            let r = if i % 2 == 0 { 11.5 } else { 4.6 };
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            ((x + (12.0 + r * a.cos()) * size / 24.0) * SCALE, (y + (12.0 + r * a.sin()) * size / 24.0) * SCALE)
        })
        .collect();
    let right = if half { (x + size / 2.0) * SCALE } else { (x + size) * SCALE };
    for dy in (y * SCALE).floor() as i64..((y + size) * SCALE).ceil() as i64 {
        for dx in (x * SCALE).floor() as i64..right.ceil() as i64 {
            let mut hits = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let (px_, py) = (dx as f32 + (sx as f32 + 0.5) / 4.0, dy as f32 + (sy as f32 + 0.5) / 4.0);
                    if px_ <= right && inside(&pts, px_, py) {
                        hits += 1;
                    }
                }
            }
            blend(img, dx, dy, color, hits as f32 / 16.0);
        }
    }
}

/// Even-odd point-in-polygon test.
fn inside(pts: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut result = false;
    let mut j = pts.len() - 1;
    for i in 0..pts.len() {
        let ((xi, yi), (xj, yj)) = (pts[i], pts[j]);
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            result = !result;
        }
        j = i;
    }
    result
}

/// Draws one line of text with its baseline at `baseline`. Returns its width.
fn text(img: &mut RgbaImage, fonts: &Fonts, s: &str, x: f32, baseline: f32, size: f32, color: [u8; 3]) -> f32 {
    let scale = PxScale::from(size * SCALE);
    let mut caret = x * SCALE;
    for c in s.chars() {
        let font = fonts.for_char(c);
        let scaled = font.as_scaled(scale);
        let id = font.glyph_id(c);
        let glyph = id.with_scale_and_position(scale, ab_glyph::point(caret, baseline * SCALE));
        if let Some(outline) = font.outline_glyph(glyph) {
            let bounds = outline.px_bounds();
            outline.draw(|gx, gy, cov| {
                blend(img, bounds.min.x as i64 + gx as i64, bounds.min.y as i64 + gy as i64, color, cov);
            });
        }
        caret += scaled.h_advance(id);
    }
    caret / SCALE - x
}

fn measure(fonts: &Fonts, s: &str, size: f32) -> f32 {
    let scale = PxScale::from(size);
    s.chars()
        .map(|c| {
            let font = fonts.for_char(c);
            font.as_scaled(scale).h_advance(font.glyph_id(c))
        })
        .sum()
}

/// Splits text into lines that fit `width`, at most `max_lines` (the last gets "…").
fn wrap(fonts: &Fonts, s: &str, size: f32, width: f32, max_lines: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in s.split_whitespace() {
        let candidate = if current.is_empty() { word.to_string() } else { format!("{current} {word}") };
        if measure(fonts, &candidate, size) <= width || current.is_empty() {
            current = candidate;
        } else {
            lines.push(std::mem::replace(&mut current, word.to_string()));
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        if let Some(last) = lines.last_mut() {
            while !last.is_empty() && measure(fonts, &format!("{last}…"), size) > width {
                last.pop();
            }
            last.push('…');
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(id: i64, title: &str, rating: i64, completed: bool) -> Game {
        Game {
            id,
            igdb_id: None,
            title: title.into(),
            cover_url: None,
            release_year: None,
            owned_on: vec![],
            catalog_platforms: vec![],
            status: crate::db::Status::Finished,
            backlog_pos: None,
            rating: Some(rating),
            rank_in_score: None,
            hours: None,
            hours_category: None,
            thoughts: String::new(),
            start_date: None,
            end_date: None,
            completed_100: completed,
            is_dlc: false,
            parent_id: None,
            ttb_hastily: None,
            ttb_normally: None,
            ttb_completely: None,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn renders_rows_only_for_used_scores() {
        let games = vec![game(1, "Hollow Knight", 10, true), game(2, "Celeste", 10, false), game(3, "Elden Ring", 9, false)];
        let img = render(&games, &HashMap::new(), RatingDisplay::OutOfTen, "Dec 22, 2026");
        assert_eq!(img.width(), px(WIDTH));
        // Header + two rows + footer.
        let expected = PAD + 104.0 + 2.0 * (2.0 * ROW_PAD + CELL_H) + 2.0 * ROW_GAP + 44.0;
        assert_eq!(img.height(), px(expected));
        assert!(to_png(&img).unwrap().starts_with(b"\x89PNG"));
    }

    #[test]
    fn long_titles_wrap_and_truncate() {
        let fonts = Fonts::load();
        let lines = wrap(&fonts, "The Legend of Zelda Tears of the Kingdom Collector's Deluxe Edition", 13.0, 98.0, 4);
        assert_eq!(lines.len(), 4);
        assert!(lines[3].ends_with('…'));
    }
}
