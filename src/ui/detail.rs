//! The game's page: the box comes off the shelf, big and lit by its color,
//! and turns as the mouse moves. Edit opens the form beside it.

use dioxus::prelude::*;

use super::cabinet::{PAUSED_TEXT, SpineHours, color_of, hours_text};
use super::steam::{HoursSource, SteamSays, shows_steam};
use super::years::{YearLock, YearPills};
use super::{AppState, Modal, Rank, Rating, format_rating};
use crate::config::RatingDisplay;
use crate::cover_color;
use crate::covers;
use crate::db::{Game, HoursCategory, HoursFrom, Status};
use crate::platforms::everyday_name;

/// "1st", "2nd", "3rd", "11th"…
pub fn ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (1, 11) | (2, 12) | (3, 13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// "2024-04-25" -> "Apr 25, 2024"
fn long_date(date: &str) -> String {
    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map(|d| d.format("%b %-d, %Y").to_string())
        .unwrap_or_else(|_| date.to_string())
}

/// Closes the game page and puts keyboard focus back on the box it came from.
pub fn close_game(mut state: AppState, id: i64) {
    state.selected.set(None);
    document::eval(&format!(
        // Retried briefly: the page behind stays inert until the view is gone.
        "(function f(n) {{ const b = document.querySelector('[data-box=\"{id}\"]'); \
         if (b && !b.closest('[inert]')) {{ b.focus({{ preventScroll: true }}); if (document.activeElement === b) return; }} \
         if (n > 0) setTimeout(() => f(n - 1), 30); }})(30)"
    ));
}

/// "Put it back": the box flies home to its shelf, then the page closes. With
/// animations off, or no box on the page behind, it closes without the flight.
fn put_back(state: AppState, id: i64) {
    spawn(async move {
        // The time limit closes the page even if the script fails.
        let home = document::eval("return await window.gtFlight.back();");
        let _ = tokio::time::timeout(std::time::Duration::from_millis(900), home.join::<bool>()).await;
        close_game(state, id);
    });
}

/// The corners of the cover, which the plastic edge follows.
const CORNER: f64 = 14.0;

/// The plastic edge of a case, as flat strips: top, corner, opening side,
/// corner, bottom. Each has its style, and whether it's the opening side.
fn edges(width: f64, height: f64) -> Vec<(String, bool)> {
    const STEPS: i32 = 6;
    let mut points = vec![(0.0, 0.0)];
    for (x, y, from) in [(width - CORNER, CORNER, -90.0), (width - CORNER, height - CORNER, 0.0)] {
        points.extend((0..=STEPS).map(|i| {
            let (sin, cos) = (from + 90.0 * f64::from(i) / f64::from(STEPS)).to_radians().sin_cos();
            (x + CORNER * cos, y + CORNER * sin)
        }));
    }
    points.push((0.0, height));
    points
        .windows(2)
        .map(|p| {
            let ((x, y), dx, dy) = (p[0], p[1].0 - p[0].0, p[1].1 - p[0].1);
            let (length, angle) = (dx.hypot(dy), dy.atan2(dx));
            // Light comes from above. Short strips overlap a little, so no gap shows.
            let dark = 0.04 + 0.13 * (1.0 - angle.cos());
            let long = length > 2.0 * CORNER;
            let length = if long { length } else { length + 0.7 };
            let style = format!(
                "width: {length:.2}px; --dark: {dark:.3}; transform: translate3d({x:.2}px, {y:.2}px, calc(var(--deep) * -1)) rotateZ({:.2}deg) rotateX(90deg)",
                angle.to_degrees()
            );
            (style, long && dy > dx.abs())
        })
        .collect()
}

/// The big box, a solid case: spine with the title and hours, the cover, and a
/// plastic edge. It never turns far enough to need a back. See tilt.js.
#[component]
pub fn BigBox(game: Game, height: f64, kind: SpineHours) -> Element {
    let state = use_context::<AppState>();
    let mut broken = use_signal(|| false);
    let hours_on = !state.config.read().hide_hours;
    let hours = if hours_on { kind.of(&game) } else { None };
    let color = color_of(&game);
    let (spine_bg, ink) = cover_color::spine(&color);
    let spine = hours.map_or(34.0, |h| 44.0 + (h.min(120.0) * 0.35).round());
    let width = (height * 0.75).round();
    let text = hours
        .map(|h| match kind {
            SpineHours::Mine => hours_text(h),
            SpineHours::Guess => format!("~{}", hours_text(h)),
        })
        .unwrap_or_default();
    rsx! {
        div { class: "fly", "aria-hidden": "true", style: "--deep: {spine}px; --c: {color}",
            div { class: "big", style: "width: {width}px; height: {height}px",
                for (i, (style, opening)) in edges(width, height).into_iter().enumerate() {
                    span { key: "{i}", class: if opening { "edge opening" } else { "edge" }, style }
                }
                span { class: "side", style: "width: {spine}px",
                    span {
                        class: "bs",
                        style: "background: linear-gradient(90deg, #0005, #fff3 80%, #0003), {spine_bg}; color: {ink}",
                        b { class: "bs-title", "{game.title}" }
                        b { "{text}" }
                    }
                    i { class: "shade" }
                }
                span { class: "front",
                    // Coplanar layers in a 3D box can draw in either order, so
                    // only one face is shown: the art, or the title if it can't load.
                    match game.cover_url.as_ref().filter(|_| !broken()) {
                        Some(url) => rsx! {
                            img { class: "big-art", src: covers::screen_src_big(url), alt: "", draggable: "false", onerror: move |_| broken.set(true) }
                        },
                        None => rsx! {
                            span { class: "blk big-blk", style: "background: linear-gradient(150deg, #ffffff2e, #0004), {color}; color: {ink}", "{game.title}" }
                        },
                    }
                    span { class: "shine",
                        i { class: "gloss" }
                        i { class: "shade" }
                    }
                }
                if game.completed_100 {
                    span { class: "seal big-seal", "100%" }
                }
            }
        }
    }
}

#[component]
pub fn GameDetail(id: i64) -> Element {
    let mut state = use_context::<AppState>();
    let mut editing = use_signal(|| false);
    let _ = (state.revision)();
    let db = state.db();
    let Some(game) = state.check(db.get(id)).flatten() else {
        return rsx! {};
    };
    let display = state.rating_display();
    let platforms = state.platforms();
    let ranked = state.check(db.ranked()).unwrap_or_default();
    let kind = if game.status == Status::Finished { SpineHours::Mine } else { SpineHours::Guess };
    let color = color_of(&game);

    if editing() {
        return rsx! {
            GameEdit { key: "{id}", game, on_done: move |_| editing.set(false) }
        };
    }

    // Where it stands.
    let same: Vec<i64> = ranked.iter().filter(|g| game.rating.is_some() && g.rating == game.rating).map(|g| g.id).collect();
    let within = same.iter().position(|x| *x == id);
    let rank_line = if let (Some(_), Some(at)) = (game.rating, within) {
        let overall = ranked.iter().position(|g| g.id == id).map_or(0, |p| p + 1);
        let mut line = format!("{} overall", ordinal(overall));
        if same.len() > 1 {
            line.push_str(&format!(", {} of the {} on its shelf", ordinal(at + 1), same.len()));
        }
        line
    } else {
        match game.status {
            Status::Backlog => {
                let backlog = state.check(db.by_status(Status::Backlog)).unwrap_or_default();
                match backlog.iter().position(|g| g.id == id) {
                    Some(0) => "Next up".to_string(),
                    Some(n) => format!("{} in line", ordinal(n + 1)),
                    None => String::new(),
                }
            }
            Status::Paused => chrono::NaiveDateTime::parse_from_str(&game.updated_at, "%Y-%m-%d %H:%M:%S")
                .map(|d| format!("Paused since {}", d.format("%B")))
                .unwrap_or_default(),
            _ => String::new(),
        }
    };

    let mut facts: Vec<(&str, String)> = Vec::new();
    if let Some(d) = game.end_date.as_deref().filter(|d| !d.is_empty()) {
        facts.push(("Finished", long_date(d)));
    }
    if let Some(d) = game.start_date.as_deref().filter(|d| !d.is_empty()) {
        facts.push(("Started", long_date(d)));
    }
    if let Some(year) = game.finish_year.filter(|_| !game.has_end_date()) {
        facts.push(("Year", year.to_string()));
    }
    if let Some(h) = game.hours.filter(|h| *h > 0.0) {
        let mut t = hours_text(h).replace(" h", " hours");
        if let Some(c) = game.hours_category {
            t = format!("{t}, {}", c.label().to_lowercase());
        }
        facts.push(("Your time", t));
    }
    if game.status != Status::Finished
        && let Some(h) = SpineHours::Guess.of(&game)
    {
        facts.push(("Your guess", format!("about {}", hours_text(h).replace(" h", " hours"))));
    }
    if game.status != Status::Wishlist {
        let names: Vec<String> = game.owned_on.iter().filter_map(|p| platforms.tag(*p)).map(|t| everyday_name(&t.platform)).collect();
        if !names.is_empty() {
            facts.push((if names.len() == 1 { "Platform" } else { "Platforms" }, names.join(", ")));
        }
    }
    if let Some(y) = game.release_year {
        facts.push(("Released", y.to_string()));
    }
    if game.completed_100 {
        facts.push(("Complete", "100%".to_string()));
    }
    if game.is_dlc
        && let Some(base) = game.parent_id.and_then(|p| db.get(p).ok().flatten())
    {
        facts.push(("DLC for", base.title));
    }

    let from_steam = game.hours_from == HoursFrom::Steam && shows_steam(state, &game);
    let can_start = matches!(game.status, Status::Backlog | Status::Paused);
    let can_get = game.status == Status::Wishlist;
    let can_finish = game.status == Status::Playing;
    let moves = game.rating.is_some() && same.len() > 1;
    let at = within.unwrap_or(0);
    let title = game.title.clone();
    let hltb_title = title.clone();
    let start = move |_| {
        state.write(state.db().place_in_status(id, Status::Playing, None));
        state.notify(format!("Now playing {title}"));
        close_game(state, id);
    };
    let got_title = game.title.clone();
    let get = move |_| {
        state.write(state.db().place_in_status(id, Status::Backlog, None));
        state.notify(format!("Moved {got_title} to Backlog"));
        close_game(state, id);
    };
    let nudge = move |delta: i64| state.write(state.db().nudge_rank(id, delta));
    let back_class = if can_start || can_get || can_finish { "btn lg" } else { "btn lg pri" };

    rsx! {
        div {
            // flight.js watches for this class, and moves the parts separately.
            class: "ov game-ov",
            "data-game": "{id}",
            tabindex: "-1",
            role: "dialog",
            "aria-modal": "true",
            "aria-label": "{game.title}",
            onkeydown: move |e: KeyboardEvent| {
                if e.key() == Key::Escape {
                    put_back(state, id);
                }
            },
            div { class: "ov-bg", style: "background: radial-gradient(60% 70% at 32% 50%, {color}59, transparent), #0f0e11" }
            div { class: "sheet game-sheet",
                BigBox { game: game.clone(), height: 440.0, kind }
                div { class: "game-col",
                    div { class: "big-score",
                        match game.rating {
                            Some(r) if display == RatingDisplay::Ranks => rsx! {
                                Rank { score: r, big: true }
                                div {
                                    "{format_rating(r, display)}"
                                    p { class: "soft", "{r} out of 10" }
                                }
                            },
                            Some(r) => rsx! { Rating { rating: r, display, star: 48 } },
                            None => rsx! {
                                span { class: "big-status",
                                    if game.status == Status::Finished { "Not rated yet" } else { "{game.status.label()}" }
                                }
                            },
                        }
                    }
                    h2 { class: "game-title", "{game.title}" }
                    if !rank_line.is_empty() {
                        p { class: "soft game-rank", "{rank_line}" }
                    }
                    if !facts.is_empty() {
                        dl { class: "facts",
                            for (k, v) in facts {
                                dt { class: "soft", "{k}" }
                                dd { "{v}"
                                    if k == "Your time" && from_steam {
                                        span { class: "soft", ", from Steam" }
                                    }
                                }
                            }
                        }
                    }
                    SteamSays { game: game.clone() }
                    if game.status != Status::Finished {
                        button { class: "credit-link hltb", onclick: move |_| super::open_how_long_to_beat(&hltb_title), "How long is it? See HowLongToBeat" }
                    }
                    if !game.thoughts.trim().is_empty() {
                        p { class: "thoughts", "{game.thoughts}" }
                    }
                    div { class: "row",
                        if can_start {
                            button { class: "btn lg pri", onmounted: |e| async move { let _ = e.set_focus(true).await; }, onclick: start, "Start playing" }
                        }
                        if can_get {
                            button { class: "btn lg pri", onmounted: |e| async move { let _ = e.set_focus(true).await; }, onclick: get, "Move to backlog" }
                        }
                        if can_finish {
                            button {
                                class: "btn lg pri",
                                onmounted: |e| async move { let _ = e.set_focus(true).await; },
                                onclick: move |_| {
                                    state.selected.set(None);
                                    state.modal.set(Some(Modal::Finish(id)));
                                },
                                "Finished"
                            }
                            button {
                                class: "btn lg",
                                onclick: move |_| {
                                    state.write(state.db().set_status(id, Status::Paused));
                                    state.notify(PAUSED_TEXT);
                                    close_game(state, id);
                                },
                                "Pause"
                            }
                        }
                        button {
                            class: back_class,
                            onmounted: move |e| async move {
                                if !can_start && !can_get && !can_finish {
                                    let _ = e.set_focus(true).await;
                                }
                            },
                            onclick: move |_| put_back(state, id),
                            "Put it back"
                        }
                        button { class: "btn lg", onclick: move |_| editing.set(true), "Edit" }
                        if moves {
                            button { class: if at == 0 { "btn lg off" } else { "btn lg" }, disabled: at == 0, onclick: move |_| nudge(-1), "Move up" }
                            button {
                                class: if at + 1 >= same.len() { "btn lg off" } else { "btn lg" },
                                disabled: at + 1 >= same.len(),
                                onclick: move |_| nudge(1),
                                "Move down"
                            }
                        }
                    }
                }
            }
        }
    }
}

/// A row of pills where one (or none) is chosen.
fn pills<T: Copy + PartialEq + 'static>(name: &str, options: Vec<(T, String)>, current: impl Fn(T) -> bool, square: bool, mut pick: impl FnMut(T) + Copy + 'static) -> Element {
    rsx! {
        div { class: "row", role: "group", "aria-label": "{name}",
            for (value, label) in options {
                {
                    let on = current(value);
                    let class = match (square, on) {
                        (true, true) => "btn sq on",
                        (true, false) => "btn sq",
                        (false, true) => "btn on",
                        (false, false) => "btn",
                    };
                    rsx! {
                        button { class, "aria-pressed": if on { "true" } else { "false" }, onclick: move |_| pick(value), "{label}" }
                    }
                }
            }
        }
    }
}

#[component]
fn GameEdit(game: Game, on_done: EventHandler<()>) -> Element {
    let mut state = use_context::<AppState>();
    let id = game.id;
    // An editable copy, written to the database on Save.
    let mut draft = use_signal(|| game.clone());
    let display = state.rating_display();
    let platforms = state.platforms();
    let g = draft();
    let kind = if g.status == Status::Finished { SpineHours::Mine } else { SpineHours::Guess };
    let color = color_of(&g);
    let base_games: Vec<Game> = state
        .check(state.db().all())
        .unwrap_or_default()
        .into_iter()
        .filter(|b| !b.is_dlc && b.id != id)
        .collect();

    let save = move |_| {
        if state.check(state.db().update(&draft())).is_some() {
            let saved = draft();
            state.notify(match saved.year().filter(|_| saved.on_rankings()) {
                Some(year) => format!("Saved. It's in your {year}."),
                None => "Saved".to_string(),
            });
            state.refresh();
            on_done.call(());
        }
    };
    let delete = move |_| {
        // The saved name, not one that's being typed.
        let title = state.db().get(id).ok().flatten().map(|g| g.title).unwrap_or_default();
        if let Some(deleted) = state.check(state.db().delete(id)) {
            state.offer_undo(title, deleted);
            state.selected.set(None);
            state.refresh();
        }
    };
    let hltb_title = g.title.clone();

    let mut scores: Vec<(Option<i64>, String)> = vec![(None, "None".to_string())];
    scores.extend((1..=10).map(|n| {
        let label = match display {
            RatingDisplay::OutOfTen => n.to_string(),
            RatingDisplay::Stars => format_rating(n, display).replace(" stars", "").replace(" star", ""),
            RatingDisplay::Ranks => format!("{n} {}", format_rating(n, display)),
        };
        (Some(n), label)
    }));
    let statuses: Vec<(Status, String)> = Status::ALL.into_iter().map(|s| (s, s.label().to_string())).collect();
    let owned = g.owned_on.clone();
    let plats: Vec<(i64, String)> = platforms
        .list
        .iter()
        .map(|t| (t.platform.igdb_id, everyday_name(&t.platform)))
        .collect();
    let runs: Vec<(HoursCategory, String)> = HoursCategory::ALL.into_iter().map(|c| (c, c.label().to_string())).collect();
    let current_rating = g.rating;
    let current_status = g.status;
    let current_run = g.hours_category;

    rsx! {
        div {
            class: "ov",
            tabindex: "-1",
            role: "dialog",
            "aria-modal": "true",
            "aria-label": "Edit {g.title}",
            style: "background: radial-gradient(60% 70% at 32% 50%, {color}59, transparent), #0f0e11",
            onkeydown: move |e: KeyboardEvent| {
                if e.key() == Key::Escape {
                    e.stop_propagation();
                    on_done.call(());
                }
            },
            div { class: "sheet game-sheet",
                BigBox { game: g.clone(), height: 440.0, kind }
                div { class: "game-col edit-col",
                    label { class: "f", "Title"
                        input {
                            value: "{g.title}",
                            onmounted: |e| async move { let _ = e.set_focus(true).await; },
                            oninput: move |e| draft.write().title = e.value(),
                        }
                    }
                    div { class: "f", "Score",
                        {pills("Score", scores, move |v| v == current_rating, true, move |v| draft.write().rating = v)}
                    }
                    div { class: "f", "Status",
                        {pills("Status", statuses, move |v| v == current_status, false, move |v| draft.write().status = v)}
                    }
                    if !plats.is_empty() {
                        div { class: "f", "Platforms",
                            {pills("Platforms", plats, move |v| owned.contains(&v), false, move |v| {
                                let mut d = draft.write();
                                if let Some(i) = d.owned_on.iter().position(|x| *x == v) {
                                    d.owned_on.remove(i);
                                } else {
                                    d.owned_on.push(v);
                                }
                            })}
                        }
                    }
                    if g.on_rankings() {
                        div { class: "f", "Year"
                            if g.has_end_date() {
                                YearLock { game: g.clone() }
                            } else {
                                YearPills {
                                    value: g.finish_year,
                                    // Pressing the picked one again clears it.
                                    on_pick: move |year| {
                                        let mut d = draft.write();
                                        d.finish_year = if d.finish_year == year { None } else { year };
                                    },
                                }
                                if g.finish_year.is_none() {
                                    span { class: "soft year-note", "Optional. Just a year is enough, no dates needed." }
                                }
                            }
                        }
                    }
                    div { class: "trio",
                        label { class: "f", "Hours"
                            input {
                                r#type: "number",
                                min: "0",
                                step: "0.5",
                                placeholder: "Optional",
                                value: g.hours.map(|h| h.to_string()).unwrap_or_default(),
                                // On change, not every keystroke, so typing "1." isn't cleared.
                                onchange: move |e| {
                                    let mut d = draft.write();
                                    d.hours = e.value().trim().parse::<f64>().ok().filter(|h| *h >= 0.0);
                                    d.hours_from = HoursFrom::Typed;
                                },
                            }
                        }
                        label { class: "f", "Started"
                            input { r#type: "date", value: g.start_date.clone().unwrap_or_default(), oninput: move |e| draft.write().start_date = Some(e.value()) }
                        }
                        label { class: "f", "Finished"
                            input { r#type: "date", value: g.end_date.clone().unwrap_or_default(), oninput: move |e| draft.write().end_date = Some(e.value()) }
                        }
                    }
                    HoursSource { draft }
                    div { class: "f", "Run type",
                        {pills("Run type", runs, move |v| Some(v) == current_run, false, move |v| {
                            let mut d = draft.write();
                            d.hours_category = if d.hours_category == Some(v) { None } else { Some(v) };
                        })}
                    }
                    // Only games you haven't finished show it.
                    if g.status != Status::Finished {
                        div { class: "row takes",
                            label { class: "f", "How long it takes"
                                input {
                                    r#type: "number",
                                    min: "0",
                                    step: "1",
                                    placeholder: "Your guess, in hours",
                                    value: g.my_estimate.map(|h| h.to_string()).unwrap_or_default(),
                                    onchange: move |e| draft.write().my_estimate = e.value().trim().parse::<f64>().ok().filter(|h| *h > 0.0),
                                }
                            }
                            button { class: "credit-link", onclick: move |_| super::open_how_long_to_beat(&hltb_title), "See HowLongToBeat" }
                        }
                    }
                    ColorPicker { game: g.clone(), on_pick: move |c: String| draft.write().cover_color = Some(c) }
                    label { class: "f", "Thoughts"
                        textarea { rows: "3", placeholder: "Optional", value: "{g.thoughts}", oninput: move |e| draft.write().thoughts = e.value() }
                    }
                    div { class: "row",
                        button {
                            class: if g.completed_100 { "btn on" } else { "btn" },
                            "aria-pressed": if g.completed_100 { "true" } else { "false" },
                            onclick: move |_| { let v = !draft().completed_100; draft.write().completed_100 = v; },
                            "100% complete"
                        }
                        button {
                            class: if g.is_dlc { "btn on" } else { "btn" },
                            "aria-pressed": if g.is_dlc { "true" } else { "false" },
                            onclick: move |_| { let v = !draft().is_dlc; draft.write().is_dlc = v; },
                            "This is DLC"
                        }
                    }
                    if g.is_dlc {
                        label { class: "f", "Base game"
                            select {
                                onchange: move |e| draft.write().parent_id = e.value().parse::<i64>().ok(),
                                option { value: "", selected: g.parent_id.is_none(), "Pick the base game" }
                                for base in base_games {
                                    option { value: "{base.id}", selected: g.parent_id == Some(base.id), "{base.title}" }
                                }
                            }
                        }
                    }
                    div { class: "row", style: "margin-top: 6px",
                        button { class: "btn pri lg", onclick: save, "Save" }
                        button { class: "btn lg", onclick: move |_| on_done.call(()), "Cancel" }
                        span { class: "fill" }
                        button { class: "btn bad", onclick: delete,
                            "Delete"
                        }
                    }
                }
            }
        }
    }
}

/// "Box color, from the cover": the other colors the cover offers. Kept on
/// its own so it's easy to take out. Hidden when the cover offers only one.
#[component]
fn ColorPicker(game: Game, on_pick: EventHandler<String>) -> Element {
    let state = use_context::<AppState>();
    let url = game.cover_url.clone();
    let choices = use_memo(move || {
        let cache = covers::cache_dir(&state.config.peek().data_folder());
        url.as_deref().map(|u| covers::color_choices(u, &cache)).unwrap_or_default()
    });
    let choices = choices();
    if choices.len() < 2 {
        return rsx! {};
    }
    let current = color_of(&game);
    rsx! {
        div { class: "f", "Box color, from the cover",
            div { class: "row", role: "group", "aria-label": "Box color", style: "gap: 12px",
                for (n, c) in choices.into_iter().enumerate() {
                    {
                        let on = c == current;
                        let ring = if on { "0 0 0 3px #0f0e11, 0 0 0 6px #fff" } else { "inset 0 0 0 1.5px #ffffff3d" };
                        let say = if n == 0 { "Color 1, picked by the app".to_string() } else { format!("Color {}", n + 1) };
                        let pick = c.clone();
                        rsx! {
                            button {
                                key: "{c}",
                                class: "swatch",
                                "aria-label": "{say}",
                                "aria-pressed": if on { "true" } else { "false" },
                                style: "background: {c}; box-shadow: {ring}",
                                onclick: move |_| on_pick.call(pick.clone()),
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinals() {
        let got: Vec<String> = [1, 2, 3, 4, 11, 12, 13, 21, 22, 103].into_iter().map(ordinal).collect();
        assert_eq!(got, ["1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "103rd"]);
    }
}
