//! The shareable rankings image: the whole cabinet on one tall picture, one
//! full-width shelf per score that has games, best first. Boxes stand in the
//! middle of each shelf with a soft glow in their colors, a lamp from above,
//! and a reflection in the shelf edge, as in the app.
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
use crate::shelf::{self, Item};

/// Everything is laid out in logical pixels and drawn at this scale, so the
/// image stays sharp on high-DPI screens and when zoomed in.
const SCALE: f32 = 2.0;

const WIDTH: f32 = 1200.0;
/// Space at the sides of the case, and above the title.
const PAD: f32 = 45.0;
const TOP: f32 = 44.0;
const TITLE_SIZE: f32 = 57.0;
/// Between the title line and the case.
const TITLE_GAP: f32 = 26.0;
const FOOT_GAP: f32 = 20.0;
const FOOT_SIZE: f32 = 19.5;
const BOTTOM: f32 = 30.0;
const CASE_R: f32 = 48.0;
/// Room between a shelf's boxes and the sides of the case.
const SHELF_SIDE: f32 = 30.0;
const EMPTY_H: f32 = 140.0;
/// Upper rows of a crowded shelf stand on a thin strip, then the next row starts.
const STRIP_H: f32 = 12.0;
const ROW_GAP: f32 = 22.0;
/// The app's box sizes are for boxes this tall; the picture scales them.
const APP_H: f32 = 215.0;

/// Extra room between the case and the text lines above and below it, so the
/// strip's glow doesn't wash over them.
const STRIP_ROOM: f32 = 10.0;
/// How far the lit tube reaches out from the case.
const TUBE: f32 = 13.5;

const BG: [u8; 3] = [0x0F, 0x0E, 0x11];
const CASE_TOP: [u8; 3] = [0x26, 0x24, 0x2C];
const CASE_MID: [u8; 3] = [0x1A, 0x18, 0x1E];
const CASE_BOTTOM: [u8; 3] = [0x14, 0x12, 0x17];
const WHITE: [u8; 3] = [0xFF, 0xFF, 0xFF];
const SOFT: [u8; 3] = [0xD3, 0xD0, 0xDB];
const BLACK: [u8; 3] = [0, 0, 0];
const SEAL_INK: [u8; 3] = [0x3D, 0x25, 0x00];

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

/// Box height on a shelf: the best scores get the biggest boxes.
fn box_height(score: i64) -> f32 {
    match score {
        10 => 262.0,
        9 => 225.0,
        8 => 171.0,
        _ => 141.0,
    }
}

/// The shelf edge, taller with swords so they can be made out.
fn edge_height(display: RatingDisplay) -> f32 {
    if display == RatingDisplay::Swords { 60.0 } else { 46.5 }
}

/// Space between boxes, and above the boxes, on a shelf.
fn box_gap(score: i64) -> f32 {
    if score > 8 { 16.5 } else { 12.0 }
}

fn shelf_top(score: i64) -> f32 {
    if score > 8 { 34.5 } else { 27.0 }
}

fn cover_w(height: f32) -> f32 {
    (height * 0.75).round()
}

/// Spine beside a cover that faces out, as in the app but scaled to the box.
fn spine_w(hours: Option<f64>, height: f32) -> f32 {
    shelf::spine_width(hours) as f32 * height / APP_H
}

/// A whole box turned spine out.
fn side_w(hours: Option<f64>, height: f32) -> f32 {
    shelf::side_width(hours) as f32 * height / APP_H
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
/// cut to the exact size of the box each one goes on. Games whose cover can't be
/// fetched are drawn as a plain box with their title.
pub async fn load_covers(games: &[Game], cache: &Path) -> HashMap<i64, RgbaImage> {
    let jobs = games.iter().filter_map(|g| {
        let url = g.cover_url.clone()?;
        let id = g.id;
        Some(async move {
            let bytes = crate::covers::fetch_for_screen(&url, cache).await?;
            Some((id, box_height(g.rating?), image::load_from_memory(&bytes).ok()?))
        })
    });
    let loaded = futures_util::future::join_all(jobs).await;
    loaded
        .into_iter()
        .flatten()
        .map(|(id, h, cover)| (id, cover.resize_to_fill(px(cover_w(h)), px(h), FilterType::Lanczos3).to_rgba8()))
        .collect()
}

/// One box on a shelf: facing out (spine and cover) or turned spine out.
struct Placed<'a> {
    game: &'a Game,
    front: bool,
    /// Front: the spine's width. Turned: the whole box.
    spine: f32,
}

impl Placed<'_> {
    fn width(&self, height: f32) -> f32 {
        if self.front { self.spine + cover_w(height) } else { self.spine }
    }

    fn gap(&self, score: i64, height: f32) -> f32 {
        if self.front { box_gap(score) } else { shelf::SIDE_GAP as f32 * height / APP_H }
    }
}

struct Shelf<'a> {
    score: i64,
    height: f32,
    /// Height of the edge with the score.
    edge: f32,
    /// Games per row, best first.
    rows: Vec<Vec<Placed<'a>>>,
}

impl Shelf<'_> {
    fn total_height(&self) -> f32 {
        let n = self.rows.len().max(1) as f32;
        shelf_top(self.score) + n * self.height + (n - 1.0) * (STRIP_H + ROW_GAP) + self.edge
    }

    fn row_width(&self, row: &[Placed]) -> f32 {
        let all: f32 = row.iter().map(|p| p.width(self.height) + p.gap(self.score, self.height)).sum();
        all - row.last().map_or(0.0, |p| p.gap(self.score, self.height))
    }
}

/// Room for boxes across a shelf.
fn shelf_room() -> f32 {
    WIDTH - 2.0 * PAD - 2.0 * SHELF_SIDE
}

/// Every used score gets its own full-width shelf. A crowded shelf turns its
/// lowest ranked boxes spine out, then opens another row, like the app does.
fn layout(ranked: &[Game], display: RatingDisplay, hours_on: bool) -> Vec<Shelf<'_>> {
    (1..=10)
        .rev()
        .filter_map(|score| {
            let games: Vec<&Game> = ranked.iter().filter(|g| g.rating == Some(score)).collect();
            if games.is_empty() {
                return None;
            }
            let height = box_height(score);
            let hours = |g: &Game| if hours_on { g.hours } else { None };
            let items: Vec<Item> = games.iter().map(|g| Item { hours: hours(g), keep_front: false }).collect();
            // Packed in the app's units, so turned and facing boxes keep the app's proportions.
            let k = APP_H / height;
            let gap = box_gap(score) * k;
            let rows = shelf::pack(&items, APP_H as f64, (shelf_room() * k + gap) as f64, gap as f64)
                .into_iter()
                .map(|row| {
                    row.into_iter()
                        .map(|spot| {
                            let game = games[spot.index];
                            let h = hours(game);
                            let spine = if spot.front { spine_w(h, height) } else { side_w(h, height) };
                            Placed { game, front: spot.front, spine }
                        })
                        .collect()
                })
                .collect();
            Some(Shelf { score, height, edge: edge_height(display), rows })
        })
        .collect()
}

fn header_height() -> f32 {
    TOP + TITLE_SIZE + TITLE_GAP
}

fn footer_height() -> f32 {
    FOOT_GAP + FOOT_SIZE * 1.2 + BOTTOM
}

/// Width over height of the finished picture, known before it's drawn.
pub fn ratio(ranked: &[Game], display: RatingDisplay, hours_on: bool, strip_on: bool) -> f64 {
    px(WIDTH) as f64 / px(picture_height(&layout(ranked, display, hours_on), strip_on)) as f64
}

/// The light strip needs some room above and below the case.
fn picture_height(shelves: &[Shelf], strip_on: bool) -> f32 {
    image_height(shelves) + if strip_on { 2.0 * STRIP_ROOM } else { 0.0 }
}

fn image_height(shelves: &[Shelf]) -> f32 {
    let case: f32 = if shelves.is_empty() { EMPTY_H } else { shelves.iter().map(Shelf::total_height).sum() };
    header_height() + case + footer_height()
}

fn color_of(game: &Game) -> [u8; 3] {
    hex(game.cover_color.as_deref().unwrap_or(NEUTRAL))
}

/// The title when none is typed in.
pub const DEFAULT_TITLE: &str = "My rankings";
/// Baseline of the title line.
const TITLE_BASE: f32 = TOP + TITLE_SIZE * 0.78;
/// Least space between the title and the game count. The preview's pencil sits here.
const COUNT_GAP: f32 = 78.0;

/// The finished drawing, all but the title, so a new title needs no redraw.
pub struct Picture {
    image: RgbaImage,
    /// How wide the title can get before it meets the game count.
    title_room: f32,
}

/// A picture packed as PNGs, to keep every version of it around cheaply.
pub struct Packed {
    full: Vec<u8>,
    /// Half size, for the page.
    pub preview: Vec<u8>,
    /// Width over height.
    pub ratio: f64,
    title_room: f32,
}

impl Packed {
    /// The title for the page to lay over the preview: its text, and its CSS
    /// size in hundredths of the picture's width.
    pub fn title_css(&self, title: &str) -> (String, f32) {
        let (line, size) = title_line(title, self.title_room);
        // CSS sizes a font by its em, this drawing by the full height of its lines.
        let font = Face::new(900.0).main;
        let em = font.units_per_em().unwrap_or(1000.0) / font.height_unscaled();
        (line, size * em * 100.0 / WIDTH)
    }

    /// The whole picture at full size, with its title.
    pub fn titled(&self, title: &str) -> Result<RgbaImage, String> {
        let image = image::load_from_memory(&self.full).map_err(|e| e.to_string())?.to_rgba8();
        Ok(Picture { image, title_room: self.title_room }.titled(title))
    }
}

/// The title as it fits `room`: long ones get smaller, down to half size, then
/// end in "…". Returns the text and its size on the 1200-wide picture.
fn title_line(title: &str, room: f32) -> (String, f32) {
    let title = if title.trim().is_empty() { DEFAULT_TITLE } else { title.trim() };
    let heavy = Face::new(900.0);
    let size = TITLE_SIZE * (room / measure(&heavy, title, TITLE_SIZE)).clamp(0.5, 1.0);
    (fit(&heavy, title, size, room + 0.5), size)
}

impl Picture {
    pub fn pack(&self) -> Result<Packed, String> {
        let (w, h) = self.image.dimensions();
        let small = image::imageops::thumbnail(&self.image, w / 2, h / 2);
        Ok(Packed { full: to_png(&self.image)?, preview: to_png(&small)?, ratio: w as f64 / h as f64, title_room: self.title_room })
    }

    /// The whole picture, with its title.
    pub fn titled(self, title: &str) -> RgbaImage {
        let mut img = self.image;
        let (line, size) = title_line(title, self.title_room);
        text(&mut img, &Face::new(900.0), &line, PAD + 12.0, TITLE_BASE, size, WHITE);
        img
    }
}

/// Draws the rankings. `ranked` must be best first (as `Db::ranked` returns).
/// `hours_on` prints hours on spines and makes longer games thicker.
/// `strip_on` puts a light strip in the games' colors round the case.
pub fn render(
    ranked: &[Game],
    covers: &HashMap<i64, RgbaImage>,
    display: RatingDisplay,
    date: &str,
    hours_on: bool,
    strip_on: bool,
) -> Picture {
    let fonts = Fonts::load();
    let shelves = layout(ranked, display, hours_on);
    let room = if strip_on { STRIP_ROOM } else { 0.0 };
    let height = picture_height(&shelves, strip_on);
    let mut img = RgbaImage::from_pixel(px(WIDTH), px(height), Rgba([BG[0], BG[1], BG[2], 255]));
    let rated: Vec<&Game> = shelves.iter().flat_map(|s| s.rows.iter().flatten()).map(|p| p.game).collect();

    // Soft light in the colors of the best games, behind everything.
    let picks = [0, 2, 4, 6].map(|i| rated.get(i.min(rated.len().saturating_sub(1))).map_or(hex(NEUTRAL), |g| color_of(g)));
    ambient(&mut img, picks);

    // The title line's right end. The title itself is drawn by `Picture::titled`.
    let count = if rated.len() == 1 { "1 game".to_string() } else { format!("{} games", rated.len()) };
    let total: f64 = rated.iter().filter_map(|g| g.hours).sum();
    let sub = if hours_on && total > 0.0 { format!("{count}, {} hours", total.round()) } else { count };
    let size = 22.5;
    let w = measure(&fonts.soft, &sub, size);
    text(&mut img, &fonts.soft, &sub, WIDTH - PAD - 12.0 - w, TITLE_BASE, size, SOFT);
    let title_room = WIDTH - 2.0 * (PAD + 12.0) - w - COUNT_GAP;

    // The case: a rounded panel, lighter at the top, with a deep shadow under it.
    let (cx, cy, cw) = (PAD, header_height() + room, WIDTH - 2.0 * PAD);
    let ch = height - cy - footer_height() - room;
    soft_shadow(&mut img, cx, cy + 40.0, cw, ch, 45.0, 0.67, Some((cx, cy, cw, ch, CASE_R)));
    if strip_on {
        light_strip(&mut img, (cx, cy, cw, ch, CASE_R), &strip_colors(&rated));
    }
    let case = Some((cx, cy, cw, ch, CASE_R));
    for i in 0..(ch * SCALE).ceil() as usize {
        let t = i as f32 / (ch * SCALE);
        let color = if t < 0.4 { mix(CASE_TOP, CASE_MID, t / 0.4) } else { mix(CASE_MID, CASE_BOTTOM, (t - 0.4) / 0.6) };
        fill_rect(&mut img, cx, cy + i as f32 / SCALE, cw, 1.0 / SCALE, color, 1.0, case);
    }

    if shelves.is_empty() {
        let msg = "No rated games yet.";
        let w = measure(&fonts.soft, msg, 27.0);
        text(&mut img, &fonts.soft, msg, cx + (cw - w) / 2.0, cy + EMPTY_H / 2.0 + 10.0, 27.0, SOFT);
    }

    let mut y = cy;
    for s in &shelves {
        draw_shelf(&mut img, &fonts, s, covers, display, hours_on, cx, y, cw, case);
        y += s.total_height();
    }

    // A fine light rim round the case.
    ring(&mut img, (cx, cy, cw, ch, CASE_R), 2.0, WHITE, 0.25);

    let foot = height - BOTTOM - FOOT_SIZE * 0.3;
    text(&mut img, &fonts.soft, "Made with Game Tracker", PAD + 12.0, foot, FOOT_SIZE, SOFT);
    let w = measure(&fonts.soft, date, FOOT_SIZE);
    text(&mut img, &fonts.soft, date, WIDTH - PAD - 12.0 - w, foot, FOOT_SIZE, SOFT);
    Picture { image: img, title_room }
}

type Clip = Option<(f32, f32, f32, f32, f32)>;

/// One shelf: glow and lamp, the boxes centered, their reflection in the
/// edge, and the edge with the score in the middle.
#[allow(clippy::too_many_arguments)] // plain drawing call
fn draw_shelf(
    img: &mut RgbaImage,
    fonts: &Fonts,
    s: &Shelf,
    covers: &HashMap<i64, RgbaImage>,
    display: RatingDisplay,
    hours_on: bool,
    cx: f32,
    y: f32,
    cw: f32,
    case: Clip,
) {
    let total = s.total_height();
    let h = s.height;
    let color = color_of(s.rows[0][0].game);

    // Where each row starts, and each box in it.
    let mut tops = Vec::new();
    let mut top = y + shelf_top(s.score);
    for _ in &s.rows {
        tops.push(top);
        top += h + STRIP_H + ROW_GAP;
    }
    let xs: Vec<Vec<f32>> = s
        .rows
        .iter()
        .map(|row| {
            let mut x = cx + (cw - s.row_width(row)) / 2.0;
            row.iter()
                .map(|p| {
                    let at = x;
                    x += p.width(h) + p.gap(s.score, h);
                    at
                })
                .collect()
        })
        .collect();

    // A halo behind each box in its own color, as far out on every side.
    for (r, row) in s.rows.iter().enumerate() {
        for (p, &x) in row.iter().zip(&xs[r]) {
            halo(img, (x, tops[r], p.width(h), h), color_of(p.game), y, case);
        }
    }
    // A lamp above the middle of the shelf.
    ellipse_glow(img, (cx + cw / 2.0, y, cw / 2.0, total * 0.6), WHITE, 0.12, case, (y, total));

    let last = s.rows.len() - 1;
    for (r, row) in s.rows.iter().enumerate() {
        // Boxes go on their own layer first, so the reflection shows only them.
        let layer_top = tops[r] - shelf_top(s.score);
        let mut layer = RgbaImage::new(px(cw), px(shelf_top(s.score) + h));
        for (p, &x) in row.iter().zip(&xs[r]) {
            let (lx, ly) = (x - cx, tops[r] - layer_top);
            let hours = if hours_on { p.game.hours } else { None };
            if p.front {
                front_box(&mut layer, fonts, p.game, covers.get(&p.game.id), lx, ly, p.spine, h, hours);
            } else {
                side_box(&mut layer, fonts, p.game, lx, ly, p.spine, h, hours);
            }
        }
        let bottom = tops[r] + h;
        let below = if r < last { STRIP_H } else { s.edge };
        composite(img, &layer, cx, layer_top, case, bottom, below);
        if r < last {
            fill_rect(img, cx, bottom, cw, STRIP_H, WHITE, 0.08, case);
            fill_rect(img, cx, bottom, cw, 2.0, WHITE, 0.5, case);
        }
    }

    // The shelf edge: tinted glass in the best game's color with a bright top line.
    let top = y + total - s.edge;
    fill_rect(img, cx, top, cw, s.edge, WHITE, 0.11, case);
    for i in 0..(s.edge * SCALE).ceil() as usize {
        let t = i as f32 / (s.edge * SCALE);
        fill_rect(img, cx, top + i as f32 / SCALE, cw, 1.0 / SCALE, color, 0.4 + (0.11 - 0.4) * t, case);
    }
    fill_rect(img, cx, top, cw, 2.5, WHITE, 0.75, case);
    fill_rect(img, cx, top + s.edge - 2.0, cw, 2.0, WHITE, 0.125, case);
    let mid = top + s.edge / 2.0;
    match display {
        RatingDisplay::Stars => stars(img, s.score, cx + cw / 2.0, mid, 26.0, WHITE),
        RatingDisplay::Swords => sword(img, fonts, s.score, cx + cw / 2.0, mid),
        RatingDisplay::OutOfTen => {
            let size = s.edge * 0.66;
            let label = s.score.to_string();
            let w = measure(&fonts.heavy, &label, size);
            text(img, &fonts.heavy, &label, cx + (cw - w) / 2.0, mid + size * 0.36, size, WHITE);
        }
    }
}

/// Draws a score's sword and its name, centered together on (cx, cy).
fn sword(img: &mut RgbaImage, fonts: &Fonts, score: i64, cx: f32, cy: f32) {
    let (side, gap, size) = (56.0, 12.0, 31.0);
    let name = crate::swords::name(score);
    let left = cx - (side + gap + measure(&fonts.heavy, name, size)) / 2.0;
    if let Ok(art) = image::load_from_memory(crate::swords::big(score)) {
        // Shrunk with its colors weighted by opacity, or the see-through
        // pixels round it would leave a dark rim.
        let mut art = art.to_rgba32f();
        for p in art.pixels_mut() {
            let a = p.0[3];
            p.0[..3].iter_mut().for_each(|c| *c *= a);
        }
        let art = image::imageops::resize(&art, px(side), px(side), FilterType::Lanczos3);
        let (ox, oy) = ((left * SCALE).round() as i64, ((cy - side / 2.0) * SCALE).round() as i64);
        for (x, y, p) in art.enumerate_pixels() {
            let a = p.0[3].clamp(0.0, 1.0);
            if a > 0.0 {
                let color = [0, 1, 2].map(|i| (p.0[i] / a * 255.0).round().clamp(0.0, 255.0) as u8);
                blend(img, ox + x as i64, oy + y as i64, color, a);
            }
        }
    }
    text(img, &fonts.heavy, name, left + side + gap, cy + size * 0.36, size, WHITE);
}

/// Puts a layer of boxes on the picture, then its reflection upside down in
/// the `below` pixels under `line`: strongest at the line, gone by a fifth of
/// the layer's height, as in the app.
fn composite(img: &mut RgbaImage, layer: &RgbaImage, x: f32, y: f32, clip: Clip, line: f32, below: f32) {
    let (ox, oy) = ((x * SCALE).round() as i64, (y * SCALE).round() as i64);
    let clip = clip.map(|(a, b, c, d, e)| (a * SCALE, b * SCALE, c * SCALE, d * SCALE, e * SCALE));
    let cover = |dx: i64, dy: i64| clip.map_or(1.0, |c| rounded_coverage(dx as f32 + 0.5, dy as f32 + 0.5, c));
    for (lx, ly, p) in layer.enumerate_pixels() {
        if p.0[3] > 0 {
            let (dx, dy) = (ox + lx as i64, oy + ly as i64);
            blend(img, dx, dy, [p.0[0], p.0[1], p.0[2]], cover(dx, dy) * p.0[3] as f32 / 255.0);
        }
    }
    let line_px = (line * SCALE).round() as i64;
    let fade = layer.height() as f32 * 0.2;
    let reach = ((below * SCALE).round() as i64).min(fade as i64);
    for d in 0..reach {
        // Pixel row `d` under the line mirrors the row `d` above it.
        let src = line_px - 1 - d - oy;
        if src < 0 || src >= layer.height() as i64 {
            continue;
        }
        let strength = 0.44 * (1.0 - d as f32 / fade);
        for lx in 0..layer.width() {
            let p = layer.get_pixel(lx, src as u32);
            if p.0[3] > 0 {
                let (dx, dy) = (ox + lx as i64, line_px + d);
                blend(img, dx, dy, [p.0[0], p.0[1], p.0[2]], strength * cover(dx, dy) * p.0[3] as f32 / 255.0);
            }
        }
    }
}

/// A box facing out: a shaded spine in the game's color with its hours, then
/// the cover with a glassy shine, and the 100% seal on top.
#[allow(clippy::too_many_arguments)] // plain drawing call: game, position, sizes
fn front_box(
    img: &mut RgbaImage,
    fonts: &Fonts,
    game: &Game,
    cover: Option<&RgbaImage>,
    x: f32,
    y: f32,
    spine: f32,
    height: f32,
    hours: Option<f64>,
) {
    let w = cover_w(height);
    soft_shadow(img, x + height * 0.03, y + height * 0.03, spine + w, height, height * 0.02, 0.67, None);

    let (bg, ink) = spine_colors(game);
    // The spine's far edge is a touch shorter, so the box seems to turn away.
    let cols = (spine * SCALE).ceil() as usize;
    for i in 0..cols {
        let t = (i as f32 + 0.5) / (spine * SCALE);
        let (top, bottom) = (height * 0.03 * (1.0 - t), height * 0.015 * (1.0 - t));
        let cx = x + i as f32 / SCALE;
        fill_rect(img, cx, y + top, 1.0 / SCALE, height - top - bottom, spine_shade(bg, t), 1.0, None);
    }
    if let Some(h) = hours {
        let size = (spine * 0.56).min(height * 0.12);
        vertical_text(img, &fonts.bold, &spine_hours(h), x + spine / 2.0, y + height / 2.0, size, ink);
    }

    let ax = x + spine;
    let r = height * 0.05;
    match cover {
        Some(art) => {
            let art = if art.height() == px(height) {
                art.clone()
            } else {
                image::imageops::resize(art, px(w), px(height), FilterType::CatmullRom)
            };
            paste_rounded(img, &art, ax, y, r);
        }
        None => {
            let ink = if ink == WHITE { WHITE } else { BLACK };
            // Square on the spine side, rounded on the open side.
            fill_rect(img, ax, y, w, height, bg, 1.0, Some((ax - r, y, w + r, height, r)));
            let size = (height * 0.085).clamp(13.0, 22.0);
            let lines = wrap(&fonts.bold, &game.title, size, w - size, 6);
            let mut ty = y + size * 0.8 + size;
            for line in lines {
                text(img, &fonts.bold, &line, ax + size / 2.0, ty, size, ink);
                ty += size * 1.2;
            }
        }
    }
    shine(img, ax, y, w, height, r);

    if game.completed_100 {
        let d = height * 0.24;
        seal(img, fonts, ax + w + d * 0.2 - d, y - d * 0.24, d);
    }
}

/// A box turned spine out: its title up the spine, hours at the foot, and a
/// small gold seal at the top when it was finished 100%.
#[allow(clippy::too_many_arguments)]
fn side_box(img: &mut RgbaImage, fonts: &Fonts, game: &Game, x: f32, y: f32, w: f32, height: f32, hours: Option<f64>) {
    let k = height / APP_H;
    soft_shadow(img, x + 3.0 * k, y + 5.0 * k, w, height, 4.0 * k, 0.53, None);
    let (bg, ink) = spine_colors(game);
    for i in 0..(w * SCALE).ceil() as usize {
        let t = (i as f32 + 0.5) / (w * SCALE);
        // Dark, a light stripe, then dark again: a rounded spine.
        let (shade, a) = if t < 0.22 {
            (mix(BLACK, WHITE, t / 0.22), 0.33 + (0.2 - 0.33) * t / 0.22)
        } else if t < 0.5 {
            (WHITE, 0.2 * (1.0 - (t - 0.22) / 0.28))
        } else {
            (BLACK, 0.27 * (t - 0.5) / 0.5)
        };
        let col = mix(bg, shade, a);
        fill_rect(img, x + i as f32 / SCALE, y, 1.0 / SCALE, height, col, 1.0, None);
    }
    let mut start = y + 12.0 * k;
    if game.completed_100 {
        let d = (w - 8.0 * k).min(26.0 * k);
        seal_plain(img, x + (w - d) / 2.0, start, d);
        start += d + 6.0 * k;
    }
    let mut end = y + height - 12.0 * k;
    if let Some(h) = hours {
        let size = (w * 0.34).clamp(9.0, 15.0);
        let label = spine_hours(h);
        let len = measure(&fonts.bold, &label, size);
        vertical_text(img, &fonts.bold, &label, x + w / 2.0, end - len / 2.0, size, ink);
        end -= len + 10.0 * k;
    }
    // One line when the name fits, else two smaller ones side by side.
    let room = end - start;
    let mut size = (w * 0.42).clamp(9.0, 17.0);
    let mut lines = vec![game.title.clone()];
    if measure(&fonts.bold, &game.title, size) > room {
        size = size.min(w * 0.4);
        let smallest = size * 0.78;
        lines = wrap(&fonts.bold, &game.title, size, room, 2);
        while size > smallest && lines.iter().any(|l| l.ends_with('…') || measure(&fonts.bold, l, size) > room) {
            size *= 0.94;
            lines = wrap(&fonts.bold, &game.title, size, room, 2);
        }
    }
    let lines: Vec<String> = lines.iter().map(|l| fit(&fonts.bold, l, size, room)).collect();
    let longest = lines.iter().map(|l| measure(&fonts.bold, l, size)).fold(0.0, f32::max);
    let gap = size * 1.12;
    let first = x + (w - gap * (lines.len() - 1) as f32) / 2.0;
    for (i, line) in lines.iter().enumerate() {
        // Reads upward, so every line starts at the same height near the foot.
        let len = measure(&fonts.bold, line, size);
        vertical_text(img, &fonts.bold, line, first + gap * i as f32, start + longest - len / 2.0, size, ink);
    }
}

/// The spine color and its ink, as the app picks them.
fn spine_colors(game: &Game) -> ([u8; 3], [u8; 3]) {
    let (bg, ink) = crate::cover_color::spine(game.cover_color.as_deref().unwrap_or(NEUTRAL));
    (hex(&bg), if ink == "#ffffff" { WHITE } else { [0x1a, 0x12, 0x06] })
}

/// A spine's shading across its width: dark at the far edge, a light band
/// near the cover, then a thin dark line where it meets the cover.
fn spine_shade(bg: [u8; 3], t: f32) -> [u8; 3] {
    if t < 0.45 {
        mix(bg, BLACK, 0.44 * (1.0 - t / 0.45))
    } else if t < 0.88 {
        mix(bg, WHITE, 0.2 * (t - 0.45) / 0.43)
    } else {
        let u = (t - 0.88) / 0.12;
        mix(mix(bg, WHITE, 0.2 * (1.0 - u)), BLACK, 0.27 * u)
    }
}

/// Glass on a cover: a fine light rim, a bright inner edge by the spine and
/// a sheen across the top left corner.
fn shine(img: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, r: f32) {
    let s = SCALE;
    let shape = ((x - r) * s, y * s, (w + r) * s, h * s, r * s);
    let (sin, cos) = (115f32.to_radians().sin(), 115f32.to_radians().cos());
    let len = w * sin.abs() + h * cos.abs();
    for dy in (y * s).floor() as i64..((y + h) * s).ceil() as i64 {
        for dx in (x * s).floor() as i64..((x + w) * s).ceil() as i64 {
            let (fx, fy) = (dx as f32 + 0.5, dy as f32 + 0.5);
            let cov = rounded_coverage(fx, fy, shape);
            if cov <= 0.0 {
                continue;
            }
            let (lx, ly) = (fx / s - x, fy / s - y);
            // Distance in from the edge of the rounded shape (in logical pixels).
            let inset = (-(rounded_distance(fx, fy, shape)) / s).min(lx);
            let mut a = if inset < 1.0 { 0.22 } else { 0.0 };
            if lx < 4.5 {
                a += 0.25 * (1.0 - lx / 4.5);
            }
            let p = ((lx - w / 2.0) * sin - (ly - h / 2.0) * cos) / len + 0.5;
            if p < 0.28 {
                a += 0.22 * (1.0 - p / 0.28);
            }
            blend(img, dx, dy, WHITE, cov * a.min(0.6));
        }
    }
}

/// Glow in the shape of an ellipse, `(cx, cy, rx, ry)`, fading linearly to
/// nothing at its edge. Kept within the shelf's rows `bounds` = (top, height).
fn ellipse_glow(
    img: &mut RgbaImage,
    (cx, cy, rx, ry): (f32, f32, f32, f32),
    color: [u8; 3],
    alpha: f32,
    clip: Clip,
    (top, height): (f32, f32),
) {
    let s = SCALE;
    let clip = clip.map(|(a, b, c, d, e)| (a * s, b * s, c * s, d * s, e * s));
    let y0 = ((cy - ry).max(top) * s).floor() as i64;
    let y1 = ((cy + ry).min(top + height) * s).ceil() as i64;
    let x0 = ((cx - rx) * s).floor() as i64;
    let x1 = ((cx + rx) * s).ceil() as i64;
    for dy in y0..y1 {
        let ly = (dy as f32 + 0.5) / s;
        let ny = (ly - cy) / ry;
        for dx in x0..x1 {
            let nx = ((dx as f32 + 0.5) / s - cx) / rx;
            let d = (nx * nx + ny * ny).sqrt();
            if d >= 1.0 {
                continue;
            }
            let cov = clip.map_or(1.0, |c| rounded_coverage(dx as f32 + 0.5, dy as f32 + 0.5, c));
            blend(img, dx, dy, color, alpha * (1.0 - d) * cov);
        }
    }
}

/// Big soft patches of color behind the case, drawn small and scaled up.
fn ambient(img: &mut RgbaImage, colors: [[u8; 3]; 4]) {
    const SPOTS: [(f32, f32, f32, f32); 4] =
        [(0.18, 0.06, 0.60, 0.34), (0.84, 0.14, 0.55, 0.34), (0.06, 0.70, 0.60, 0.44), (0.94, 0.84, 0.60, 0.46)];
    let (w, h) = ((img.width() / 8).max(1), (img.height() / 8).max(1));
    let mut small = RgbaImage::from_pixel(w, h, Rgba([BG[0], BG[1], BG[2], 255]));
    for (x, y, p) in small.enumerate_pixels_mut() {
        let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
        let mut c = BG;
        // Later spots lie under earlier ones, as CSS stacks backgrounds.
        for (&(sx, sy, rx, ry), &color) in SPOTS.iter().zip(&colors).rev() {
            let d = (((u - sx) / rx).powi(2) + ((v - sy) / ry).powi(2)).sqrt();
            if d < 1.0 {
                c = mix(c, color, 0.55 * (1.0 - d));
            }
        }
        *p = Rgba([c[0], c[1], c[2], 255]);
    }
    stretch(&small, img);
}

/// Scales `small` up to fill `img` with a smooth blend between pixels.
fn stretch(small: &RgbaImage, img: &mut RgbaImage) {
    // For each output pixel along one side: the two source pixels and how far between them.
    let steps = |from: u32, to: u32| -> Vec<(u32, u32, f32)> {
        (0..to)
            .map(|i| {
                let at = ((i as f32 + 0.5) * from as f32 / to as f32 - 0.5).clamp(0.0, (from - 1) as f32);
                let a = at as u32;
                (a, (a + 1).min(from - 1), at.fract())
            })
            .collect()
    };
    let across = steps(small.width(), img.width());
    let down = steps(small.height(), img.height());
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let mut line = vec![[0.0f32; 3]; small.width() as usize];
    for (row, &(y0, y1, ty)) in img.rows_mut().zip(&down) {
        for (x, c) in line.iter_mut().enumerate() {
            let (a, b) = (small.get_pixel(x as u32, y0).0, small.get_pixel(x as u32, y1).0);
            *c = [0, 1, 2].map(|i| lerp(a[i] as f32, b[i] as f32, ty));
        }
        for (p, &(x0, x1, tx)) in row.zip(&across) {
            let (a, b) = (line[x0 as usize], line[x1 as usize]);
            let [r, g, b] = [0, 1, 2].map(|i| (lerp(a[i], b[i], tx) + 0.5) as u8);
            *p = Rgba([r, g, b, 255]);
        }
    }
}

/// Light in a box's color round the box `(x, y, w, h)`, the same distance out
/// on every side. It ends at the shelf the box stands on, and at `top`.
fn halo(img: &mut RgbaImage, (x, y, w, h): (f32, f32, f32, f32), color: [u8; 3], top: f32, case: Clip) {
    let s = SCALE;
    // The app's halo, for a box of its tallest size, scaled to this one.
    let k = h / 190.0;
    let grow = 4.0 * k;
    let area = (x - grow, y - grow, w + 2.0 * grow, h + 2.0 * grow);
    let case = case.map(|(a, b, c, d, e)| (a * s, b * s, c * s, d * s, e * s));
    let rows = (top * s).round() as i64..((y + h) * s).round() as i64;
    blurred_rect(img, area, 17.0 * k, color, |dx, dy| {
        if !rows.contains(&dy) {
            return 0.0;
        }
        0.6 * case.map_or(1.0, |c| rounded_coverage(dx as f32 + 0.5, dy as f32 + 0.5, c))
    });
}

/// The light strip round the case: a bright tube with a soft glow, in colors
/// taken from the games. Draw it after the case's shadow and before the case.
fn light_strip(img: &mut RgbaImage, (x, y, w, h, r): (f32, f32, f32, f32, f32), colors: &[[u8; 3]]) {
    let s = SCALE;
    let shape = (x * s, y * s, w * s, h * s, r * s);
    let (mx, my) = ((x + w / 2.0) * s, (y + h / 2.0) * s);
    let wheel = color_wheel(colors);
    let glow: Vec<[u8; 3]> = wheel.iter().map(|&c| vivid(c, 1.5, 1.25)).collect();
    let tube: Vec<[u8; 3]> = wheel.iter().map(|&c| vivid(c, 1.35, 1.5)).collect();
    // Clear of the corners, everything between the sides is under the case.
    let (inner_x, inner_y) = (((x + 1.0) * s) as i64..((x + w - 1.0) * s) as i64, ((y + r) * s) as i64..((y + h - r) * s) as i64);
    for dy in 0..img.height() as i64 {
        let beside = inner_y.contains(&dy);
        let mut dx = 0;
        while dx < img.width() as i64 {
            if beside && inner_x.contains(&dx) {
                dx = inner_x.end;
                continue;
            }
            let (fx, fy) = (dx as f32 + 0.5, dy as f32 + 0.5);
            let out = rounded_distance(fx, fy, shape) / s;
            if out > -1.0 {
                // Angle clockwise from the top left, as a share of the full turn.
                let turn = ((fx - mx).atan2(my - fy) / std::f32::consts::TAU + 40.0 / 360.0).rem_euclid(1.0);
                let at = (turn * wheel.len() as f32) as usize % wheel.len();
                // The glow: the tube's shape, 25 px larger and blurred.
                blend(img, dx, dy, glow[at], 0.85 * 0.5 * (1.0 - erf((out - 25.5) / (19.5 * std::f32::consts::SQRT_2))));
                // The tube: a dark gap at the case, color, and a white hot core.
                let edge = ((TUBE - out) * s + 0.5).clamp(0.0, 1.0);
                if edge > 0.0 {
                    let core = 0.88 * smooth(4.2, 6.0, out) * (1.0 - smooth(8.0, 9.8, out));
                    let rim = 0.4 * smooth(9.0, TUBE, out);
                    let lit = mix(tube[at], WHITE, core.max(rim));
                    let gap = ((2.25 - out) * s + 0.5).clamp(0.0, 1.0);
                    blend(img, dx, dy, mix(lit, BG, gap), edge);
                }
            }
            dx += 1;
        }
    }
}

/// Up to nine clearly different colors from the best games, in rainbow order,
/// starting with the color of the best one.
fn strip_colors(ranked: &[&Game]) -> Vec<[u8; 3]> {
    let mut picked: Vec<(f32, [u8; 3])> = Vec::new();
    for game in ranked {
        let color = color_of(game);
        let (hue, strength) = hue_and_strength(color);
        let apart = |other: f32| ((hue - other + 180.0).rem_euclid(360.0) - 180.0).abs();
        if strength >= 0.45 && picked.iter().all(|p| apart(p.0) >= 25.0) {
            picked.push((hue, color));
        }
        if picked.len() == 9 {
            break;
        }
    }
    let Some(&(first, _)) = picked.first() else { return vec![[0xC9, 0xC5, 0xD6]] };
    picked.sort_by(|a, b| (a.0 - first).rem_euclid(360.0).total_cmp(&(b.0 - first).rem_euclid(360.0)));
    picked.into_iter().map(|p| p.1).collect()
}

/// Hue in degrees, and saturation (HSL) from 0 to 1.
fn hue_and_strength(c: [u8; 3]) -> (f32, f32) {
    let [r, g, b] = c.map(|v| v as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    if d < 0.001 {
        return (0.0, 0.0);
    }
    let sector = if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    (sector * 60.0, d / (1.0 - (max + min - 1.0).abs()))
}

/// The colors blended into a full circle, back to the first at the end.
fn color_wheel(colors: &[[u8; 3]]) -> Vec<[u8; 3]> {
    const STEPS: usize = 2048;
    (0..STEPS)
        .map(|i| {
            let at = i as f32 / STEPS as f32 * colors.len() as f32;
            let a = at as usize;
            mix(colors[a % colors.len()], colors[(a + 1) % colors.len()], at.fract())
        })
        .collect()
}

/// A stronger, brighter version of a color, as CSS's saturate() and brightness().
fn vivid(c: [u8; 3], saturate: f32, brightness: f32) -> [u8; 3] {
    let gray = 0.213 * c[0] as f32 + 0.715 * c[1] as f32 + 0.072 * c[2] as f32;
    c.map(|v| ((gray + (v as f32 - gray) * saturate).clamp(0.0, 255.0) * brightness).min(255.0).round() as u8)
}

/// 0 below `from`, 1 above `to`, and a smooth step between.
fn smooth(from: f32, to: f32, v: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A blurred shadow of a rectangle (Gaussian, standard deviation `sigma`).
/// Skips what an opaque rounded rectangle drawn later will cover (`hidden`).
#[allow(clippy::too_many_arguments)]
fn soft_shadow(img: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, sigma: f32, alpha: f32, hidden: Clip) {
    // The part of each line that is surely covered: clear of the corners and edges.
    let hidden = hidden.map(|(hx, hy, hw, hh, r)| {
        let i = |v: f32| (v * SCALE) as i64;
        (i(hx + 1.0)..i(hx + hw - 1.0), i(hy + r)..i(hy + hh - r))
    });
    blurred_rect(img, (x, y, w, h), sigma, BLACK, |dx, dy| match &hidden {
        Some((cols, rows)) if rows.contains(&dy) && cols.contains(&dx) => 0.0,
        _ => alpha,
    });
}

/// A rectangle of one color, blurred. `alpha` says how strong it is at each
/// device pixel.
fn blurred_rect(
    img: &mut RgbaImage,
    (x, y, w, h): (f32, f32, f32, f32),
    sigma: f32,
    color: [u8; 3],
    alpha: impl Fn(i64, i64) -> f32,
) {
    let s = SCALE;
    let reach = sigma * 3.0;
    let k = 1.0 / (sigma * std::f32::consts::SQRT_2);
    let along = |p: f32, a: f32, b: f32| 0.5 * (erf((p - a) * k) - erf((p - b) * k));
    let x0 = ((x - reach) * s).floor() as i64;
    let cols: Vec<f32> = (x0..((x + w + reach) * s).ceil() as i64)
        .map(|dx| along((dx as f32 + 0.5) / s, x, x + w))
        .collect();
    for dy in ((y - reach) * s).floor() as i64..((y + h + reach) * s).ceil() as i64 {
        let ay = along((dy as f32 + 0.5) / s, y, y + h);
        if ay < 0.002 {
            continue;
        }
        for (i, ax) in cols.iter().enumerate() {
            let dx = x0 + i as i64;
            let a = alpha(dx, dy);
            if a > 0.0 {
                blend(img, dx, dy, color, a * ax * ay);
            }
        }
    }
}

/// Error function, close enough for shadows (Abramowitz and Stegun 7.1.26).
fn erf(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let y = 1.0 - (((((1.061_405_4 * t - 1.453_152_1) * t) + 1.421_413_7) * t - 0.284_496_74) * t + 0.254_829_6) * t * (-x * x).exp();
    if x < 0.0 { -y } else { y }
}

/// A thin line just inside a rounded rectangle.
fn ring(img: &mut RgbaImage, (x, y, w, h, r): (f32, f32, f32, f32, f32), width: f32, color: [u8; 3], alpha: f32) {
    let s = SCALE;
    let outer = (x * s, y * s, w * s, h * s, r * s);
    let inner = ((x + width) * s, (y + width) * s, (w - 2.0 * width) * s, (h - 2.0 * width) * s, (r - width) * s);
    let band = (width * s).ceil() as i64 + 1;
    let (x0, y0, x1, y1) = ((x * s) as i64, (y * s) as i64, ((x + w) * s).ceil() as i64, ((y + h) * s).ceil() as i64);
    let corner = (r * s).ceil() as i64 + 2;
    for dy in y0..y1 {
        let near_y = dy < y0 + corner || dy >= y1 - corner;
        for dx in x0..x1 {
            let near_x = dx < x0 + band || dx >= x1 - band;
            if !(near_y || near_x || dy < y0 + band || dy >= y1 - band) {
                continue;
            }
            let (fx, fy) = (dx as f32 + 0.5, dy as f32 + 0.5);
            let cov = rounded_coverage(fx, fy, outer) - rounded_coverage(fx, fy, inner);
            if cov > 0.0 {
                blend(img, dx, dy, color, alpha * cov);
            }
        }
    }
}

/// The round gold 100% seal: a conic gradient of light and deep golds,
/// with "100%" on it and a small shadow.
fn seal(img: &mut RgbaImage, fonts: &Fonts, x: f32, y: f32, d: f32) {
    let (cx, cy, r) = (x + d / 2.0, y + d / 2.0, d / 2.0);
    // Shadow, 3px down and soft.
    for dy in ((y - 4.0) * SCALE) as i64..((y + d + 10.0) * SCALE) as i64 {
        for dx in ((x - 6.0) * SCALE) as i64..((x + d + 6.0) * SCALE) as i64 {
            let (fx, fy) = ((dx as f32 + 0.5) / SCALE - cx, (dy as f32 + 0.5) / SCALE - cy - 3.0);
            let dist = (fx * fx + fy * fy).sqrt() - r;
            if dist < 8.0 {
                blend(img, dx, dy, BLACK, 0.44 * (1.0 - (dist + 2.0) / 10.0).clamp(0.0, 1.0));
            }
        }
    }
    seal_plain(img, x, y, d);
    let size = d * 0.27;
    let w = measure(&fonts.heavy, "100%", size);
    text(img, &fonts.heavy, "100%", cx - w / 2.0, cy + size * 0.36, size, SEAL_INK);
}

fn seal_plain(img: &mut RgbaImage, x: f32, y: f32, d: f32) {
    const STOPS: [[u8; 3]; 7] = [
        [0xFF, 0xE9, 0xA3],
        [0xF0, 0xAC, 0x2E],
        [0xFF, 0xF3, 0xC4],
        [0xE7, 0x9C, 0x1C],
        [0xFF, 0xE0, 0x8A],
        [0xF4, 0xB7, 0x3D],
        [0xFF, 0xE9, 0xA3],
    ];
    let (cx, cy, r) = ((x + d / 2.0) * SCALE, (y + d / 2.0) * SCALE, d / 2.0 * SCALE);
    for dy in (y * SCALE).floor() as i64..((y + d) * SCALE).ceil() as i64 {
        for dx in (x * SCALE).floor() as i64..((x + d) * SCALE).ceil() as i64 {
            let (fx, fy) = (dx as f32 + 0.5 - cx, dy as f32 + 0.5 - cy);
            let dist = (fx * fx + fy * fy).sqrt();
            let cov = (r - dist + 0.5).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            // Angle clockwise from the top, starting 30 degrees round (20, turned 10 more).
            let turn = (fx.atan2(-fy).to_degrees() - 30.0).rem_euclid(360.0) / 60.0;
            let i = (turn.floor() as usize).min(5);
            let mut c = mix(STOPS[i], STOPS[i + 1], turn - i as f32);
            // A faint light rim.
            if dist > r - 0.06 * d * SCALE {
                c = mix(c, WHITE, 0.4);
            }
            blend(img, dx, dy, c, cov);
        }
    }
}

/// Cuts text to fit `width`, ending in "…" when it had to be cut.
fn fit(face: &Face, s: &str, size: f32, width: f32) -> String {
    if measure(face, s, size) <= width {
        return s.to_string();
    }
    let mut out: String = s.to_string();
    while !out.is_empty() && measure(face, &format!("{}…", out.trim_end()), size) > width {
        out.pop();
    }
    if out.is_empty() { String::new() } else { format!("{}…", out.trim_end()) }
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
    if alpha >= 1.0 {
        *p = Rgba([color[0], color[1], color[2], 255]);
        return;
    }
    let a = alpha;
    // Paints over what is there, also on a see-through layer.
    let below = p.0[3] as f32 / 255.0;
    let out = a + below * (1.0 - a);
    for (channel, target) in p.0.iter_mut().zip(color) {
        *channel = ((target as f32 * a + *channel as f32 * below * (1.0 - a)) / out).round() as u8;
    }
    p.0[3] = (out * 255.0).round() as u8;
}

/// Signed distance from the device pixel (px, py) to the edge of a rounded
/// rectangle: negative inside.
fn rounded_distance(px_: f32, py: f32, (x, y, w, h, r): (f32, f32, f32, f32, f32)) -> f32 {
    let cx = px_.clamp(x + r, x + w - r);
    let cy = py.clamp(y + r, y + h - r);
    let outside = ((px_ - cx).powi(2) + (py - cy).powi(2)).sqrt() - r;
    if outside > -r {
        outside
    } else {
        // Deep inside: the distance to the nearest straight side.
        -(px_ - x).min(x + w - px_).min(py - y).min(y + h - py)
    }
}

/// How much of the device pixel (px, py) lies inside a rounded rectangle.
fn rounded_coverage(px_: f32, py: f32, shape: (f32, f32, f32, f32, f32)) -> f32 {
    let (x, y, w, h, r) = shape;
    // Clear of the corners and edges: no need for the distance.
    if px_ >= x + 0.5 && px_ <= x + w - 0.5 && py >= y + r && py <= y + h - r {
        return 1.0;
    }
    (0.5 - rounded_distance(px_, py, shape)).clamp(0.0, 1.0)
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
    // Rounded on the right only: the left edge meets the spine, square like a real case.
    let shape = (ox as f32 - r * SCALE, oy as f32, art.width() as f32 + r * SCALE, art.height() as f32, r * SCALE);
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

    fn render(ranked: &[Game], covers: &HashMap<i64, RgbaImage>, display: RatingDisplay, date: &str, hours_on: bool, strip_on: bool) -> RgbaImage {
        super::render(ranked, covers, display, date, hours_on, strip_on).titled("")
    }

    #[test]
    fn titles_fit_beside_the_game_count() {
        let games = vec![game(1, "Celeste", 10, false), game(2, "Hades", 9, false)];
        let picture = super::render(&games, &HashMap::new(), RatingDisplay::OutOfTen, "", true, false);
        let (packed, room) = (picture.pack().unwrap(), picture.title_room);
        assert_eq!(packed.titled("  ").unwrap(), packed.titled(DEFAULT_TITLE).unwrap());
        assert_eq!(title_line(" Hall of fame ", room), ("Hall of fame".to_string(), TITLE_SIZE));
        let heavy = Face::new(900.0);
        for title in ["The games I will never stop talking on".to_string(), "W".repeat(40)] {
            let (line, size) = title_line(&title, room);
            assert!((TITLE_SIZE * 0.5..TITLE_SIZE).contains(&size));
            assert!(measure(&heavy, &line, size) <= room + 1.0);
            // Nothing right of its room changes, where the game count is.
            let (img, right) = (packed.titled(&title).unwrap(), px(PAD + 12.0 + room) + 4);
            for y in 0..px(header_height()) {
                for x in right..img.width() {
                    assert_eq!(img.get_pixel(x, y), picture.image.get_pixel(x, y));
                }
            }
        }
        assert!(title_line(&"W".repeat(80), room).0.ends_with('…'));
    }

    #[test]
    fn size_is_known_before_drawing() {
        let games: Vec<Game> = (0..30).map(|i| game(i, "Hades", 10 - i % 4, false)).collect();
        let (numbers, swords) = (RatingDisplay::OutOfTen, RatingDisplay::Swords);
        for (display, hours_on, strip_on) in [(numbers, true, true), (numbers, false, false), (swords, true, false), (swords, false, true)] {
            let img = render(&games, &HashMap::new(), display, "", hours_on, strip_on);
            assert_eq!(ratio(&games, display, hours_on, strip_on), img.width() as f64 / img.height() as f64);
        }
    }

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
            ttb_count: None,
            my_estimate: None,
            hours_from: Default::default(),
            steam_appid: None,
            steam_minutes: None,
            created_at: String::new(),
            updated_at: String::new(),
            cover_color: None,
        }
    }

    fn shelf_y(shelves: &[Shelf], index: usize) -> f32 {
        header_height() + shelves[..index].iter().map(Shelf::total_height).sum::<f32>()
    }

    #[test]
    fn renders_one_shelf_per_used_score() {
        let games = vec![game(1, "Hollow Knight", 10, true), game(2, "Celeste", 10, false), game(3, "Elden Ring", 9, false)];
        let img = render(&games, &HashMap::new(), RatingDisplay::OutOfTen, "Dec 22, 2026", true, false);
        assert_eq!(img.width(), px(WIDTH));
        // Header, a 10 shelf and a 9 shelf with one row each, footer.
        let shelves = shelf_top(10) + shelf_top(9) + 2.0 * edge_height(RatingDisplay::OutOfTen) + box_height(10) + box_height(9);
        assert_eq!(img.height(), px(header_height() + shelves + footer_height()));
        assert!(to_png(&img).unwrap().starts_with(b"\x89PNG"));
    }

    #[test]
    fn few_games_still_get_a_full_shelf_each() {
        let games = vec![game(1, "A", 4, false), game(2, "B", 3, false), game(3, "C", 3, false)];
        let shelves = layout(&games, RatingDisplay::OutOfTen, false);
        assert_eq!(shelves.iter().map(|s| s.score).collect::<Vec<_>>(), [4, 3]);
        assert!(shelves.iter().all(|s| s.rows.len() == 1));
    }

    #[test]
    fn boxes_stand_in_the_middle_of_the_shelf() {
        let mut g = game(1, "Celeste", 7, false);
        g.cover_color = Some("#e04040".into());
        let img = render(std::slice::from_ref(&g), &HashMap::new(), RatingDisplay::OutOfTen, "", false, false);
        let shelves = layout(std::slice::from_ref(&g), RatingDisplay::OutOfTen, false);
        // Find the box's red across a line through the middle of the box.
        let y = px(shelf_y(&shelves, 0) + shelf_top(7) + box_height(7) / 2.0);
        let red: Vec<u32> = (0..img.width()).filter(|&x| {
            let p = img.get_pixel(x, y).0;
            p[0] > 150 && p[1] < 110
        }).collect();
        let (left, right) = (*red.first().unwrap() as f32, *red.last().unwrap() as f32);
        let middle = (left + right) / 2.0 / SCALE;
        assert!((middle - WIDTH / 2.0).abs() < 8.0, "box centered at {middle}");
    }

    #[test]
    fn a_crowded_shelf_turns_spines_out_then_adds_a_row() {
        let all: Vec<Game> = (0..60).map(|i| game(i, "Game", 6, false)).collect();
        let crowd = |n: usize| layout(&all[..n], RatingDisplay::OutOfTen, true).remove(0);
        let few = crowd(5);
        assert_eq!(few.rows.len(), 1);
        assert!(few.rows[0].iter().all(|p| p.front));
        let more = crowd(12);
        assert_eq!(more.rows.len(), 1);
        assert!(more.rows[0][..3].iter().all(|p| p.front));
        assert!(more.rows[0].iter().any(|p| !p.front));
        let lots = crowd(60);
        assert!(lots.rows.len() >= 2);
        for s in [few, more, lots] {
            for row in &s.rows {
                assert!(s.row_width(row) <= shelf_room() + 0.5);
            }
        }
    }

    #[test]
    fn hours_are_printed_on_spines() {
        let mut g = game(1, "Persona", 10, false);
        g.hours = Some(118.0);
        g.cover_color = Some("#af101c".into());
        let shelves = layout(std::slice::from_ref(&g), RatingDisplay::OutOfTen, true);
        let s = &shelves[0];
        let spine = s.rows[0][0].spine;
        let (x0, y0) = (px(PAD + (WIDTH - 2.0 * PAD - s.row_width(&s.rows[0])) / 2.0), px(shelf_y(&shelves, 0) + shelf_top(10)));
        let on = render(std::slice::from_ref(&g), &HashMap::new(), RatingDisplay::OutOfTen, "", true, false);
        let light = (0..px(spine))
            .flat_map(|dx| (0..px(box_height(10))).map(move |dy| (x0 + dx, y0 + dy)))
            .filter(|&(x, y)| on.get_pixel(x, y).0[1] > 200)
            .count();
        // White text on the red spine.
        assert!(light > 100, "{light}");
        assert_eq!(spine_hours(118.0), "118 h");
        assert_eq!(spine_hours(7.5), "7.5 h");
        assert_eq!(spine_hours(7.0), "7 h");
    }

    #[test]
    fn hours_make_spines_thicker() {
        let mut long = game(1, "Persona", 8, false);
        long.hours = Some(100.0);
        assert!(layout(std::slice::from_ref(&long), RatingDisplay::OutOfTen, true)[0].rows[0][0].spine > layout(&[long], RatingDisplay::OutOfTen, false)[0].rows[0][0].spine);
    }

    #[test]
    fn long_titles_wrap_and_truncate() {
        let fonts = Fonts::load();
        let lines = wrap(&fonts.bold, "The Legend of Zelda Tears of the Kingdom Collector's Deluxe Edition", 13.0, 98.0, 4);
        assert_eq!(lines.len(), 4);
        assert!(lines[3].ends_with('…'));
        let cut = fit(&fonts.bold, "The Legend of Zelda Tears of the Kingdom", 13.0, 80.0);
        assert!(cut.ends_with('…') && measure(&fonts.bold, &cut, 13.0) <= 80.0);
    }

    #[test]
    fn stretching_blends_smoothly_and_keeps_flat_color() {
        let mut small = RgbaImage::from_pixel(2, 1, Rgba([0, 40, 80, 255]));
        small.put_pixel(1, 0, Rgba([200, 40, 80, 255]));
        let mut big = RgbaImage::new(16, 8);
        stretch(&small, &mut big);
        let reds: Vec<u8> = (0..16).map(|x| big.get_pixel(x, 3).0[0]).collect();
        assert_eq!((reds[0], reds[15]), (0, 200));
        assert!(reds.windows(2).all(|w| w[0] <= w[1] && w[1] - w[0] <= 26), "{reds:?}");
        assert!(big.pixels().all(|p| p.0[1..] == [40, 80, 255]));
    }

    #[test]
    fn the_hidden_part_of_a_shadow_is_all_that_is_skipped() {
        let (shadow, case) = ((20.0, 40.0, 100.0, 80.0), (20.0, 20.0, 100.0, 80.0, 16.0));
        let draw = |hidden| {
            let mut img = RgbaImage::from_pixel(280, 280, Rgba([200, 200, 200, 255]));
            let (x, y, w, h) = shadow;
            soft_shadow(&mut img, x, y, w, h, 8.0, 0.67, hidden);
            fill_rect(&mut img, case.0, case.1, case.2, case.3, [30, 30, 30], 1.0, Some(case));
            img
        };
        assert!(draw(Some(case)) == draw(None));
    }

    #[test]
    fn a_halo_is_centered_on_its_box_and_stays_close() {
        let mut img = RgbaImage::from_pixel(px(400.0), px(300.0), Rgba([0, 0, 0, 255]));
        let (x, y, w, h) = (150.0, 80.0, 100.0, 190.0);
        halo(&mut img, (x, y, w, h), WHITE, 20.0, None);
        let at = |x: f32, y: f32| img.get_pixel(px(x), px(y)).0[0] as i32;
        for d in [5.0, 15.0, 30.0] {
            assert!((at(x - d, y + 60.0) - at(x + w + d - 0.5, y + 60.0)).abs() <= 1, "left and right at {d}");
            assert!((at(x - d, y + 90.0) - at(x + 50.0, y - d)).abs() <= 6, "side and top at {d}");
        }
        assert!(at(x - 5.0, y + 60.0) > 40);
        // Nothing far out, and nothing under the shelf line.
        assert!(at(x - 50.0, y + 60.0) <= 2);
        assert_eq!(at(x + 50.0, y + h + 2.0), 0);
    }

    #[test]
    fn the_light_strip_adds_only_its_own_room() {
        let games = vec![game(1, "Celeste", 10, false), game(2, "Hades", 9, false)];
        let draw = |strip| render(&games, &HashMap::new(), RatingDisplay::OutOfTen, "", true, strip);
        let (off, on) = (draw(false), draw(true));
        assert_eq!(on.height(), off.height() + px(2.0 * STRIP_ROOM));
        // The cabinet inside is the same picture, moved down.
        let (x, y) = (px(PAD + 100.0), px(header_height() + 60.0));
        for i in 0..px(300.0) {
            assert_eq!(off.get_pixel(x + i, y), on.get_pixel(x + i, y + px(STRIP_ROOM)));
        }
    }

    #[test]
    fn strip_colors_are_clearly_different() {
        let with = |colors: &[&str]| -> Vec<Game> {
            colors.iter().enumerate().map(|(i, c)| Game { cover_color: Some(c.to_string()), ..game(i as i64, "Game", 8, false) }).collect()
        };
        let pick = |games: &[Game]| strip_colors(&games.iter().collect::<Vec<_>>());
        // Two close reds count once, and the best game's color leads.
        assert_eq!(pick(&with(&["#d02020", "#d03020", "#2050d0"])), [[0xD0, 0x20, 0x20], [0x20, 0x50, 0xD0]]);
        assert_eq!(pick(&with(&["#808080", "#8a8792"])), [[0xC9, 0xC5, 0xD6]]);
        assert_eq!(pick(&[]), [[0xC9, 0xC5, 0xD6]]);
        let rainbow: Vec<String> = (0..24).map(|i| {
            let f = |shift: f32| (((i as f32 * 15.0 + shift).to_radians().cos() * 0.5 + 0.5) * 255.0) as u8;
            format!("#{:02x}{:02x}{:02x}", f(0.0), f(240.0), f(120.0))
        }).collect();
        assert!(pick(&with(&rainbow.iter().map(String::as_str).collect::<Vec<_>>())).len() <= 9);
    }

    #[test]
    fn layers_keep_see_through_pixels_see_through() {
        let mut layer = RgbaImage::new(2, 1);
        blend(&mut layer, 0, 0, [200, 0, 0], 0.5);
        assert_eq!(layer.get_pixel(0, 0).0, [200, 0, 0, 128]);
        assert_eq!(layer.get_pixel(1, 0).0[3], 0);
    }
}
