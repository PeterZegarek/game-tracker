//! Years on Rankings: the dropdown that shows one year at a time, the buttons
//! that give a game its year, and the page for games without one.

use chrono::Datelike;
use dioxus::prelude::*;

use super::cabinet::{GameBox, SpineHours, count_text, total_hours_text};
use super::{AppState, format_rating};
use crate::db::Game;
use crate::shelf::Spot;

/// Which games Rankings shows.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Year {
    #[default]
    All,
    In(i32),
    /// The page for giving games a year.
    Without,
}

impl Year {
    fn name(self) -> String {
        match self {
            Year::All => "All time".to_string(),
            Year::In(year) => year.to_string(),
            Year::Without => "No year".to_string(),
        }
    }

    pub fn shows(self, game: &Game) -> bool {
        match self {
            Year::All => true,
            Year::In(year) => game.year() == Some(year),
            Year::Without => game.year().is_none(),
        }
    }
}

pub fn this_year() -> i32 {
    chrono::Local::now().year()
}

/// The years games were finished in, newest first.
fn years_of(games: &[Game]) -> Vec<i32> {
    let mut years: Vec<i32> = games.iter().filter_map(Game::year).collect();
    years.sort_unstable_by(|a, b| b.cmp(a));
    years.dedup();
    years
}

/// The dropdown. `games` is everything on Rankings; it stays away until one of
/// them has a year.
#[component]
pub fn YearMenu(games: Vec<Game>) -> Element {
    let mut state = use_context::<AppState>();
    let years = years_of(&games);
    let current = (state.year)();
    if years.is_empty() && current == Year::All {
        return rsx! {};
    }
    let open = (state.year_menu)();
    let mut choices = vec![Year::All];
    choices.extend(years.into_iter().map(Year::In));
    if games.iter().any(|g| g.year().is_none()) {
        choices.push(Year::Without);
    }
    rsx! {
        div {
            class: "pop-wrap",
            onkeydown: move |e: KeyboardEvent| {
                if e.key() == Key::Escape {
                    state.year_menu.set(false);
                }
            },
            if open {
                // A press anywhere else closes it.
                div { class: "pop-out", onclick: move |_| state.year_menu.set(false) }
            }
            button {
                class: if current == Year::All { "btn" } else { "btn on" },
                "aria-haspopup": "menu",
                "aria-expanded": "{open}",
                onclick: move |_| state.year_menu.set(!open),
                "{current.name()}"
                svg { width: "16", height: "16", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2.2", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true",
                    path { d: "m6 9.5 6 6 6-6" }
                }
            }
            if open {
                div { class: "years", role: "menu", "aria-label": "Year",
                    for year in choices {
                        div { key: "{year:?}", role: "none",
                            if year == Year::Without {
                                hr {}
                            }
                            button {
                                role: "menuitemradio",
                                "aria-checked": "{year == current}",
                                onclick: move |_| {
                                    state.year.set(year);
                                    state.year_menu.set(false);
                                    document::eval("scrollTo(0, 0)");
                                },
                                "{year.name()}"
                                small { "{count_text(games.iter().filter(|g| year.shows(g)).count())}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// "Your 2025", with what's in it. `games` is best first.
#[component]
pub fn YearHead(year: i32, games: Vec<Game>, hours_on: bool) -> Element {
    let hours: f64 = games.iter().filter_map(|g| SpineHours::Mine.of(g)).sum();
    let full = games.iter().filter(|g| g.completed_100).count();
    let best = games.first().filter(|g| g.rating.is_some() && games.len() > 1);
    rsx! {
        div { class: "year-head",
            h2 { "Your {year}" }
            span { "{count_text(games.len())}" }
            if hours_on && hours > 0.0 {
                span { "{total_hours_text(hours)}" }
            }
            if full > 0 {
                span { "{full} at 100%" }
            }
            if let Some(best) = best {
                span { class: "soft", "Your best: {best.title}" }
            }
        }
    }
}

/// Buttons for the last four years and a list of the earlier ones.
#[component]
pub fn YearPills(value: Option<i32>, on_pick: EventHandler<Option<i32>>) -> Element {
    let now = this_year();
    let recent = now - 3..=now;
    let older = value.filter(|y| !recent.contains(y));
    // One further back, or ahead, is in the list too, so it shows as picked.
    let mut earlier: Vec<i32> = (now - 48..now - 3).rev().collect();
    earlier.extend(older.filter(|y| !earlier.contains(y)));
    rsx! {
        div { class: "row year-row", role: "group", "aria-label": "Year",
            for year in recent.rev() {
                button {
                    key: "{year}",
                    class: if value == Some(year) { "btn on" } else { "btn" },
                    "aria-pressed": "{value == Some(year)}",
                    onclick: move |_| on_pick.call(Some(year)),
                    "{year}"
                }
            }
            select {
                class: if older.is_some() { "on" } else { "" },
                "aria-label": "An earlier year",
                onchange: move |e| on_pick.call(e.value().parse().ok()),
                option { value: "", selected: older.is_none(), "Earlier" }
                for year in earlier {
                    option { key: "{year}", value: "{year}", selected: older == Some(year), "{year}" }
                }
            }
        }
    }
}

/// The year of a game with a finish date, which sets it.
#[component]
pub fn YearLock(game: Game) -> Element {
    let year = game.year();
    // Only while the date is new: saving it lets go of the picked year.
    let picked = game.finish_year.filter(|picked| Some(*picked) != year);
    rsx! {
        div { class: "row",
            span { class: "year-lock", title: "Set by the finish date. Clear the date to pick a year yourself.",
                svg { width: "16", height: "16", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2.2", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true",
                    rect { x: "5", y: "11", width: "14", height: "9.5", rx: "2.5" }
                    path { d: "M8 11V8a4 4 0 0 1 8 0v3" }
                }
                "{year.unwrap_or_default()}"
            }
        }
        if let Some(picked) = picked {
            span { class: "soft year-note", role: "status", "You had picked {picked}. The finish date sets the year now." }
        }
    }
}

/// Every game without a year, to put several in one at once.
#[component]
pub fn NoYear(games: Vec<Game>) -> Element {
    let state = use_context::<AppState>();
    let mut checked = use_signal(Vec::<i64>::new);
    let display = state.rating_display();
    let hours_on = !state.config.read().hide_hours;
    if games.is_empty() {
        return rsx! {
            div { class: "year-head",
                h2 { "No year" }
                p { class: "soft", "Every game has a year now." }
            }
        };
    }
    // Only the ones on the page, as the platform buttons can hide some.
    let picked: Vec<i64> = games.iter().map(|g| g.id).filter(|id| checked.read().contains(id)).collect();
    let n = picked.len();
    rsx! {
        div { class: "year-head",
            h2 { "No year" }
            p { class: "soft", "Leave them, or check a few and pick a year for all of them at once." }
        }
        div { class: if n > 0 { "mini-cab add-cab no-year picking" } else { "mini-cab add-cab no-year" },
            div { class: "add-results",
                for game in games {
                    div { key: "{game.id}", class: "add-item imp-item",
                        div { class: "add-stand",
                            GameBox {
                                game: game.clone(),
                                height: 176.0,
                                spot: Spot { index: 0, front: true, flip: false },
                                hours: SpineHours::Mine.of(&game).filter(|_| hours_on),
                                kind: SpineHours::Mine,
                                margin: 0.0,
                                drag: false,
                                checked: checked.read().contains(&game.id),
                                on_pick: move |id| {
                                    let mut checked = checked.write();
                                    match checked.iter().position(|x| *x == id) {
                                        Some(at) => {
                                            checked.remove(at);
                                        }
                                        None => checked.push(id),
                                    }
                                },
                            }
                        }
                        div { class: "add-name", "{game.title}" }
                        div { class: "soft add-note",
                            match game.rating {
                                Some(r) => format!("Scored {}", format_rating(r, display)),
                                None => "Not rated".to_string(),
                            }
                        }
                    }
                }
            }
        }
        if n > 0 {
            section { class: "pickbar put", "aria-label": "Pick a year",
                div { class: "imp-bar",
                    h2 { "{count_text(n)} checked" }
                    YearPills {
                        value: None,
                        on_pick: move |year: Option<i32>| {
                            let Some(year) = year else { return };
                            if state.check(state.db().set_finish_year(&picked, year)).is_some() {
                                checked.write().clear();
                                state.notify(format!("{} put in {year}", count_text(n)));
                                state.refresh();
                            }
                        },
                    }
                    span { class: "fill" }
                    button { class: "btn plain", onclick: move |_| checked.write().clear(), "Uncheck" }
                }
            }
        }
    }
}
