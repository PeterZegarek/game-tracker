//! The owned backlog, in priority order. Drag rows to reprioritize.

use dioxus::prelude::*;

use super::sortable::SortableList;
use super::{AppState, View};
use crate::db::{SortColumn, Status};

#[component]
pub fn BacklogView() -> Element {
    let mut state = use_context::<AppState>();
    let _ = (state.revision)();
    let games = state
        .check(state.db().by_status(Status::Backlog))
        .unwrap_or_default();

    let reorder = move |ids: Vec<i64>| {
        state.check(state.db().reorder(SortColumn::Backlog, &ids));
        state.refresh();
    };

    rsx! {
        header { class: "view-header",
            h1 { "Backlog" }
            span { class: "count", "{games.len()}" }
            p { class: "hint", "Games you own and haven't started. Drag to set what's next." }
        }
        if games.is_empty() {
            div { class: "empty",
                p { "Your backlog is empty." }
                button { onclick: move |_| state.view.set(View::AddGame), "Add a game" }
            }
        } else {
            SortableList { games, on_reorder: reorder }
        }
    }
}
