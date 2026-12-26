//! "What's new": opens by itself once after an update to a new main version,
//! such as 0.8 to 0.9, and from Settings after that. Write its cards again for
//! each of those versions. Small fixes only get a message at the bottom.

use dioxus::prelude::*;

use super::cabinet::{GameBox, SpineHours, color_of};
use super::duel::games_of;
use super::years::{Year, this_year};
use super::{AppState, Modal, Rating, View};
use crate::cover_color::NEUTRAL;
use crate::db::Game;
use crate::shelf::Spot;
use crate::update::{RELEASES, VERSION};

/// A drawn shelf with a feature's name, what it does, and a button to try it.
fn card(wide: bool, boxes: Element, label: Element, slab: &str, name: &str, about: &str, button: Element) -> Element {
    rsx! {
        section { class: if wide { "news wide" } else { "news" },
            div { class: "mini-cab", "aria-hidden": "true",
                div { class: "line", {boxes} }
                div { class: "slab",
                    b { {label} }
                    span { "{slab}" }
                }
            }
            h3 { "{name}" }
            p { "{about}" }
            div { class: "row", {button} }
        }
    }
}

/// `updated` is whether it opened by itself after an update.
#[component]
pub fn WhatsNew(updated: bool) -> Element {
    let mut state = use_context::<AppState>();
    let ranked = state.check(state.db().ranked()).unwrap_or_default();
    let unrated = state.check(state.db().unrated_finished()).unwrap_or_default();
    let display = state.rating_display();
    let hours_on = !state.config.read().hide_hours;
    let now = this_year();

    let everything = || ranked.iter().chain(&unrated);
    let any_games = everything().next().is_some();
    let any_years = everything().any(|g| g.year().is_some());
    let mut demo: Vec<Game> = ranked.iter().filter(|g| g.year() == Some(now)).take(3).cloned().collect();
    if demo.is_empty() {
        demo = ranked.iter().take(3).cloned().collect();
    }
    // The fullest shelf, the best one if several are.
    let shelf = |s: i64| ranked.iter().filter(move |g| g.rating == Some(s));
    let fullest = (1..=10).max_by_key(|s| shelf(*s).count()).filter(|s| shelf(*s).count() > 1);
    let pair: Vec<Game> = fullest.map(|s| shelf(s).take(2).cloned().collect()).unwrap_or_default();
    let sortable = fullest.filter(|s| shelf(*s).count() > 2);

    // For the search card: games with a cover that the other two don't show.
    let has_keys = state.config.read().has_igdb_credentials();
    let library = state.check(state.db().all()).unwrap_or_default();
    let mut found: Vec<Game> = library.into_iter().filter(|g| g.cover_url.is_some()).collect();
    found.sort_by_key(|g| demo.iter().chain(&pair).any(|x| x.id == g.id));
    found.truncate(5);

    let small = move |game: &Game, margin: f64| {
        rsx! {
            GameBox {
                key: "{game.id}",
                game: game.clone(),
                height: 176.0,
                spot: Spot { index: 0, front: true, flip: false },
                hours: SpineHours::Mine.of(game).filter(|_| hours_on),
                kind: SpineHours::Mine,
                margin,
                drag: false,
                sample: true,
            }
        }
    };
    let color = |game: Option<&Game>| game.map(color_of).unwrap_or_else(|| NEUTRAL.to_string());
    let (left, right) = (color(demo.first()), color(pair.last()));
    let mut close = move || state.modal.set(None);

    let see_years = move |_| {
        close();
        state.selected.set(None);
        state.view.set(View::Rankings);
        state.year.set(if any_years { Year::All } else { Year::Without });
        state.year_menu.set(any_years);
        document::eval("scrollTo(0, 0)");
    };

    rsx! {
        div {
            class: "ov",
            tabindex: "-1",
            role: "dialog",
            "aria-modal": "true",
            "aria-label": "What’s new",
            onkeydown: move |e: KeyboardEvent| if e.key() == Key::Escape { close() },
            div { class: "ov-bg", style: "background: radial-gradient(55% 60% at 25% 35%, {left}40, transparent), radial-gradient(55% 60% at 78% 35%, {right}40, transparent), #0f0e11" }
            div { class: "sheet news-sheet",
                div { class: "fin-head",
                    div {
                        p { class: "soft", style: "font-size: 17px; margin-bottom: 6px", if updated { "Updated to {VERSION}" } else { "Version {VERSION}" } }
                        h2 { class: "fin-title", "What’s new" }
                    }
                    button {
                        class: "btn pri lg",
                        onmounted: |e| async move { let _ = e.set_focus(true).await; },
                        onclick: move |_| close(),
                        "Got it"
                    }
                }
                div { class: "news-two",
                    {card(
                        true,
                        rsx! {
                            for game in &found {
                                {small(game, 14.0)}
                            }
                        },
                        rsx! { "Ready" },
                        "Nothing to set up",
                        "Game search just works",
                        if has_keys {
                            "New people don’t need Twitch keys anymore, as the app now has a search server of its own. Yours still work and go straight to IGDB. Keep them, or remove them in Settings."
                        } else {
                            "No more Twitch keys. The app now has a search server of its own, so finding games and their covers works from the start."
                        },
                        if has_keys {
                            rsx! { button { class: "btn", onclick: move |_| state.open_own_keys(), "See your keys" } }
                        } else {
                            rsx! { button { class: "btn", onclick: move |_| state.modal.set(Some(Modal::Add)), "Find a game" } }
                        },
                    )}
                    {card(
                        false,
                        rsx! {
                            for game in &demo {
                                {small(game, 14.0)}
                            }
                        },
                        rsx! { span { class: "news-year", "{now}" } },
                        "Your year, on its own shelves",
                        "Years",
                        if any_years {
                            "See your rankings one year at a time. Games with a finish date are already in theirs. For the rest, just pick a year if you like."
                        } else {
                            "See your rankings one year at a time. Give a game a year, or let its finish date do it. Until then nothing changes."
                        },
                        rsx! {
                            if any_games {
                                button { class: "btn", onclick: see_years, if any_years { "See your years" } else { "Give games a year" } }
                            }
                        },
                    )}
                    {card(
                        false,
                        rsx! {
                            for (i, game) in pair.iter().enumerate() {
                                if i > 0 {
                                    b { class: "or", "or" }
                                }
                                {small(game, 0.0)}
                            }
                        },
                        match fullest {
                            Some(s) => rsx! { Rating { rating: s, display, star: 22 } },
                            None => rsx! {},
                        },
                        "Two at a time, until it’s in order",
                        "Which is better?",
                        "Sort a crowded shelf by picking between two games. It’s on the edge of any shelf with three or more, and there when you finish a game.",
                        match sortable {
                            Some(s) => rsx! {
                                button { class: "btn", onclick: move |_| state.modal.set(Some(Modal::Sort(s))), "Sort your {games_of(s, display)}" }
                            },
                            None => rsx! {},
                        },
                    )}
                }
                p { class: "soft news-foot",
                    "You can find this again in Settings, under Updates and help. "
                    button { class: "credit-link", onclick: move |_| super::open_in_browser(&format!("{RELEASES}/tag/v{VERSION}")), "Every change" }
                }
            }
        }
    }
}
