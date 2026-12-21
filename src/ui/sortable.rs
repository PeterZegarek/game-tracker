//! A vertical list that can be reordered by dragging rows (HTML drag-and-drop)
//! or with the arrow buttons. Used by the backlog and the rankings.

use dioxus::prelude::*;

use super::library::{Badges, Cover};
use super::{AppState, format_duration, format_rating};
use crate::db::Game;

#[component]
pub fn SortableList(
    games: Vec<Game>,
    /// Called with every id in the new order after a move.
    on_reorder: EventHandler<Vec<i64>>,
    /// Number shown before the first row (1 for the top of a list).
    start_number: Option<usize>,
) -> Element {
    let mut state = use_context::<AppState>();
    let mut dragging = use_signal(|| None::<usize>);
    let mut drop_target = use_signal(|| None::<usize>);
    let display = state.rating_display();
    let start = start_number.unwrap_or(1);
    let count = games.len();

    let ids: Vec<i64> = games.iter().map(|g| g.id).collect();
    // Moves the row at `from` so it ends up at index `to`, then reports the new order.
    let move_row = use_callback(move |(ids, from, to): (Vec<i64>, usize, usize)| {
        if from == to || from >= ids.len() || to >= ids.len() {
            return;
        }
        let mut order = ids;
        let id = order.remove(from);
        order.insert(to, id);
        on_reorder.call(order);
    });

    rsx! {
        ol { class: "sortable",
            for (index, game) in games.into_iter().enumerate() {
                li {
                    key: "{game.id}",
                    class: if drop_target() == Some(index) && dragging() != Some(index) { "row drop-target" } else if dragging() == Some(index) { "row dragging" } else { "row" },
                    draggable: "true",
                    ondragstart: move |event: DragEvent| {
                        // Some webviews only start a drag when data is attached.
                        let _ = event.data_transfer().set_data("text/plain", &index.to_string());
                        dragging.set(Some(index));
                    },
                    ondragover: move |event: DragEvent| {
                        event.prevent_default(); // Required to allow dropping here.
                        drop_target.set(Some(index));
                    },
                    ondrop: {
                        let ids = ids.clone();
                        move |event: DragEvent| {
                            event.prevent_default();
                            if let Some(from) = dragging() {
                                move_row.call((ids.clone(), from, index));
                            }
                            dragging.set(None);
                            drop_target.set(None);
                        }
                    },
                    ondragend: move |_| {
                        dragging.set(None);
                        drop_target.set(None);
                    },
                    span { class: "drag-handle", title: "Drag to reorder", "⠿" }
                    span { class: "position", "{start + index}" }
                    Cover { url: game.cover_url.clone(), title: game.title.clone(), small: true }
                    div {
                        class: "row-main",
                        onclick: move |_| state.selected.set(Some(game.id)),
                        div { class: "row-title", "{game.title}" }
                        div { class: "row-meta",
                            if !game.platforms.is_empty() {
                                span { "{game.platforms}" }
                            }
                            if let Some(rating) = game.rating {
                                span { class: "rating", "{format_rating(rating, display)}" }
                            }
                            if let Some(seconds) = game.ttb_normally {
                                span { title: "Typical time to beat (IGDB)", "~{format_duration(seconds)}" }
                            }
                        }
                    }
                    Badges { game: game.clone() }
                    div { class: "row-buttons",
                        button {
                            title: "Move to top",
                            disabled: index == 0,
                            onclick: {
                                let ids = ids.clone();
                                move |_| move_row.call((ids.clone(), index, 0))
                            },
                            "⤒"
                        }
                        button {
                            title: "Move up",
                            disabled: index == 0,
                            onclick: {
                                let ids = ids.clone();
                                move |_| move_row.call((ids.clone(), index, index.saturating_sub(1)))
                            },
                            "↑"
                        }
                        button {
                            title: "Move down",
                            disabled: index + 1 == count,
                            onclick: {
                                let ids = ids.clone();
                                move |_| move_row.call((ids.clone(), index, index + 1))
                            },
                            "↓"
                        }
                    }
                }
            }
        }
    }
}
