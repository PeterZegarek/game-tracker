//! All rated games, grouped by score. Within a score, drag to break ties.

use dioxus::prelude::*;

use super::sortable::SortableList;
use super::{AppState, format_rating};
use crate::db::{Game, SortColumn};

#[component]
pub fn RankingView() -> Element {
    let state = use_context::<AppState>();
    let _ = (state.revision)();
    let games = state.check(state.db().ranked()).unwrap_or_default();
    let display = state.rating_display();

    // Group by score, best first. `ranked()` already returns them in order.
    let mut groups: Vec<(i64, Vec<Game>)> = Vec::new();
    for game in games {
        let score = game.rating.unwrap_or(0);
        match groups.last_mut() {
            Some((s, list)) if *s == score => list.push(game),
            _ => groups.push((score, vec![game])),
        }
    }

    let reorder = move |ids: Vec<i64>| {
        state.check(state.db().reorder(SortColumn::RankInScore, &ids));
        state.refresh();
    };

    // Overall position of the first game in each group.
    let mut next_number = 1;

    rsx! {
        header { class: "view-header",
            h1 { "Rankings" }
            p { class: "hint", "Drag games within a score to put them in order." }
        }
        if groups.is_empty() {
            div { class: "empty", p { "Rate a game to see it here." } }
        }
        for (score, list) in groups {
            section { key: "{score}", class: "score-group",
                h2 { "{format_rating(score, display)}" }
                SortableList {
                    start_number: {
                        let first = next_number;
                        next_number += list.len();
                        first
                    },
                    games: list,
                    on_reorder: reorder,
                }
            }
        }
    }
}
