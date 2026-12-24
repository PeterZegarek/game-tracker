//! The cabinet the Rankings and Backlog pages share: game boxes standing on
//! glass shelves, the shelf edge that carries the score, and the small case
//! for what you're playing now.

use dioxus::prelude::*;

use super::{AppState, Modal, Rating, format_date};
use crate::config::RatingDisplay;
use crate::cover_color::{self, NEUTRAL};
use crate::covers;
use crate::db::{Game, Status};
use crate::shelf::{self, Item, Spot};

/// Sizes that follow the cabinet's measured width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sizes {
    pub z: f64,
    pub pad: f64,
    pub gap: f64,
    /// Width handed to `shelf::pack`: the inner width plus one gap.
    pub room: f64,
}

impl Sizes {
    pub fn new(case: f64) -> Sizes {
        // Boxes shrink in narrow windows but don't grow past full size on wide
        // ones, so more shelves fit on screen.
        let z = (case / 1376.0).clamp(0.56, 1.0);
        let pad = (44.0 * z).max(22.0).round();
        let gap = (16.0 * z).round();
        Sizes { z, pad, gap, room: case - 2.0 * pad + gap }
    }

    /// A box height for a base height given at full size.
    pub fn height(&self, base: f64) -> f64 {
        (base * self.z).round()
    }

    /// Fixed sizes, for the shelf shown while finishing a game.
    pub fn fixed(inner: f64, pad: f64, gap: f64) -> Sizes {
        Sizes { z: 1.0, pad, gap, room: inner - 2.0 * pad + gap }
    }

    pub fn playing_height(&self) -> f64 {
        (150.0 * self.z).round().max(120.0)
    }
}

/// Base box height for a score's shelf.
pub fn score_height(score: i64) -> f64 {
    match score {
        10 => 190.0,
        9 => 165.0,
        _ => 140.0,
    }
}

/// A game's color, or the neutral one until it's found.
pub fn color_of(game: &Game) -> String {
    game.cover_color.clone().unwrap_or_else(|| NEUTRAL.to_string())
}

/// "82 h", or "7.5 h" below ten hours.
pub fn hours_text(hours: f64) -> String {
    if hours >= 10.0 {
        format!("{} h", hours.round())
    } else {
        let h = (hours * 10.0).round() / 10.0;
        format!("{h} h")
    }
}

/// "182 hours", with thousands separated: "1,033 hours".
pub fn total_hours_text(hours: f64) -> String {
    let n = hours.round() as i64;
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n == 1 { "1 hour".to_string() } else { format!("{out} hours") }
}

pub fn count_text(n: usize) -> String {
    match n {
        0 => "No games".to_string(),
        1 => "1 game".to_string(),
        n => format!("{n} games"),
    }
}

/// Fewest people whose times make a believable average. With less, one odd
/// report can put a 45 hour game at 198.
pub const ENOUGH_REPORTS: i64 = 5;

/// IGDB's time to beat in hours, when enough people reported one. Games whose
/// number of reports isn't known yet keep theirs until it is.
pub fn reported_hours(game: &Game) -> Option<f64> {
    game.ttb_normally.filter(|_| game.ttb_count.is_none_or(|n| n >= ENOUGH_REPORTS)).map(|s| s as f64 / 3600.0)
}

/// How long a game takes: your own estimate, else IGDB's.
pub fn typical_hours(game: &Game) -> Option<f64> {
    game.my_estimate.filter(|h| *h > 0.0).or_else(|| reported_hours(game))
}

/// What a spine says: your hours on Rankings, typical time elsewhere.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SpineHours {
    Mine,
    Typical,
}

impl SpineHours {
    pub fn of(self, game: &Game) -> Option<f64> {
        match self {
            SpineHours::Mine => game.hours.filter(|h| *h > 0.0),
            SpineHours::Typical => typical_hours(game).filter(|h| *h > 0.0),
        }
    }

    fn text(self, hours: f64) -> String {
        match self {
            SpineHours::Mine => hours_text(hours),
            SpineHours::Typical => format!("~{}", hours_text(hours)),
        }
    }

    fn spoken(self, hours: f64) -> String {
        let h = hours_text(hours).replace(" h", "");
        match self {
            SpineHours::Mine => format!("{h} hours"),
            SpineHours::Typical => format!("about {h} hours"),
        }
    }
}

/// "Persona 5 Royal, 10 out of 10, 118 hours, 100% complete"
pub fn spoken_name(game: &Game, display: RatingDisplay, hours: Option<f64>, kind: SpineHours) -> String {
    let mut parts = vec![game.title.clone()];
    if let Some(r) = game.rating {
        parts.push(match display {
            RatingDisplay::OutOfTen => format!("{r} out of 10"),
            RatingDisplay::Stars => super::format_rating(r, display),
            RatingDisplay::Ranks => format!("{}, {r} out of 10", super::format_rating(r, display)),
        });
    }
    if let Some(h) = hours {
        parts.push(kind.spoken(h));
    }
    if game.completed_100 {
        parts.push("100% complete".into());
    }
    if game.is_dlc {
        parts.push("DLC".into());
    }
    parts.join(", ")
}

/// Which shelf a drop lands on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShelfKey {
    Score(i64),
    Unrated,
    Status(Status),
    Playing,
    /// The shelf shown while finishing a game.
    Finishing,
}

impl ShelfKey {
    /// The shelf's name for drag.js.
    pub fn drop_name(self) -> String {
        match self {
            ShelfKey::Score(s) => format!("score-{s}"),
            ShelfKey::Unrated => "unrated".to_string(),
            ShelfKey::Status(s) => format!("status-{s}"),
            ShelfKey::Playing => "playing".to_string(),
            ShelfKey::Finishing => "finishing".to_string(),
        }
    }
}

/// A game just dropped by drag.js: on `shelf`, before the game `before`, or last.
#[derive(Debug, Clone, PartialEq)]
pub struct Dropped {
    pub id: i64,
    pub shelf: String,
    pub before: Option<i64>,
}

/// Calls `on_drop` when a game lands on `shelf`.
fn use_drop(shelf: ShelfKey, mut on_drop: impl FnMut((i64, Option<i64>)) + 'static) {
    let mut state = use_context::<AppState>();
    use_effect(move || {
        let Some(drop) = (state.dropped)().filter(|d| d.shelf == shelf.drop_name()) else { return };
        state.dropped.set(None);
        on_drop((drop.id, drop.before));
    });
}

/// One game's box. Faces out, or turns spine out when `spot.front` is false.
#[component]
pub fn GameBox(
    game: Game,
    height: f64,
    spot: Spot,
    /// Hours printed on the spine, already None when hours are off.
    hours: Option<f64>,
    kind: SpineHours,
    /// Platform tab on the cover.
    tag: Option<String>,
    /// Wishlist boxes are dimmed until hovered.
    want: Option<bool>,
    /// Extra classes, such as "up" or "rest" while finishing a game.
    extra: Option<String>,
    /// Gap after the box.
    margin: f64,
    /// Whether the box can be dragged (drag.js).
    drag: bool,
    /// Replaces opening the game page on click.
    on_pick: Option<EventHandler<i64>>,
    /// Only to look at, for the sample shelf in Settings.
    #[props(default)]
    sample: bool,
    /// For picking several: a round check in the corner, filled when it's on.
    checked: Option<bool>,
    /// Runs once the cover shows, so it's downloaded.
    on_cover: Option<EventHandler<()>>,
) -> Element {
    let mut state = use_context::<AppState>();
    let id = game.id;
    let display = state.rating_display();
    let color = color_of(&game);
    let (spine_bg, ink) = cover_color::spine(&color);
    let cover_w = shelf::cover_width(height);
    let label = spoken_name(&game, display, hours, kind);

    let mut class = if spot.front { "k".to_string() } else { "sd".to_string() };
    if want.unwrap_or(false) {
        class.push_str(" want");
    }
    if let Some(extra) = &extra {
        class.push(' ');
        class.push_str(extra);
    }
    let width = if spot.front { shelf::spine_width(hours) + cover_w } else { shelf::side_width(hours) };

    let art = game.cover_url.as_deref().map(covers::screen_src);
    let title = game.title.clone();
    let blank_font = (cover_w * 0.113).clamp(13.0, 40.0).round();
    let face = rsx! {
        span { class: "blk", style: "background: linear-gradient(150deg, #ffffff2e, #0004), {color}; color: {ink}; font-size: {blank_font}px", "{title}" }
        if let Some(src) = art.clone() {
            img {
                src,
                alt: "",
                draggable: "false",
                loading: "lazy",
                decoding: "async",
                onload: move |_| if let Some(on_cover) = on_cover { on_cover.call(()) },
            }
        }
    };

    let common_class = class.clone();
    let tags = [game.is_dlc.then_some("DLC"), tag.as_deref()].into_iter().flatten().collect::<Vec<_>>().join("|");
    let body = if spot.front {
        let spine = shelf::spine_width(hours);
        let number = (spine * 0.55).clamp(16.0, 20.0);
        let text = hours.map(|h| kind.text(h)).unwrap_or_default();
        rsx! {
            span { class: "sp", style: "width: {spine}px; background-color: {spine_bg}; color: {ink}",
                b { style: "font-size: {number}px", "{text}" }
            }
            span { class: "cv", style: "width: {cover_w}px; height: 100%",
                {face}
                if game.is_dlc {
                    span { class: "ptag", "DLC" }
                }
                if let Some(tag) = &tag {
                    span { class: "ptag", "{tag}" }
                }
            }
            if game.completed_100 {
                span { class: "seal", "100%" }
            }
        }
    } else {
        let text = hours.map(|h| kind.text(h)).unwrap_or_default();
        rsx! {
            if game.completed_100 {
                span { class: "star",
                    svg { view_box: "0 0 24 24", width: "15", height: "15", "aria-hidden": "true",
                        path { fill: "#3d2500", d: "M12 1.8l3.1 6.6 7.1.9-5.2 5 1.3 7.2L12 18l-6.3 3.5L7 14.3l-5.2-5 7.1-.9z" }
                    }
                }
            }
            b { "{game.title}" }
            span { class: "hh", "{text}" }
            span { class: if spot.flip { "pop flip" } else { "pop" }, style: "width: {cover_w}px", {face} }
        }
    };
    let style = if spot.front {
        // Always give every property, so a box that turns keeps no stale value.
        format!("height: {height}px; width: {width}px; margin-right: {margin}px; background-color: transparent; color: inherit")
    } else {
        format!("height: {height}px; width: {width}px; margin-right: {margin}px; background-color: {spine_bg}; color: {ink}")
    };

    rsx! {
        button {
            class: common_class,
            style,
            "aria-label": "{label}",
            title: if spot.front && game.cover_url.is_some() { None } else { Some(game.title.clone()) },
            draggable: "false",
            // The scripts find a game's real box by this, so a sample has none.
            "data-box": if sample { None } else { Some(id) },
            tabindex: if sample { Some("-1") } else { None },
            role: checked.map(|_| "checkbox"),
            "aria-checked": checked.map(|on| if on { "true" } else { "false" }),
            "data-drag": if drag { Some("") } else { None },
            // What drag.js needs to draw this box again.
            "data-sp": shelf::spine_width(hours),
            "data-sw": shelf::side_width(hours),
            "data-color": "{color}",
            "data-tags": "{tags}",
            onclick: move |_| match on_pick {
                Some(pick) => pick.call(id),
                None if sample => {}
                None => state.selected.set(Some(id)),
            },
            {body}
            if checked.is_some() {
                span { class: "tick",
                    svg { width: "18", height: "18", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "3.4", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true",
                        path { d: "M4.5 12.5l5 5L19.5 7" }
                    }
                }
            }
        }
    }
}

/// A shelf: one or more rows of boxes, then the edge with the score.
#[component]
pub fn Shelf(
    shelf: ShelfKey,
    games: Vec<Game>,
    base_height: f64,
    sizes: Sizes,
    /// The edge's big label: a score, stars, or a word.
    label: Element,
    /// Words like "Not rated" and "Backlog" are set smaller than a score.
    small_label: Option<bool>,
    info: String,
    hint: Option<String>,
    kind: SpineHours,
    hours_on: bool,
    /// Platform tabs on covers, from each game's first platform.
    tags: Option<Vec<(i64, String)>>,
    want: Option<bool>,
    /// The top shelf's edge is lit a little brighter.
    bright: Option<bool>,
    /// Shown on an empty shelf, for the very first run.
    empty: Option<Element>,
    /// While finishing: the game being placed always faces out and is
    /// lifted, the others are dimmed, and clicking one means "before it".
    placing: Option<i64>,
    on_pick: Option<EventHandler<i64>>,
    /// Keeps the edge lit, as if something were being dragged here.
    aim: Option<bool>,
    /// Replaces the row's padding and height.
    line_style: Option<String>,
    on_drop: EventHandler<(i64, Option<i64>)>,
) -> Element {
    let state = use_context::<AppState>();
    use_drop(shelf, move |drop| on_drop.call(drop));
    let height = sizes.height(base_height);
    let hours_of = |g: &Game| if hours_on { kind.of(g) } else { None };
    let items: Vec<Item> = games.iter().map(|g| Item { hours: hours_of(g), keep_front: placing == Some(g.id) }).collect();
    let rows = shelf::pack(&items, height, sizes.room, sizes.gap);
    let row_count = rows.len();
    let open = !games.is_empty();
    let top = if base_height > 180.0 { 34 } else { 28 };
    let right = (sizes.pad - sizes.gap).max(0.0);
    let pad_line = |top: i32| format!("padding: {top}px {right}px 0 {}px", sizes.pad);
    let open_line = line_style.clone().unwrap_or_else(|| pad_line(top));
    let color = games.first().map(color_of).unwrap_or_else(|| NEUTRAL.to_string());
    let lip = if bright.unwrap_or(false) && open { "b0" } else if open { "80" } else { "38" };
    let (a, b, base) = if open { ("38", "14", "17") } else { ("10", "08", "0c") };
    let slab = format!(
        "padding: 0 {}px; --lip: #ffffff{lip}; background: linear-gradient({color}{a}, {color}{b}), #ffffff{base}",
        sizes.pad
    );
    let label_size = if small_label.unwrap_or(false) { 22 } else { 32 };
    let label_style = match shelf {
        ShelfKey::Score(_) => score_style(state.rating_display()).to_string(),
        _ => format!("font-size: {label_size}px; min-width: 46px"),
    };

    let name = match shelf {
        ShelfKey::Score(s) => format!("Rated {s}"),
        ShelfKey::Unrated => "Finished, not rated".to_string(),
        ShelfKey::Status(s) => s.label().to_string(),
        ShelfKey::Playing => "Now playing".to_string(),
        ShelfKey::Finishing => "Where it goes".to_string(),
    };

    let mut boards = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        // Light behind each box, in its color: (left, width, color).
        let mut x = sizes.pad;
        let mut lights = Vec::new();
        for spot in row {
            let h = items[spot.index].hours;
            let (box_w, gap) = if spot.front {
                (shelf::spine_width(h) + shelf::cover_width(height), sizes.gap)
            } else {
                (shelf::side_width(h), shelf::SIDE_GAP)
            };
            lights.push((x, box_w, color_of(&games[spot.index])));
            x += box_w + gap;
        }
        boards.push((r, lights, row.clone()));
    }

    let mut class = String::new();
    if !open {
        class.push_str("bare");
    }
    if aim.unwrap_or(false) {
        class.push_str(" aim");
    }
    // The Not rated shelf only shows up empty to drop a game on.
    if !open && shelf == ShelfKey::Unrated {
        class.push_str(" only-drag");
    }

    rsx! {
        section {
            class,
            // The shelf's measurements, for drag.js.
            "data-drop": shelf.drop_name(),
            "data-h": height,
            "data-room": sizes.room,
            "data-gap": sizes.gap,
            "data-line": open_line,
            "aria-label": "{name}",
            // Where flight.js lands a finished game.
            "data-ranked": if matches!(shelf, ShelfKey::Score(_) | ShelfKey::Unrated) { Some("") } else { None },
            for (r, lights, row) in boards {
                div { key: "{r}", class: "bd",
                    div { class: "stand",
                        div { class: "gl", "aria-hidden": "true",
                            for (n, (left, width, color)) in lights.into_iter().enumerate() {
                                i { key: "{n}", style: "left: {left}px; width: {width}px; height: {height}px; color: {color}" }
                            }
                        }
                        div {
                            class: "line",
                            style: line_style.clone().unwrap_or_else(|| pad_line(if open { top } else { 0 })),
                            if r == 0 && games.is_empty() {
                                if let Some(empty) = &empty {
                                    {empty}
                                }
                            }
                            for spot in row {
                                {
                                    let g = games[spot.index].clone();
                                    let tag = tags.as_ref().and_then(|t| t.iter().find(|(id, _)| *id == g.id).map(|(_, name)| name.clone()));
                                    let margin = if spot.front { sizes.gap } else { shelf::SIDE_GAP };
                                    let extra = placing.map(|p| if p == g.id { "up".to_string() } else { "rest".to_string() });
                                    // While finishing, only the game being placed moves.
                                    let drag = shelf != ShelfKey::Finishing || placing == Some(g.id);
                                    rsx! {
                                        GameBox {
                                            key: "{g.id}",
                                            extra,
                                            on_pick,
                                            hours: items[spot.index].hours,
                                            game: g,
                                            height,
                                            spot,
                                            kind,
                                            tag,
                                            want,
                                            margin,
                                            drag,
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if r + 1 < row_count {
                        div { class: "strip" }
                    } else {
                        div { class: "slab", style: "{slab}",
                            b { style: "{label_style}", {label.clone()} }
                            span { "{info}" }
                            if let Some(hint) = &hint {
                                span { class: "soft", "{hint}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// How wide the label is, so what follows it lines up from shelf to shelf.
pub fn score_style(display: RatingDisplay) -> &'static str {
    match display {
        RatingDisplay::OutOfTen => "font-size: 32px; min-width: 46px",
        RatingDisplay::Stars => "font-size: 32px; min-width: 132px",
        RatingDisplay::Ranks => "min-width: 204px",
    }
}

/// The big label on a score's shelf edge: the number, stars, or a rank.
pub fn score_label(score: i64, display: RatingDisplay) -> Element {
    rsx! { Rating { rating: score, display, star: 24 } }
}

pub const PAUSED_TEXT: &str = "Paused. It's on the Paused shelf.";

/// "about 93 hours", or "about 93 hours for 3 of them" when some have no time.
pub fn typical_total(games: &[Game]) -> Option<String> {
    let times: Vec<f64> = games.iter().filter_map(|g| SpineHours::Typical.of(g)).collect();
    if times.is_empty() {
        return None;
    }
    let total = total_hours_text(times.iter().sum());
    Some(if times.len() < games.len() { format!("about {total} for {} of them", times.len()) } else { format!("about {total}") })
}

/// How much each now-playing game shows, from how much room it gets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Detail {
    /// Name, platform and start date, Finished and Pause.
    Full,
    /// Name and Finished.
    Name,
    /// Just the boxes, packed like any shelf.
    Boxes,
    /// A narrow window: a few games below each other, with everything.
    Stack,
}

/// Width of the dashed spot after the games you're playing.
const SPOT: f64 = 112.0;

/// The gap between the games, the width each one gets, and how much it shows.
/// `spine` is the widest spine among them.
pub fn playing_detail(n: usize, sizes: Sizes, spine: f64) -> (f64, f64, Detail) {
    let gap = if n > 3 { 16.0 } else { 24.0 };
    let inner = sizes.room - sizes.gap;
    let count = n.max(1) as f64;
    let room = ((inner - SPOT - 24.0 - gap * (count - 1.0)) / count).min(470.0);
    let spare = room - 0.75 * sizes.playing_height() - spine - 16.0;
    let detail = if inner < 560.0 && n < 4 {
        Detail::Stack
    } else if spare >= 188.0 {
        Detail::Full
    } else if spare >= 104.0 {
        Detail::Name
    } else {
        Detail::Boxes
    };
    (gap, room, detail)
}

/// What you're playing now, in a small case of its own on Backlog & lists.
/// Dropping a game on it starts the game.
#[component]
pub fn NowPlaying(games: Vec<Game>, sizes: Sizes) -> Element {
    let mut state = use_context::<AppState>();
    let platforms = state.platforms();
    let hours_on = !state.config.read().hide_hours;
    let height = sizes.playing_height();
    let n = games.len();
    let hours_of = move |g: &Game| if hours_on { SpineHours::Typical.of(g) } else { None };
    let spine = games.iter().map(|g| shelf::spine_width(hours_of(g))).fold(13.0, f64::max);
    let (gap, room, detail) = playing_detail(n, sizes, spine);

    use_drop(ShelfKey::Playing, move |(id, _)| {
        let title = state.db().get(id).ok().flatten().map(|g| g.title).unwrap_or_default();
        state.write(state.db().place_in_status(id, Status::Playing, None));
        state.notify(format!("Now playing {title}"));
    });
    let pause = move |id: i64| {
        state.write(state.db().set_status(id, Status::Paused));
        state.notify(PAUSED_TEXT);
    };
    let meta_of = move |game: &Game| {
        let mut meta = Vec::new();
        if let Some(tag) = game.owned_on.iter().find_map(|p| platforms.tag(*p)) {
            meta.push(crate::platforms::everyday_name(&tag.platform));
        }
        if let Some(start) = &game.start_date {
            meta.push(format!("started {}", format_date(start)));
        }
        meta.join(", ")
    };

    let mut info = count_text(n);
    if hours_on && let Some(total) = typical_total(&games) {
        info = format!("{info}, {total}");
    }
    // The games' colors glow softly from below and tint the shelf edge.
    let lit = games.len().min(6) as f64;
    let glow: Vec<String> = games
        .iter()
        .take(6)
        .enumerate()
        .map(|(i, g)| {
            let i = i as f64;
            let x = if n > 3 { (i + 0.5) / lit * 88.0 } else { 8.0 + i * 33.0 };
            format!("radial-gradient({:.1}% 100% at {x:.1}% 100%, {}4d, transparent 72%)", 70.0 / lit + 14.0, color_of(g))
        })
        .collect();
    let glow = if glow.is_empty() { "linear-gradient(transparent, transparent)".to_string() } else { glow.join(", ") };
    let lip: Vec<String> = games.iter().chain(games.last()).map(|g| format!("color-mix(in srgb, {} 45%, #fff)", color_of(g))).collect();
    let lip = if lip.is_empty() { "#fff9, #fff9".to_string() } else { lip.join(", ") };

    // Boxes only: the ones started longest ago turn first, and a second row
    // opens when that isn't enough.
    let rows = if detail == Detail::Boxes {
        let items: Vec<Item> = games.iter().map(|g| Item { hours: hours_of(g), keep_front: false }).collect();
        shelf::pack_newest(&items, height, sizes.room - sizes.gap + 16.0, 16.0, SPOT + 8.0)
    } else {
        vec![(0..n).map(|index| Spot { index, front: true, flip: false }).collect()]
    };
    let last = rows.len() - 1;
    let line_gap = if detail == Detail::Boxes { 0.0 } else { gap };
    let game_width = if detail == Detail::Stack { "width: 100%".to_string() } else { format!("width: {}px", room.floor()) };

    rsx! {
        section {
            class: if detail == Detail::Stack { "now stack" } else { "now" },
            "aria-label": "Now playing",
            "data-drop": ShelfKey::Playing.drop_name(),
            style: "--glow: {glow}; --lip: linear-gradient(90deg, {lip}); --pad: {sizes.pad}px",
            for (r, row) in rows.into_iter().enumerate() {
                div { key: "row-{r}", class: "now-line", style: "gap: {line_gap}px",
                    for spot in row {
                        {
                            let game = games[spot.index].clone();
                            let id = game.id;
                            let hours = hours_of(&game);
                            let title = game.title.clone();
                            let meta = meta_of(&game);
                            let margin = match detail {
                                Detail::Boxes if spot.front => 16.0,
                                Detail::Boxes => shelf::SIDE_GAP,
                                _ => 6.0,
                            };
                            let gamebox = rsx! {
                                GameBox { key: "{id}", game, height, spot, hours, kind: SpineHours::Typical, margin, drag: true }
                            };
                            if detail == Detail::Boxes {
                                gamebox
                            } else {
                                rsx! {
                                    div { key: "{id}", class: "np-game", style: "{game_width}",
                                        {gamebox}
                                        div { class: "np-text",
                                            h3 { class: if detail == Detail::Name { "np-name" } else { "" }, "{title}" }
                                            if detail != Detail::Name && !meta.is_empty() {
                                                div { class: "soft np-meta", "{meta}" }
                                            }
                                            div { class: "row np-buttons",
                                                button { class: "btn pri", onclick: move |_| state.modal.set(Some(Modal::Finish(id))), "Finished" }
                                                if detail != Detail::Name {
                                                    button { class: "btn", onclick: move |_| pause(id), "Pause" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if r == last {
                        div { class: "spot", style: "width: {SPOT}px; height: {height}px", span { "Drag a game here to start it" } }
                    }
                }
                if r < last {
                    div { key: "strip-{r}", class: "now-strip" }
                }
            }
            div { class: "now-edge",
                b { "Now playing" }
                span { class: "np-info", "{info}" }
            }
        }
    }
}

/// The cabinet itself. Reports its width so the boxes can size themselves.
#[component]
pub fn Cabinet(children: Element) -> Element {
    let mut state = use_context::<AppState>();
    rsx! {
        main {
            class: "cab",
            onresize: move |e: Event<ResizeData>| {
                if let Ok(size) = e.get_border_box_size() {
                    let w = size.width.round();
                    if (w - *state.case_width.peek()).abs() > 2.0 {
                        state.case_width.set(w);
                    }
                }
            },
            {children}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn now_playing_shows_less_as_it_fills() {
        let detail = |n, case| playing_detail(n, Sizes::new(case), 31.0).2;
        // 1440 wide.
        assert_eq!(detail(2, 1376.0), Detail::Full);
        assert_eq!(detail(4, 1376.0), Detail::Name);
        assert_eq!(detail(10, 1376.0), Detail::Boxes);
        assert_eq!(detail(2, 560.0), Detail::Stack);
        // One game never gets more than 470.
        assert_eq!(playing_detail(1, Sizes::new(1800.0), 31.0).1, 470.0);
    }

    #[test]
    fn hours_read_naturally() {
        assert_eq!(hours_text(82.4), "82 h");
        assert_eq!(hours_text(7.0), "7 h");
        assert_eq!(hours_text(7.46), "7.5 h");
        assert_eq!(total_hours_text(1033.2), "1,033 hours");
        assert_eq!(total_hours_text(182.0), "182 hours");
    }

    #[test]
    fn sizes_follow_the_case() {
        let s = Sizes::new(1376.0);
        assert_eq!((s.pad, s.gap, s.height(330.0)), (44.0, 16.0, 330.0));
        let small = Sizes::new(500.0);
        assert_eq!(small.z, 0.56);
        assert_eq!(small.pad, 25.0);
        assert_eq!(small.playing_height(), 120.0);
        // Wide windows don't make boxes bigger.
        assert_eq!(Sizes::new(2400.0).height(190.0), 190.0);
    }
}
