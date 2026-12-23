//! The cabinet the Rankings and Backlog pages share: game boxes standing on
//! glass shelves, the shelf edge that carries the score, and what you're
//! playing now on top.

use dioxus::prelude::*;

use super::{AppState, Modal, Rating, View, format_date};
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

/// Typical time to beat in hours.
pub fn typical_hours(game: &Game) -> Option<f64> {
    game.ttb_normally.map(|s| s as f64 / 3600.0)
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

/// Where a dragged game would land: on `shelf`, before the `n`-th of the
/// other games there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DropAt {
    pub shelf: ShelfKey,
    pub n: usize,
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
    /// Where this box sits among the other games on its shelf, for dropping
    /// before or after it. None makes the box not draggable.
    slot: Option<(ShelfKey, usize)>,
    /// Replaces opening the game page on click.
    on_pick: Option<EventHandler<i64>>,
) -> Element {
    let mut state = use_context::<AppState>();
    let id = game.id;
    let display = state.rating_display();
    let color = color_of(&game);
    let (spine_bg, ink) = cover_color::spine(&color);
    let cover_w = shelf::cover_width(height);
    let label = spoken_name(&game, display, hours, kind);
    let held = (state.dragging)() == Some(id);
    let draggable = slot.is_some();

    let mut class = if spot.front { "k".to_string() } else { "sd".to_string() };
    if held {
        class.push_str(" held");
    }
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
            img { src, alt: "", draggable: "false", loading: "lazy", decoding: "async" }
        }
    };

    let on_dragover = move |e: DragEvent| {
        let Some((shelf, n)) = slot else { return };
        e.prevent_default();
        e.stop_propagation();
        if (state.dragging)().is_none() || (state.dragging)() == Some(id) {
            return;
        }
        // Left half means before this box, right half after it.
        let x = e.element_coordinates().x;
        let at = DropAt { shelf, n: if x < width / 2.0 { n } else { n + 1 } };
        if *state.drop_at.peek() != Some(at) {
            state.drop_at.set(Some(at));
        }
    };

    let common_class = class.clone();
    let body = if spot.front {
        let spine = shelf::spine_width(hours);
        let number = (spine * 0.56).clamp(14.0, 26.0);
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
            draggable: if draggable { "true" } else { "false" },
            "data-box": "{id}",
            onclick: move |_| match on_pick {
                Some(pick) => pick.call(id),
                None => state.selected.set(Some(id)),
            },
            ondragstart: move |e: DragEvent| {
                // Some webviews only start a drag when data is attached.
                let _ = e.data_transfer().set_data("text/plain", &id.to_string());
                state.dragging.set(Some(id));
                state.drag_hours.set(hours);
            },
            ondragend: move |_| {
                state.dragging.set(None);
                state.drop_at.set(None);
            },
            ondragover: on_dragover,
            {body}
        }
    }
}

/// One spot in a shelf's row: a game, or the gap a dragged game would fill.
#[derive(Debug, Clone, PartialEq)]
enum Place {
    Game(usize),
    Gap,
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
    let mut state = use_context::<AppState>();
    let dragging = (state.dragging)();
    let target = (state.drop_at)().filter(|d| d.shelf == shelf && dragging.is_some());
    let height = sizes.height(base_height);
    let ids: Vec<i64> = games.iter().map(|g| g.id).collect();

    // Games in order, with the gap opened where the dragged one would land.
    let mut places: Vec<Place> = Vec::new();
    let mut others = 0;
    for (i, g) in games.iter().enumerate() {
        if target.is_some_and(|t| t.n == others) && Some(g.id) != dragging {
            places.push(Place::Gap);
        }
        places.push(Place::Game(i));
        if Some(g.id) != dragging {
            others += 1;
        }
    }
    if target.is_some_and(|t| t.n >= others) {
        places.push(Place::Gap);
    }
    let drag_hours = *state.drag_hours.peek();
    let hours_of = |g: &Game| if hours_on { kind.of(g) } else { None };
    let items: Vec<Item> = places
        .iter()
        .map(|p| match p {
            Place::Game(i) => Item { hours: hours_of(&games[*i]), keep_front: placing == Some(games[*i].id) },
            Place::Gap => Item { hours: drag_hours, keep_front: true },
        })
        .collect();
    let rows = shelf::pack(&items, height, sizes.room, sizes.gap);
    let row_count = rows.len();
    let open = !games.is_empty() || target.is_some();
    let top = if open { if base_height > 180.0 { 34 } else { 28 } } else { 0 };
    let min = if !open && dragging.is_some() { 96 } else { 0 };
    let right = (sizes.pad - sizes.gap).max(0.0);
    let color = games.first().map(color_of).unwrap_or_else(|| NEUTRAL.to_string());
    let lip = if bright.unwrap_or(false) { "b0" } else if open { "80" } else { "38" };
    let (a, b, base) = if open { ("38", "14", "17") } else { ("10", "08", "0c") };
    let slab = format!(
        "padding: 0 {}px; --lip: #ffffff{lip}; background: linear-gradient({color}{a}, {color}{b}), #ffffff{base}",
        sizes.pad
    );
    let label_size = if small_label.unwrap_or(false) { 22 } else { 32 };
    let stars = state.rating_display() == RatingDisplay::Stars && matches!(shelf, ShelfKey::Score(_));
    let label_style = if stars { format!("font-size: {label_size}px; min-width: 132px") } else { format!("font-size: {label_size}px") };

    // Which other-game number each game has, for drop targets.
    let mut slot_of = vec![0usize; games.len()];
    let mut n = 0;
    for (i, g) in games.iter().enumerate() {
        slot_of[i] = n;
        if Some(g.id) != dragging {
            n += 1;
        }
    }
    let before_of = move |n: usize| -> Option<i64> {
        ids.iter().copied().filter(|id| Some(*id) != (state.dragging)()).nth(n)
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
            let (box_w, gap, color) = match &places[spot.index] {
                Place::Game(i) => {
                    let h = items[spot.index].hours;
                    let (w, gap) = if spot.front {
                        (shelf::spine_width(h) + shelf::cover_width(height), sizes.gap)
                    } else {
                        (shelf::side_width(h), shelf::SIDE_GAP)
                    };
                    (w, gap, Some(color_of(&games[*i])))
                }
                Place::Gap => (shelf::spine_width(drag_hours) + shelf::cover_width(height), sizes.gap, None),
            };
            if let Some(color) = color {
                lights.push((x, box_w, color));
            }
            x += box_w + gap;
        }
        boards.push((r, lights, row.clone()));
    }

    let drop = move |e: DragEvent| {
        e.prevent_default();
        let Some(dragged) = (state.dragging)() else { return };
        let at = (*state.drop_at.peek()).filter(|d| d.shelf == shelf);
        let before = at.and_then(|d| before_of(d.n));
        state.dragging.set(None);
        state.drop_at.set(None);
        on_drop.call((dragged, before));
    };

    rsx! {
        section {
            class: if target.is_some() || aim.unwrap_or(false) { "aim" } else { "" },
            "aria-label": "{name}",
            ondragover: move |e: DragEvent| {
                if (state.dragging)().is_none() {
                    return;
                }
                e.prevent_default();
                if state.drop_at.peek().is_none_or(|d| d.shelf != shelf) {
                    state.drop_at.set(Some(DropAt { shelf, n: usize::MAX }));
                }
            },
            ondrop: drop,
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
                            style: line_style.clone().unwrap_or_else(|| format!("padding: {top}px {right}px 0 {}px; min-height: {min}px", sizes.pad)),
                            if r == 0 && games.is_empty() && target.is_none() {
                                if let Some(empty) = &empty {
                                    {empty}
                                }
                            }
                            for spot in row {
                                match &places[spot.index] {
                                    Place::Gap => {
                                        let w = shelf::spine_width(drag_hours) + shelf::cover_width(height);
                                        rsx! {
                                            div {
                                                key: "gap-{r}",
                                                class: "gap",
                                                style: "width: {w}px; height: {height}px; margin-right: {sizes.gap}px",
                                                ondragover: move |e: DragEvent| e.prevent_default(),
                                            }
                                        }
                                    }
                                    Place::Game(i) => {
                                        let g = games[*i].clone();
                                        let tag = tags.as_ref().and_then(|t| t.iter().find(|(id, _)| *id == g.id).map(|(_, name)| name.clone()));
                                        let margin = if spot.front { sizes.gap } else { shelf::SIDE_GAP };
                                        let extra = placing.map(|p| if p == g.id { "up".to_string() } else { "rest".to_string() });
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
                                                slot: Some((shelf, slot_of[*i])),
                                            }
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

/// The big label on a score's shelf edge: the number, or stars.
pub fn score_label(score: i64, display: RatingDisplay) -> Element {
    rsx! { Rating { rating: score, display, star: 24 } }
}

pub const PAUSED_TEXT: &str = "Paused. It's on the Paused shelf.";

/// How much each now-playing game shows, from how much room it gets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Detail {
    /// Name, platform and start date, Finished and Pause.
    Full,
    /// Name and Finished.
    Name,
    /// Just the boxes, packed like any shelf.
    Boxes,
}

/// With two or more games: the gap between them, the width each one gets,
/// and how much it shows. `inner` is the row's width, `height` the box height.
pub fn playing_detail(n: usize, inner: f64, height: f64, slot: bool) -> (f64, f64, Detail) {
    let gap = if n > 3 { 16.0 } else { 24.0 };
    let slot = if slot { 136.0 } else { 0.0 };
    let n = n.max(1) as f64;
    let room = ((inner - slot - gap * (n - 1.0)) / n).min(470.0);
    let spare = room - 0.75 * height - 50.0;
    let detail = if spare >= 188.0 {
        Detail::Full
    } else if spare >= 110.0 {
        Detail::Name
    } else {
        Detail::Boxes
    };
    (gap, room, detail)
}

/// The now-playing row's width for a cabinet width, from the page's CSS
/// margins and padding. Used until the row reports its own width, so the first
/// frame already has the right layout.
pub fn playing_width(case: f64) -> f64 {
    let mut vw = case + 64.0;
    for _ in 0..3 {
        vw = case + 2.0 * (0.022 * vw).clamp(10.0, 32.0);
    }
    case - 2.0 * (0.05 * vw).clamp(30.0, 68.0)
}

/// What you're playing now, standing on top of the cabinet, with the page's
/// tools on the right.
#[component]
pub fn NowPlaying(
    games: Vec<Game>,
    sizes: Sizes,
    /// On Backlog & lists, dropping a game here starts it.
    accepts_drop: bool,
    tools: Element,
) -> Element {
    let mut state = use_context::<AppState>();
    let platforms = state.platforms();
    let hours_on = !state.config.read().hide_hours;
    let height = sizes.playing_height();
    let aim = accepts_drop && (state.drop_at)().is_some_and(|d| d.shelf == ShelfKey::Playing) && (state.dragging)().is_some();
    let has_backlog = state.db().by_status(Status::Backlog).is_ok_and(|b| !b.is_empty());
    let few = games.len() < 3 && has_backlog;
    let many = games.len() >= 2;
    // The row's own width, measured, so the games can share it.
    let mut inner = use_signal(|| playing_width(*state.case_width.peek()));
    let n = games.len();
    let (gap, room, detail) = playing_detail(n, *inner.read(), height, few);
    let mut class = if many { "np np-many".to_string() } else { "np".to_string() };
    if aim {
        class.push_str(" aim");
    }

    let ondragover = move |e: DragEvent| {
        if !accepts_drop || (state.dragging)().is_none() {
            return;
        }
        e.prevent_default();
        if *state.drop_at.peek() != Some(DropAt { shelf: ShelfKey::Playing, n: 0 }) {
            state.drop_at.set(Some(DropAt { shelf: ShelfKey::Playing, n: 0 }));
        }
    };
    let ondrop = move |e: DragEvent| {
        if !accepts_drop {
            return;
        }
        e.prevent_default();
        let dragged = (state.dragging)();
        state.dragging.set(None);
        state.drop_at.set(None);
        if let Some(id) = dragged {
            let title = state.db().get(id).ok().flatten().map(|g| g.title).unwrap_or_default();
            state.write(state.db().place_in_status(id, Status::Playing, None));
            state.notify(format!("Now playing {title}"));
        }
    };
    let pause = move |id: i64| {
        state.write(state.db().set_status(id, Status::Paused));
        state.notify(PAUSED_TEXT);
    };
    let meta_of = move |game: &Game, with_hours: bool| {
        let mut meta = Vec::new();
        if let Some(tag) = game.owned_on.iter().find_map(|p| platforms.tag(*p)) {
            meta.push(crate::platforms::everyday_name(&tag.platform));
        }
        if let Some(start) = &game.start_date {
            meta.push(format!("started {}", format_date(start)));
        }
        if with_hours && let Some(h) = typical_hours(game) {
            meta.push(format!("about {} long", total_hours_text(h)));
        }
        meta.join(", ")
    };
    let hours_of = move |g: &Game| if hours_on { SpineHours::Typical.of(g) } else { None };
    let slot_button = rsx! {
        button { class: "slot", onclick: move |_| state.view.set(View::Lists), "Start something from your backlog" }
    };

    // One game: exactly as before.
    if !many {
        return rsx! {
            section { class, "aria-label": "Now playing", ondragover, ondrop,
                for game in games {
                    {
                        let id = game.id;
                        let meta = meta_of(&game, true);
                        let hours = hours_of(&game);
                        rsx! {
                            div { key: "{id}", class: "np-game",
                                GameBox {
                                    game: game.clone(),
                                    height,
                                    spot: Spot { index: 0, front: true, flip: false },
                                    hours,
                                    kind: SpineHours::Typical,
                                    margin: 10.0,
                                    slot: Some((ShelfKey::Playing, 0)),
                                }
                                div { class: "np-text",
                                    div { class: "soft", "Now playing" }
                                    h3 { "{game.title}" }
                                    if !meta.is_empty() {
                                        div { class: "soft np-meta", "{meta}" }
                                    }
                                    div { class: "row",
                                        button { class: "btn pri", onclick: move |_| state.modal.set(Some(Modal::Finish(id))), "Finished" }
                                        button { class: "btn", onclick: move |_| pause(id), "Pause" }
                                    }
                                }
                            }
                        }
                    }
                }
                if few {
                    {slot_button}
                }
                span { class: "fill" }
                div { class: "row tools", {tools} }
            }
        };
    }

    // Boxes only: the same packing as any shelf, so the ones started longest
    // ago turn first and a second row opens when that isn't enough.
    let rows = if detail == Detail::Boxes {
        let items: Vec<Item> = games.iter().map(|g| Item { hours: hours_of(g), keep_front: false }).collect();
        shelf::pack(&items, height, *inner.read() + 16.0, 16.0)
    } else {
        Vec::new()
    };
    let last = rows.len().saturating_sub(1);
    let list_style = format!("gap: {gap}px");
    let item_style = format!("width: {}px", room.floor());

    rsx! {
        section {
            class,
            "aria-label": "Now playing",
            ondragover,
            ondrop,
            div { class: "np-head",
                h2 { "Now playing" }
                if n >= 5 {
                    span { class: "soft np-count", "{n} games" }
                }
                span { class: "fill" }
                div { class: "row tools", {tools} }
            }
            div {
                class: "np-body",
                onresize: move |e: Event<ResizeData>| {
                    if let Ok(size) = e.get_content_box_size() {
                        let w = size.width.round();
                        if (w - *inner.peek()).abs() > 1.0 {
                            inner.set(w);
                        }
                    }
                },
                if detail == Detail::Boxes {
                    for (r, row) in rows.iter().enumerate() {
                        div { key: "row-{r}", class: "np-line",
                            for spot in row.iter().copied() {
                                {
                                    let game = games[spot.index].clone();
                                    let hours = hours_of(&game);
                                    let margin = if spot.front { 16.0 } else { shelf::SIDE_GAP };
                                    rsx! {
                                        GameBox {
                                            key: "{game.id}",
                                            game,
                                            height,
                                            spot,
                                            hours,
                                            kind: SpineHours::Typical,
                                            margin,
                                            slot: Some((ShelfKey::Playing, spot.index)),
                                        }
                                    }
                                }
                            }
                        }
                        if r < last {
                            div { key: "board-{r}", class: "np-board" }
                        }
                    }
                } else {
                    div { class: if n > 3 { "np-list tight" } else { "np-list" }, style: "{list_style}",
                        for game in games.iter().cloned() {
                            {
                                let id = game.id;
                                let meta = meta_of(&game, false);
                                let hours = hours_of(&game);
                                rsx! {
                                    div { key: "{id}", class: "np-game", style: "{item_style}",
                                        GameBox {
                                            game: game.clone(),
                                            height,
                                            spot: Spot { index: 0, front: true, flip: false },
                                            hours,
                                            kind: SpineHours::Typical,
                                            margin: 10.0,
                                            slot: Some((ShelfKey::Playing, 0)),
                                        }
                                        div { class: "np-text",
                                            if detail == Detail::Full {
                                                h3 { "{game.title}" }
                                                if !meta.is_empty() {
                                                    div { class: "soft np-meta", "{meta}" }
                                                }
                                            } else {
                                                h3 { class: "np-name", "{game.title}" }
                                            }
                                            div { class: "row np-buttons",
                                                button { class: "btn pri", onclick: move |_| state.modal.set(Some(Modal::Finish(id))), "Finished" }
                                                if detail == Detail::Full {
                                                    button { class: "btn", onclick: move |_| pause(id), "Pause" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if few {
                            {slot_button}
                        }
                    }
                }
            }
        }
    }
}

/// The Hours switch, remembered between launches.
#[component]
pub fn HoursSwitch() -> Element {
    let mut state = use_context::<AppState>();
    let on = !state.config.read().hide_hours;
    rsx! {
        button {
            class: "btn",
            "aria-pressed": if on { "true" } else { "false" },
            onclick: move |_| {
                let mut config = state.config.read().clone();
                config.hide_hours = on;
                if let Err(e) = config.save() {
                    state.error(format!("Could not save settings: {e}"));
                }
                state.config.set(config);
            },
            span { class: if on { "track on" } else { "track" }, "aria-hidden": "true", span { class: "knob" } }
            "Hours"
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
    fn now_playing_starts_from_the_cabinet_width() {
        // 1440 wide: the cabinet is 1376 and the row 1240.
        assert_eq!(playing_width(1376.0), 1240.0);
        // 1000 wide: margins 22 and padding 50.
        assert!((playing_width(956.0) - 856.0).abs() < 0.5);
    }

    #[test]
    fn now_playing_shows_less_as_it_fills() {
        // 1440 wide: the row is about 1240 wide and boxes are 168 high.
        assert_eq!(playing_detail(3, 1240.0, 168.0, false).2, Detail::Full);
        assert_eq!(playing_detail(4, 1240.0, 168.0, false).2, Detail::Name);
        assert_eq!(playing_detail(10, 1240.0, 168.0, false).2, Detail::Boxes);
        // Two games never get more than 470 each.
        assert_eq!(playing_detail(2, 1800.0, 168.0, false).1, 470.0);
        // The dashed slot takes room too.
        let (gap, room, _) = playing_detail(2, 1000.0, 132.0, true);
        assert_eq!(gap, 24.0);
        assert_eq!(room, (1000.0 - 136.0 - 24.0) / 2.0);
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
