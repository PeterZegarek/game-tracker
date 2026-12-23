//! Rankings: what you're playing on top, then a shelf per score, 10 to 1,
//! and the finished games that have no score yet. Position on a shelf is the
//! rank. Drag a box to another shelf to re-score it, or along its shelf to
//! break a tie.

use dioxus::prelude::*;

use super::cabinet::{Cabinet, HoursSwitch, NowPlaying, Shelf, ShelfKey, Sizes, SpineHours, count_text, score_height, score_label, total_hours_text};
use super::{AppState, Modal, format_rating};
use crate::db::{Game, Status};
use crate::platforms::everyday_name;

#[component]
pub fn HomeView() -> Element {
    let mut state = use_context::<AppState>();
    let _ = (state.revision)();
    let db = state.db();
    let playing = state.check(db.by_status(Status::Playing)).unwrap_or_default();
    let ranked = state.check(db.ranked()).unwrap_or_default();
    let unrated = state.check(db.unrated_finished()).unwrap_or_default();
    let platforms = state.platforms();
    let mut filter = use_signal(|| None::<i64>);
    let display = state.rating_display();
    let hours_on = !state.config.read().hide_hours;
    let sizes = Sizes::new((state.case_width)());
    let dragging = (state.dragging)().is_some();

    let shown = |g: &Game| filter().is_none_or(|id| g.owned_on.contains(&id));
    let rated_any = !ranked.is_empty();

    let tools = rsx! {
        if platforms.list.len() > 1 {
            div { class: "row", role: "group", "aria-label": "Show games on",
                button {
                    class: if filter().is_none() { "btn on" } else { "btn" },
                    "aria-pressed": if filter().is_none() { "true" } else { "false" },
                    onclick: move |_| filter.set(None),
                    "All"
                }
                for tag in platforms.list.clone() {
                    {
                        let id = tag.platform.igdb_id;
                        let on = filter() == Some(id);
                        rsx! {
                            button {
                                key: "{id}",
                                class: if on { "btn on" } else { "btn" },
                                "aria-pressed": if on { "true" } else { "false" },
                                onclick: move |_| filter.set(Some(id)),
                                "{everyday_name(&tag.platform)}"
                            }
                        }
                    }
                }
            }
            span { style: "width: 8px" }
        }
        HoursSwitch {}
        if rated_any {
            button { class: "btn", onclick: move |_| state.modal.set(Some(Modal::Share)), "Share image" }
        }
    };

    let place = move |score: Option<i64>, (id, before): (i64, Option<i64>)| {
        let old = state.db().get(id).ok().flatten();
        state.write(state.db().place_in_score(id, score, before));
        if let Some(old) = old
            && (old.rating != score || old.status != Status::Finished)
        {
            let display = state.rating_display();
            state.notify(match score {
                Some(s) => format!("{} is now {}", old.title, format_rating(s, display)),
                None => format!("{} has no score now", old.title),
            });
        }
    };

    let first_run = rsx! {
        div { class: "first",
            span { "Finish a game and it lands here" }
            button { class: "btn pri", onclick: move |_| state.modal.set(Some(Modal::Add)), "Add a game" }
        }
    };

    let unrated: Vec<Game> = unrated.into_iter().filter(|g| shown(g)).collect();

    rsx! {
        h1 { class: "vh", "Rankings" }
        NowPlaying { games: playing, sizes, accepts_drop: false, tools }
        Cabinet {
            for score in (1..=10).rev() {
                {
                    let games: Vec<Game> = ranked.iter().filter(|g| g.rating == Some(score) && shown(g)).cloned().collect();
                    let hours: f64 = games.iter().filter_map(|g| SpineHours::Mine.of(g)).sum();
                    let mut info = count_text(games.len());
                    if hours_on && hours > 0.0 {
                        info = format!("{info}, {}", total_hours_text(hours));
                    }
                    rsx! {
                        Shelf {
                            key: "{score}",
                            shelf: ShelfKey::Score(score),
                            games,
                            base_height: score_height(score),
                            sizes,
                            label: score_label(score, display),
                            info,
                            kind: SpineHours::Mine,
                            hours_on,
                            bright: score == 10,
                            empty: if score == 10 && !rated_any { Some(first_run.clone()) } else { None },
                            on_drop: move |drop| place(Some(score), drop),
                        }
                    }
                }
            }
            if !unrated.is_empty() || dragging {
                Shelf {
                    shelf: ShelfKey::Unrated,
                    info: count_text(unrated.len()),
                    games: unrated,
                    base_height: 140.0,
                    sizes,
                    label: rsx! { "Not rated" },
                    small_label: true,
                    hint: "Drag one up to a shelf to score it".to_string(),
                    kind: SpineHours::Mine,
                    hours_on,
                    on_drop: move |drop| place(None, drop),
                }
            }
        }
        p { class: "soft credit",
            "Game info and covers from "
            // A button, so the page never navigates inside the app window.
            button {
                class: "credit-link",
                onclick: move |_| super::open_in_browser("https://www.igdb.com"),
                "IGDB"
            }
        }
    }
}
