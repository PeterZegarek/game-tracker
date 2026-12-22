//! Backlog & lists: the other statuses as shelves. The backlog keeps its
//! priority order; drag a game onto another shelf to change its status.

use dioxus::prelude::*;

use super::cover::Cover;
use super::{AppState, Modal, Platforms, format_duration};
use crate::db::{Game, Status};

#[component]
pub fn ListsView() -> Element {
    let mut state = use_context::<AppState>();
    let _ = (state.revision)();
    let db = state.db();
    let platforms = state.platforms();
    let shelves = [
        (Status::Playing, "Drag a game here to start it."),
        (Status::Backlog, "Owned. Drag to set what's next. ~ is the typical time to beat."),
        (Status::Wishlist, "Not owned yet."),
        (Status::Paused, "Started, on hold."),
        (Status::Dropped, "Not finishing."),
    ];

    rsx! {
        section { class: "page-header",
            h1 { "Backlog & lists" }
            span { class: "hint", "Drag a game onto another shelf to change its status." }
            div { class: "spacer" }
            button { class: "primary", onclick: move |_| state.modal.set(Some(Modal::Add)), "+ Add game" }
        }
        div { class: "shelves",
            for (status, hint) in shelves {
                Shelf {
                    key: "{status}",
                    status,
                    hint,
                    games: state.check(db.by_status(status)).unwrap_or_default(),
                    platforms: platforms.clone(),
                }
            }
        }
    }
}

#[component]
fn Shelf(status: Status, hint: &'static str, games: Vec<Game>, platforms: Platforms) -> Element {
    let state = use_context::<AppState>();
    let mut over = use_signal(|| false);
    let ranked = status == Status::Backlog;

    let drop_before = move |target: i64| {
        if let Some(dragged) = (state.dragging)() {
            state.write(state.db().place_in_status(dragged, status, Some(target)));
        }
    };

    rsx! {
        section {
            class: if over() { "shelf drop-target" } else { "shelf" },
            ondragover: move |e: DragEvent| {
                e.prevent_default();
                over.set(true);
            },
            ondragleave: move |_| over.set(false),
            ondrop: move |e: DragEvent| {
                e.prevent_default();
                over.set(false);
                let mut state = state;
                if let Some(dragged) = (state.dragging)() {
                    state.write(state.db().place_in_status(dragged, status, None));
                }
                state.dragging.set(None);
            },
            div { class: "shelf-label",
                span { class: "shelf-name", "{status.label()}" }
                span { class: "hint", "{hint}" }
            }
            div { class: "shelf-games",
                if games.is_empty() {
                    span { class: "hint", "Nothing here" }
                }
                for (i, game) in games.into_iter().enumerate() {
                    Cover {
                        key: "{game.id}",
                        caption: caption(&game, status),
                        rank: ranked.then_some(i + 1),
                        show_platform: true,
                        platforms: platforms.clone(),
                        on_drop_before: drop_before,
                        game,
                    }
                }
            }
        }
    }
}

fn caption(game: &Game, status: Status) -> String {
    match status {
        Status::Backlog => game.ttb_normally.map(|s| format!("~{}", format_duration(s))).unwrap_or_default(),
        Status::Paused => chrono::NaiveDateTime::parse_from_str(&game.updated_at, "%Y-%m-%d %H:%M:%S")
            .map(|d| format!("since {}", d.format("%b")))
            .unwrap_or_default(),
        _ => game.release_year.map(|y| y.to_string()).unwrap_or_default(),
    }
}
