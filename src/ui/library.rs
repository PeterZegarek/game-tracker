//! Grid of game cards for one status (Playing, Wishlist, Finished, ...).

use dioxus::prelude::*;

use super::{AppState, View, format_rating};
use crate::db::{Game, Status};

#[component]
pub fn LibraryView(status: Status) -> Element {
    let mut state = use_context::<AppState>();
    let _ = (state.revision)(); // Re-render whenever data changes.
    let games = state
        .check(state.db().by_status(status))
        .unwrap_or_default();

    rsx! {
        header { class: "view-header",
            h1 { "{status.label()}" }
            span { class: "count", "{games.len()}" }
        }
        if games.is_empty() {
            div { class: "empty",
                p { "Nothing here yet." }
                button { onclick: move |_| state.view.set(View::AddGame), "Add a game" }
            }
        } else {
            div { class: "card-grid",
                for game in games {
                    GameCard { key: "{game.id}", game }
                }
            }
        }
    }
}

#[component]
pub fn GameCard(game: Game) -> Element {
    let mut state = use_context::<AppState>();
    let display = state.rating_display();
    let id = game.id;

    rsx! {
        div { class: "card", onclick: move |_| state.selected.set(Some(id)),
            Cover { url: game.cover_url.clone(), title: game.title.clone() }
            div { class: "card-body",
                div { class: "card-title", "{game.title}" }
                div { class: "card-meta",
                    if !game.platforms.is_empty() {
                        span { "{game.platforms}" }
                    }
                    if let Some(rating) = game.rating {
                        span { class: "rating", "{format_rating(rating, display)}" }
                    }
                }
                Badges { game: game.clone() }
            }
        }
    }
}

#[component]
pub fn Badges(game: Game) -> Element {
    rsx! {
        div { class: "badges",
            if game.completed_100 {
                span { class: "badge gold", title: "100% complete", "100%" }
            }
            if game.is_dlc {
                span { class: "badge", "DLC" }
            }
        }
    }
}

#[component]
pub fn Cover(url: Option<String>, title: String, small: Option<bool>) -> Element {
    let class = if small.unwrap_or(false) {
        "cover small"
    } else {
        "cover"
    };
    match url {
        Some(url) => rsx! { img { class, src: "{url}", alt: "{title}" } },
        None => {
            let initial = title
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string();
            rsx! { div { class: "{class} placeholder", "{initial}" } }
        }
    }
}
