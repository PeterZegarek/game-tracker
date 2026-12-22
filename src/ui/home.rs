//! Home: what you're playing, then every rated game as a wall of scores.
//! Drag sideways within a row to break ties, onto another row to re-score,
//! or onto the tray at the bottom to clear a score.

use dioxus::prelude::*;

use super::cover::Cover;
use super::{AppState, Modal, View, format_date, format_duration, score_color};
use crate::db::{Game, Status};

#[component]
pub fn HomeView() -> Element {
    let state = use_context::<AppState>();
    let _ = (state.revision)();
    let db = state.db();
    let playing = state.check(db.by_status(Status::Playing)).unwrap_or_default();
    let ranked = state.check(db.ranked()).unwrap_or_default();
    let unrated = state.check(db.unrated_finished()).unwrap_or_default();
    let platforms = state.platforms();
    let mut filter = use_signal(|| None::<i64>);

    let shown = |g: &Game| filter().is_none_or(|id| g.owned_on.contains(&id));
    // Overall rank, counted over every rated game so numbers don't jump when filtering.
    let numbered: Vec<(usize, Game)> = ranked.into_iter().enumerate().map(|(i, g)| (i + 1, g)).collect();
    let rated_count = numbered.len();

    rsx! {
        section { class: "now-playing",
            h2 { class: "eyebrow", "Now playing" }
            div { class: "now-playing-row",
                for game in playing {
                    NowPlayingCard { key: "{game.id}", game }
                }
                StartSomething {}
            }
        }

        section { class: "rankings-header",
            h1 { "Rankings" }
            span { class: "hint", "{rated_count} rated · drag sideways to break ties, onto another row to change the score" }
            div { class: "spacer" }
            if rated_count > 0 {
                button { class: "small", onclick: move |_| { let mut state = state; state.modal.set(Some(Modal::Share)) }, "Share image" }
            }
            if platforms.list.len() > 1 {
                div { class: "filter-chips", role: "group", "aria-label": "Platform filter",
                    button { class: if filter().is_none() { "chip on" } else { "chip" }, onclick: move |_| filter.set(None), "All" }
                    for tag in platforms.list.clone() {
                        button {
                            key: "{tag.platform.igdb_id}",
                            class: if filter() == Some(tag.platform.igdb_id) { "chip on" } else { "chip" },
                            onclick: move |_| filter.set(Some(tag.platform.igdb_id)),
                            "{tag.platform.abbreviation}"
                        }
                    }
                }
            }
        }

        div { class: "wall",
            for score in (1..=10).rev() {
                ScoreRow {
                    key: "{score}",
                    score,
                    games: numbered.iter().filter(|(_, g)| g.rating == Some(score) && shown(g)).cloned().collect::<Vec<_>>(),
                    total: numbered.iter().filter(|(_, g)| g.rating == Some(score)).count(),
                }
            }
            UnratedTray { games: unrated.into_iter().filter(|g| shown(g)).collect::<Vec<_>>() }
        }
    }
}

#[component]
fn ScoreRow(score: i64, games: Vec<(usize, Game)>, total: usize) -> Element {
    let state = use_context::<AppState>();
    let mut over = use_signal(|| false);
    let display = state.rating_display();
    let is_empty = games.is_empty();
    let label = if total == 1 { "1 game".to_string() } else { format!("{total} games") };

    let drop_before = move |target: i64| {
        if let Some(dragged) = (state.dragging)() {
            state.write(state.db().place_in_score(dragged, Some(score), Some(target)));
        }
    };

    rsx! {
        section {
            class: if over() { "score-row drop-target" } else { "score-row" },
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
                    state.write(state.db().place_in_score(dragged, Some(score), None));
                }
                state.dragging.set(None);
            },
            div { class: "score-label", style: "background: {score_color(score)}",
                span { class: "score-number", super::Rating { rating: score, display, star: 13 } }
                span { class: "score-count", "{label}" }
            }
            div { class: if is_empty { "score-games empty" } else { "score-games" },
                if is_empty {
                    span { class: "hint", "No games with this score" }
                }
                for (rank, game) in games {
                    Cover { key: "{game.id}", game, rank, on_drop_before: drop_before }
                }
            }
        }
    }
}

#[component]
fn UnratedTray(games: Vec<Game>) -> Element {
    let state = use_context::<AppState>();
    let mut over = use_signal(|| false);
    // Dropping on a tile in the tray means the same as dropping on the tray.
    let clear_score = move |_| {
        if let Some(dragged) = (state.dragging)() {
            state.write(state.db().place_in_score(dragged, None, None));
        }
    };
    rsx! {
        section {
            class: if over() { "tray drop-target" } else { "tray" },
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
                    state.write(state.db().place_in_score(dragged, None, None));
                }
                state.dragging.set(None);
            },
            div { class: "tray-label",
                span { class: "strong", "Finished, not rated" }
                span { class: "hint", "Drag one onto a row to score it." }
            }
            div { class: "score-games",
                for game in games {
                    Cover { key: "{game.id}", game, on_drop_before: clear_score }
                }
            }
        }
    }
}

#[component]
fn NowPlayingCard(game: Game) -> Element {
    let mut state = use_context::<AppState>();
    let id = game.id;
    let mut meta = Vec::new();
    let platforms = state.platforms();
    if let Some(tag) = game.owned_on.iter().find_map(|p| platforms.tag(*p)) {
        meta.push(tag.platform.abbreviation.clone());
    }
    if let Some(start) = &game.start_date {
        meta.push(format!("started {}", format_date(start)));
    }
    if let Some(ttb) = game.ttb_normally {
        meta.push(format!("typical {}", format_duration(ttb)));
    }
    let meta = meta.join(" · ");

    rsx! {
        div { class: "playing-card",
            Cover { game: game.clone(), small: true }
            div { class: "playing-text",
                button { class: "link-title", onclick: move |_| state.selected.set(Some(id)), "{game.title}" }
                span { class: "hint", "{meta}" }
            }
            button { class: "primary small", onclick: move |_| state.modal.set(Some(Modal::Finish(id))), "Finished" }
            button {
                class: "small",
                onclick: move |_| {
                    state.write(state.db().set_status(id, Status::Paused));
                    state.notify("Paused. It's under Backlog & lists.");
                },
                "Pause"
            }
        }
    }
}

#[component]
fn StartSomething() -> Element {
    let mut state = use_context::<AppState>();
    rsx! {
        button { class: "start-something", onclick: move |_| state.view.set(View::Lists),
            "Start something"
            br {}
            "from your backlog"
        }
    }
}
