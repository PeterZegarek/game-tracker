//! The shareable rankings image: a small cabinet with one shelf per score
//! that has games, best first, with cover art, spines and 100% seals.
//!
//! Drawn in Rust (not screenshotted from the page) so it looks the same
//! everywhere and can go straight to the clipboard or a PNG file.

use std::collections::HashMap;
use std::io::Cursor;
use std::path::Path;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, VariableFont};
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

use crate::config::RatingDisplay;
use crate::cover_color::NEUTRAL;
use crate::db::Game;

/// Everything is laid out in logical pixels and drawn at this scale, so the
/// image stays sharp on high-DPI screens and when zoomed in.
const SCALE: f32 = 2.0;

const WIDTH: f32 = 1200.0;
const PAD: f32 = 50.0;
/// Title line above the cabinet.
const HEADER_H: f32 = 82.0;
const FOOTER_H: f32 = 62.0;
const CASE_R: f32 = 54.0;
/// Inside the case: room above the first row of each shelf, and at the sides.
const SHELF_TOP: f32 = 31.0;
const SIDE: f32 = 39.0;
const BOX_GAP: f32 = 14.0;
/// Upper rows of a full shelf stand on a thin strip, then the next row starts.
const STRIP_H: f32 = 12.0;
const ROW_GAP: f32 = 22.0;
const EDGE_H: f32 = 46.0;
const EMPTY_H: f32 = 120.0;
/// Cover width for its height, as in the app's share preview.
const COVER_RATIO: f32 = 0.71;
const SEAL: f32 = 35.0;

const BG: [u8; 3] = [0x0F, 0x0E, 0x11];
const CASE_TOP: [u8; 3] = [0x23, 0x21, 0x28];
const CASE_MID: [u8; 3] = [0x1A, 0x18, 0x1E];
const CASE_BOTTOM: [u8; 3] = [0x16, 0x14, 0x19];
const WHITE: [u8; 3] = [0xFF, 0xFF, 0xFF];
const MUTED: [u8; 3] = [0xB4, 0xB1, 0xBC];
const BLACK: [u8; 3] = [0, 0, 0];

/// One weight of Rubik, with DejaVu for characters Rubik lacks.
struct Face {
    main: FontRef<'static>,
    fallback: FontRef<'static>,
}

impl Face {
    fn new(weight: f32) -> Face {
        let mut main = FontRef::try_from_slice(include_bytes!("../assets/fonts/Rubik.ttf")).expect("bundled font");
        // Rubik is a variable font that otherwise draws at its lightest weight.
        main.set_variation(b"wght", weight);
        Face {
            main,
            fallback: FontRef::try_from_slice(include_bytes!("../assets/fonts/DejaVuSans-Bold.ttf"))
                .expect("bundled font"),
        }
    }

    fn for_char(&self, c: char) -> &FontRef<'static> {
        if self.main.glyph_id(c).0 == 0 { &self.fallback } else { &self.main }
    }
}

struct Fonts {
    heavy: Face,
    bold: Face,
    soft: Face,
}

impl Fonts {
    fn load() -> Fonts {
        Fonts { heavy: Face::new(900.0), bold: Face::new(800.0), soft: Face::new(500.0) }
    }
}

/// Box height on a shelf: the best two scores get bigger boxes.
fn box_height(score: i64) -> f32 {
    match score {
        10 => 194.0,
        9 => 159.0,
        _ => 124.0,
    }
}

fn cover_w(height: f32) -> f32 {
    (height * COVER_RATIO).round()
}

/// Spine beside each cover: thicker for longer games when hours are on.
fn spine_w(hours: Option<f64>) -> f32 {
    // Wide enough to print the hours on, and thicker for longer games.
    hours.map_or(8.0, |h| (26.0 + h.min(120.0) as f32 * 0.18).round())
}

/// Hours as printed on a spine: "82 h", "7.5 h".
fn spine_hours(h: f64) -> String {
    if h >= 10.0 || h.fract() < 0.05 || h.fract() > 0.95 {
        format!("{} h", h.round())
    } else {
        format!("{:.1} h", h)
    }
}

/// Loads each game's cover from the cache, downloading any that are missing,
/// cut to the box shape at the largest size the image uses. Games whose cover
/// can't be fetched are drawn as a plain box with their title.
pub async fn load_covers(games: &[Game], cache: &Path) -> HashMap<i64, RgbaImage> {
    let jobs = games.iter().filter_map(|g| {
        let url = g.cover_url.clone()?;
        let id = g.id;
        Some(async move {
            let bytes = crate::covers::fetch(&url, cache).await?;
            Some((id, image::load_from_memory(&bytes).ok()?))
        })
    });
    let loaded = futures_util::future::join_all(jobs).await;
    let h = box_height(10);
    let (w, h) = (px(cover_w(h)), px(h));
    loaded
        .into_iter()
        .flatten()
        .map(|(id, cover)| (id, cover.resize_to_fill(w, h, FilterType::Lanczos3).to_rgba8()))
        .collect()
}

struct Shelf<'a> {
    score: i64,
    height: f32,
    /// Games per row, best first.
    rows: Vec<Vec<(&'a Game, f32)>>,
}

impl Shelf<'_> {
    fn total_height(&self) -> f32 {
        let n = self.rows.len().max(1) as f32;
        SHELF_TOP + n * self.height + (n - 1.0) * (STRIP_H + ROW_GAP) + EDGE_H
    }
}

/// Splits each used score into rows of boxes that fit the case.
fn layout(ranked: &[Game], hours_on: bool) -> Vec<Shelf<'_>> {
    let room = WIDTH - 2.0 * PAD - 2.0 * SIDE;
    (1..=10)
        .rev()
        .filter_map(|score| {
            let height = box_height(score);
            let mut rows: Vec<Vec<(&Game, f32)>> = Vec::new();
            let mut used = f32::INFINITY;
            for game in ranked.iter().filter(|g| g.rating == Some(score)) {
                let spine = spine_w(if hours_on { game.hours } else { None });
                let w = spine + cover_w(height);
                if used + w > room {
                    rows.push(Vec::new());
                    used = 0.0;
                }
                rows.last_mut().expect("row").push((game, spine));
                used += w + BOX_GAP;
            }
            (!rows.is_empty()).then_some(Shelf { score, height, rows })
        })
        .collect()
}

fn image_height(shelves: &[Shelf]) -> f32 {
    let case: f32 = if shelves.is_empty() { EMPTY_H } else { shelves.iter().map(Shelf::total_height).sum() };
    PAD + HEADER_H + case + FOOTER_H
}

/// Draws the rankings. `ranked` must be best first (as `Db::ranked` returns).
/// `hours_on` makes spines thicker for longer games.
pub fn render(
    ranked: &[Game],
    covers: &HashMap<i64, RgbaImage>,
    display: RatingDisplay,
    date: &str,
    hours_on: bool,
) -> RgbaImage {
    let fonts = Fonts::load();
    let shelves = layout(ranked, hours_on);
    let height = image_height(&shelves);
    let mut img = RgbaImage::from_pixel(px(WIDTH), px(height), Rgba([BG[0], BG[1], BG[2], 255]));

    // Header
    text(&mut img, &fonts.heavy, "My rankings", PAD + 12.0, PAD + 42.0, 50.0, WHITE);
    let rated = shelves.iter().flat_map(|s| s.rows.iter()).map(Vec::len).sum::<usize>();
    let count = if rated == 1 { "1 game".to_string() } else { format!("{rated} games") };
    let sub = format!("{count}, {date}");
    let w = measure(&fonts.soft, &sub, 27.0);
    text(&mut img, &fonts.soft, &sub, WIDTH - PAD - 12.0 - w, PAD + 42.0, 27.0, MUTED);

    // The case: a rounded panel, lighter at the top.
    let (cx, cy, cw) = (PAD, PAD + HEADER_H, WIDTH - 2.0 * PAD);
    let ch = height - cy - FOOTER_H;
    let case = Some((cx, cy, cw, ch, CASE_R));
    for i in 0..ch.ceil() as usize {
        let t = i as f32 / ch;
        let color = if t < 0.4 { mix(CASE_TOP, CASE_MID, t / 0.4) } else { mix(CASE_MID, CASE_BOTTOM, (t - 0.4) / 0.6) };
        fill_rect(&mut img, cx, cy + i as f32, cw, 1.0, color, 1.0, case);
    }

    if shelves.is_empty() {
        text(&mut img, &fonts.soft, "No rated games yet.", cx + SIDE, cy + EMPTY_H / 2.0 + 10.0, 27.0, MUTED);
    }

    let mut y = cy;
    for shelf in &shelves {
        let h = shelf.total_height();
        let color = hex(shelf.rows[0][0].0.cover_color.as_deref().unwrap_or(NEUTRAL));
        // Glow from the left, in the color of the shelf's best game.
        let fade = cw * 0.75;
        for i in 0..fade.ceil() as usize {
            let a = 0.25 * (1.0 - i as f32 / fade);
            fill_rect(&mut img, cx + i as f32, y, 1.0, h, color, a, case);
        }

        let mut top = y + SHELF_TOP;
        let last = shelf.rows.len() - 1;
        for (r, row) in shelf.rows.iter().enumerate() {
            let mut x = cx + SIDE;
            for (game, spine) in row {
                let hours = if hours_on { game.hours } else { None };
                game_box(&mut img, &fonts, game, covers.get(&game.id), x, top, *spine, shelf.height, hours, case);
                x += spine + cover_w(shelf.height) + BOX_GAP;
            }
            if r < last {
                // Thin glass strip under an upper row.
                let sy = top + shelf.height;
                fill_rect(&mut img, cx, sy, cw, STRIP_H, WHITE, 0.08, case);
                fill_rect(&mut img, cx, sy, cw, 2.0, WHITE, 0.5, case);
                top = sy + STRIP_H + ROW_GAP;
            } else {
                top += shelf.height;
            }
        }

        // The shelf edge with the score.
        fill_rect(&mut img, cx, top, cw, EDGE_H, color, 0.2, case);
        fill_rect(&mut img, cx, top, cw, 2.0, WHITE, 0.565, case);
        let mid = top + EDGE_H / 2.0;
        if display == RatingDisplay::Stars {
            let size = 24.0;
            let full = (shelf.score / 2) as f32;
            let half = if shelf.score % 2 == 1 { size / 2.0 } else { -2.0 };
            let width = full * (size + 2.0) + half;
            stars(&mut img, shelf.score, cx + SIDE + width / 2.0, mid, size, WHITE);
        } else {
            text(&mut img, &fonts.bold, &shelf.score.to_string(), cx + SIDE, mid + 11.0, 31.0, WHITE);
        }
        y += h;
    }

    text(&mut img, &fonts.soft, "Made with Game Tracker", PAD + 12.0, height - 22.0, 20.0, MUTED);
    img
}

/// One box facing out: a spine in the game's color, then the cover.
#[allow(clippy::too_many_arguments)] // plain drawing call: game, position, sizes, clip
fn game_box(
    img: &mut RgbaImage,
    fonts: &Fonts,
    game: &Game,
    cover: Option<&RgbaImage>,
    x: f32,
    y: f32,
    spine: f32,
    height: f32,
    hours: Option<f64>,
    case: Option<(f32, f32, f32, f32, f32)>,
) {
    let color = hex(game.cover_color.as_deref().unwrap_or(NEUTRAL));
    // Spine: darker at its left edge, lighter where it meets the cover.
    for i in 0..(spine * SCALE).ceil() as usize {
        let t = i as f32 / (spine * SCALE);
        let shade = mix(mix(color, BLACK, 0.4 * (1.0 - t)), WHITE, 0.2 * t);
        fill_rect(img, x + i as f32 / SCALE, y, 1.0 / SCALE, height, shade, 1.0, case);
    }
    if let Some(h) = hours {
        // The hours read up the spine, as in the app.
        let (_, ink) = crate::cover_color::spine(&format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2]));
        let ink = if ink == "#ffffff" { WHITE } else { [0x1a, 0x12, 0x06] };
        let size = (spine * 0.6).clamp(15.0, 22.0);
        vertical_text(img, &fonts.bold, &spine_hours(h), x + spine / 2.0, y + height / 2.0, size, ink);
    }
    let (ax, w) = (x + spine, cover_w(height));
    match cover {
        Some(art) => {
            let art = if art.height() == px(height) {
                art.clone()
            } else {
                image::imageops::resize(art, px(w), px(height), FilterType::Triangle)
            };
            paste_rounded(img, &art, ax, y, 4.0);
        }
        None => {
            let (bg, ink) = crate::cover_color::spine(&format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2]));
            let ink = if ink == "#ffffff" { WHITE } else { BLACK };
            rounded_rect(img, ax, y, w, height, 4.0, hex(&bg), 1.0);
            let size = if height > 150.0 { 17.0 } else { 14.0 };
            let lines = wrap(&fonts.bold, &game.title, size, w - 14.0, 5);
            let mut ty = y + 10.0 + size;
            for line in lines {
                text(img, &fonts.bold, &line, ax + 7.0, ty, size, ink);
                ty += size * 1.2;
            }
        }
    }
    if game.completed_100 {
        seal(img, ax + w + 10.0 - SEAL, y - 12.0, SEAL);
    }
}

/// The round gold 100% seal: a conic gradient of light and deep golds.
fn seal(img: &mut RgbaImage, x: f32, y: f32, d: f32) {
    const STOPS: [[u8; 3]; 5] =
        [[0xFF, 0xE9, 0xA3], [0xF0, 0xAC, 0x2E], [0xFF, 0xF3, 0xC4], [0xE7, 0x9C, 0x1C], [0xFF, 0xE9, 0xA3]];
    let (cx, cy, r) = ((x + d / 2.0) * SCALE, (y + d / 2.0) * SCALE, d / 2.0 * SCALE);
    for dy in (y * SCALE).floor() as i64..((y + d) * SCALE).ceil() as i64 {
        for dx in (x * SCALE).floor() as i64..((x + d) * SCALE).ceil() as i64 {
            let (fx, fy) = (dx as f32 + 0.5 - cx, dy as f32 + 0.5 - cy);
            let cov = (r - (fx * fx + fy * fy).sqrt() + 0.5).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            // Angle clockwise from the top, starting 20 degrees round, as in CSS.
            let turn = (fx.atan2(-fy).to_degrees() - 20.0).rem_euclid(360.0) / 90.0;
            let i = (turn.floor() as usize).min(3);
            blend(img, dx, dy, mix(STOPS[i], STOPS[i + 1], turn - i as f32), cov);
        }
    }
}

/// One line of text turned to read bottom to top, centered on (cx, cy).
fn vertical_text(img: &mut RgbaImage, face: &Face, s: &str, cx: f32, cy: f32, size: f32, color: [u8; 3]) {
    let w = (measure(face, s, size) * SCALE).ceil() as u32 + 2;
    let h = (size * 1.25 * SCALE).ceil() as u32;
    let mut cov = image::GrayImage::new(w, h);
    let scale = PxScale::from(size * SCALE);
    let mut caret = 1.0;
    let baseline = size * 0.95 * SCALE;
    for c in s.chars() {
        let font = face.for_char(c);
        let id = font.glyph_id(c);
        let glyph = id.with_scale_and_position(scale, ab_glyph::point(caret, baseline));
        if let Some(outline) = font.outline_glyph(glyph) {
            let b = outline.px_bounds();
            outline.draw(|gx, gy, v| {
                let (px_, py) = (b.min.x as i64 + gx as i64, b.min.y as i64 + gy as i64);
                if px_ >= 0 && py >= 0 && (px_ as u32) < w && (py as u32) < h {
                    let p = cov.get_pixel_mut(px_ as u32, py as u32);
                    p.0[0] = p.0[0].saturating_add((v * 255.0) as u8);
                }
            });
        }
        caret += font.as_scaled(scale).h_advance(id);
    }
    let turned = image::imageops::rotate270(&cov);
    let (ox, oy) = ((cx * SCALE) as i64 - turned.width() as i64 / 2, (cy * SCALE) as i64 - turned.height() as i64 / 2);
    for (tx, ty, p) in turned.enumerate_pixels() {
        if p.0[0] > 0 {
            blend(img, ox + tx as i64, oy + ty as i64, color, p.0[0] as f32 / 255.0);
        }
    }
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8)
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
fn text(img: &mut RgbaImage, fonts: &Face, s: &str, x: f32, baseline: f32, size: f32, color: [u8; 3]) -> f32 {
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

fn measure(fonts: &Face, s: &str, size: f32) -> f32 {
    let scale = PxScale::from(size);
    s.chars()
        .map(|c| {
            let font = fonts.for_char(c);
            font.as_scaled(scale).h_advance(font.glyph_id(c))
        })
        .sum()
}

/// Splits text into lines that fit `width`, at most `max_lines` (the last gets "…").
fn wrap(fonts: &Face, s: &str, size: f32, width: f32, max_lines: usize) -> Vec<String> {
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
            cover_color: None,
        }
    }

    #[test]
    fn renders_shelves_only_for_used_scores() {
        let games = vec![game(1, "Hollow Knight", 10, true), game(2, "Celeste", 10, false), game(3, "Elden Ring", 9, false)];
        let img = render(&games, &HashMap::new(), RatingDisplay::OutOfTen, "Dec 22, 2026", true);
        assert_eq!(img.width(), px(WIDTH));
        // Header, a 10 shelf and a 9 shelf with one row each, footer.
        let shelves = 2.0 * (SHELF_TOP + EDGE_H) + box_height(10) + box_height(9);
        assert_eq!(img.height(), px(PAD + HEADER_H + shelves + FOOTER_H));
        assert!(to_png(&img).unwrap().starts_with(b"\x89PNG"));
    }

    #[test]
    fn a_full_score_wraps_onto_another_row() {
        let games: Vec<Game> = (0..30).map(|i| game(i, "Game", 7, false)).collect();
        let shelves = layout(&games, false);
        assert_eq!(shelves.len(), 1);
        assert!(shelves[0].rows.len() >= 2);
        let room = WIDTH - 2.0 * PAD - 2.0 * SIDE;
        for row in &shelves[0].rows {
            let used: f32 = row.iter().map(|(_, s)| s + cover_w(124.0) + BOX_GAP).sum::<f32>() - BOX_GAP;
            assert!(used <= room);
        }
    }

    #[test]
    fn hours_are_printed_on_spines() {
        let mut g = game(1, "Persona", 10, false);
        g.hours = Some(118.0);
        g.cover_color = Some("#af101c".into());
        let spine_area = |img: &RgbaImage| {
            let (x0, y0) = (px(PAD + SIDE), px(PAD + HEADER_H + SHELF_TOP));
            (0..px(spine_w(Some(118.0))))
                .flat_map(|dx| (0..px(box_height(10))).map(move |dy| (x0 + dx, y0 + dy)))
                .filter(|&(x, y)| img.get_pixel(x, y).0[1] > 200)
                .count()
        };
        let on = render(std::slice::from_ref(&g), &HashMap::new(), RatingDisplay::OutOfTen, "", true);
        // White text on the red spine.
        assert!(spine_area(&on) > 100);
        assert_eq!(spine_hours(118.0), "118 h");
        assert_eq!(spine_hours(7.5), "7.5 h");
        assert_eq!(spine_hours(7.0), "7 h");
    }

    #[test]
    fn hours_make_spines_thicker() {
        let mut long = game(1, "Persona", 8, false);
        long.hours = Some(100.0);
        assert!(layout(std::slice::from_ref(&long), true)[0].rows[0][0].1 > layout(&[long], false)[0].rows[0][0].1);
    }

    #[test]
    fn long_titles_wrap_and_truncate() {
        let fonts = Fonts::load();
        let lines = wrap(&fonts.bold, "The Legend of Zelda Tears of the Kingdom Collector's Deluxe Edition", 13.0, 98.0, 4);
        assert_eq!(lines.len(), 4);
        assert!(lines[3].ends_with('…'));
    }
}
