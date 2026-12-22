//! Side panel for viewing and editing one game.

use dioxus::prelude::*;

use super::cover::Cover;
use super::{AppState, format_duration, format_rating, score_color};
use crate::db::{Game, HoursCategory, Status};
use crate::igdb;

#[component]
pub fn GameDetail(id: i64) -> Element {
    let mut state = use_context::<AppState>();
    // An editable copy. Changes are written to the database on Save.
    let mut draft = use_signal(|| state.check(state.db().get(id)).flatten());
    let mut confirm_delete = use_signal(|| false);
    let mut fetching = use_signal(|| false);

    let Some(game) = draft() else {
        return rsx! {};
    };
    let _ = (state.revision)();
    let db = state.db();
    let display = state.rating_display();
    let platforms = state.platforms();
    let ranked = state.check(db.ranked()).unwrap_or_default();
    // Where the saved copy sits: overall and within its score.
    let saved = state.check(db.get(id)).flatten();
    let position = saved.as_ref().and_then(|s| s.rating).map(|score| {
        let overall = ranked.iter().position(|g| g.id == id).map_or(0, |p| p + 1);
        let same: Vec<_> = ranked.iter().filter(|g| g.rating == Some(score)).collect();
        let within = same.iter().position(|g| g.id == id).map_or(0, |p| p + 1);
        (score, overall, within, same.len())
    });
    let base_games: Vec<Game> = state
        .check(db.all())
        .unwrap_or_default()
        .into_iter()
        .filter(|g| !g.is_dlc && g.id != id)
        .collect();

    // Helper so each field's handler stays one line.
    let mut edit = move |change: &dyn Fn(&mut Game)| {
        if let Some(g) = draft.write().as_mut() {
            change(g);
        }
    };

    let save = move |_| {
        if let Some(game) = draft()
            && state.check(state.db().update(&game)).is_some()
        {
            draft.set(state.check(state.db().get(id)).flatten());
            state.notify("Saved");
            state.refresh();
        }
    };

    let delete = move |_| {
        if !confirm_delete() {
            confirm_delete.set(true);
            return;
        }
        if state.check(state.db().delete(id)).is_some() {
            state.notify("Deleted");
            state.selected.set(None);
            state.refresh();
        }
    };

    let refresh_estimate = move |_| {
        let Some(igdb_id) = draft().and_then(|g| g.igdb_id) else { return };
        let creds = state.credentials();
        fetching.set(true);
        spawn(async move {
            match igdb::time_to_beat(&creds, igdb_id).await {
                Ok(ttb) => {
                    let ttb = ttb.unwrap_or_default();
                    state.check(state.db().set_time_to_beat(id, ttb.hastily, ttb.normally, ttb.completely));
                    if let Some(g) = draft.write().as_mut() {
                        g.ttb_hastily = ttb.hastily;
                        g.ttb_normally = ttb.normally;
                        g.ttb_completely = ttb.completely;
                    }
                    if ttb == Default::default() {
                        state.notify("The catalog has no time-to-beat data for this game yet");
                    }
                    state.refresh();
                }
                Err(message) => state.error(message),
            }
            fetching.set(false);
        });
    };

    let nudge = move |delta: i64| state.write(state.db().nudge_rank(id, delta));

    let typical: Vec<String> = [("rushed", game.ttb_hastily), ("normal", game.ttb_normally), ("completionist", game.ttb_completely)]
        .into_iter()
        .filter_map(|(label, s)| s.map(|s| format!("{label} {}", format_duration(s))))
        .collect();
    // Platforms offered as chips: the user's own, plus any already on the game.
    let platform_chips: Vec<_> = platforms
        .list
        .iter()
        .filter(|t| !t.platform.used_to_own || game.owned_on.contains(&t.platform.igdb_id))
        .cloned()
        .collect();

    rsx! {
        aside { class: "detail", "aria-label": "Game details",
            div { class: "detail-header",
                Cover { game: game.clone() }
                div { class: "detail-heading",
                    div { class: "detail-title-row",
                        input {
                            class: "title-input",
                            "aria-label": "Title",
                            value: "{game.title}",
                            oninput: move |e| edit(&|g| g.title = e.value()),
                        }
                        button { class: "close", "aria-label": "Close", onclick: move |_| state.selected.set(None), "×" }
                    }
                    if let Some(year) = game.release_year {
                        span { class: "hint", "{year}" }
                    }
                    if let Some((score, overall, within, count)) = position {
                        div { class: "inline",
                            span { class: "score-pill", style: "background: {score_color(score)}", super::Rating { rating: score, display, star: 15 } }
                            span { class: "small-text", "#{overall} overall · {within} of {count}" }
                        }
                        if count > 1 {
                            div { class: "inline",
                                button { class: "small", disabled: within <= 1, onclick: move |_| nudge(-1), "Up" }
                                button { class: "small", disabled: within >= count, onclick: move |_| nudge(1), "Down" }
                            }
                        }
                    }
                }
            }

            div { class: "two-col",
                label { class: "field",
                    span { "Status" }
                    select {
                        onchange: move |e| {
                            let status = Status::parse(&e.value()).unwrap_or(Status::Backlog);
                            edit(&|g| g.status = status);
                        },
                        for status in Status::ALL {
                            option { value: status.as_str(), selected: game.status == status, "{status.label()}" }
                        }
                    }
                }
                label { class: "field",
                    span { "Score" }
                    select {
                        onchange: move |e| {
                            let rating = e.value().parse::<i64>().ok();
                            edit(&|g| g.rating = rating);
                        },
                        option { value: "", selected: game.rating.is_none(), "Not rated" }
                        for score in (1..=10).rev() {
                            option { value: "{score}", selected: game.rating == Some(score), "{format_rating(score, display)}" }
                        }
                    }
                }
            }

            div { class: "field",
                span { "I have it on" }
                div { class: "inline",
                    if platform_chips.is_empty() {
                        span { class: "hint", "Pick your platforms in Settings first." }
                    }
                    for tag in platform_chips {
                        button {
                            key: "{tag.platform.igdb_id}",
                            class: if game.owned_on.contains(&tag.platform.igdb_id) { "chip on" } else { "chip" },
                            onclick: move |_| {
                                let pid = tag.platform.igdb_id;
                                edit(&|g| {
                                    if let Some(i) = g.owned_on.iter().position(|x| *x == pid) {
                                        g.owned_on.remove(i);
                                    } else {
                                        g.owned_on.push(pid);
                                    }
                                });
                            },
                            "{tag.platform.name}"
                        }
                    }
                }
            }

            label { class: "checkbox",
                input { r#type: "checkbox", checked: game.completed_100, onchange: move |e| edit(&|g| g.completed_100 = e.checked()) }
                " Completed 100%"
                span { class: "hint", " (badge shows everywhere)" }
            }

            section { class: "run-box",
                div { class: "run-box-head",
                    span { class: "strong", "Your run" }
                    span { class: "hint", "All optional" }
                }
                div { class: "two-col",
                    label { class: "field",
                        span { "Hours" }
                        input {
                            r#type: "number",
                            min: "0",
                            step: "0.5",
                            value: game.hours.map(|h| h.to_string()).unwrap_or_default(),
                            // On change, not on every keystroke, so typing "1." isn't cleared.
                            onchange: move |e| {
                                let hours = e.value().trim().parse::<f64>().ok();
                                edit(&|g| g.hours = hours);
                            },
                        }
                    }
                    label { class: "field",
                        span { "Run type" }
                        select {
                            onchange: move |e| {
                                let category = HoursCategory::parse(&e.value());
                                edit(&|g| g.hours_category = category);
                            },
                            option { value: "", selected: game.hours_category.is_none(), "—" }
                            for category in HoursCategory::ALL {
                                option { value: category.as_str(), selected: game.hours_category == Some(category), "{category.label()}" }
                            }
                        }
                    }
                    label { class: "field",
                        span { "Started" }
                        input {
                            r#type: "date",
                            value: game.start_date.clone().unwrap_or_default(),
                            oninput: move |e| edit(&|g| g.start_date = Some(e.value())),
                        }
                    }
                    label { class: "field",
                        span { "Finished" }
                        input {
                            r#type: "date",
                            value: game.end_date.clone().unwrap_or_default(),
                            oninput: move |e| edit(&|g| g.end_date = Some(e.value())),
                        }
                    }
                }
                div { class: "inline",
                    if typical.is_empty() {
                        span { class: "hint", "No typical time to beat" }
                    } else {
                        span { class: "hint", "Typical: {typical.join(\" · \")}" }
                    }
                    if game.igdb_id.is_some() {
                        button { class: "small", disabled: fetching(), onclick: refresh_estimate,
                            if fetching() { "Fetching…" } else { "Refresh" }
                        }
                    }
                }
            }

            label { class: "field",
                span { "Thoughts" }
                textarea {
                    rows: "4",
                    placeholder: "Optional",
                    value: "{game.thoughts}",
                    oninput: move |e| edit(&|g| g.thoughts = e.value()),
                }
            }

            div { class: "field",
                label { class: "checkbox",
                    input { r#type: "checkbox", checked: game.is_dlc, onchange: move |e| edit(&|g| g.is_dlc = e.checked()) }
                    " This is DLC"
                }
                if game.is_dlc {
                    select {
                        "aria-label": "Base game",
                        onchange: move |e| {
                            let parent = e.value().parse::<i64>().ok();
                            edit(&|g| g.parent_id = parent);
                        },
                        option { value: "", selected: game.parent_id.is_none(), "Base game…" }
                        for base in base_games {
                            option { value: "{base.id}", selected: game.parent_id == Some(base.id), "{base.title}" }
                        }
                    }
                }
            }

            div { class: "spacer-v" }
            div { class: "detail-actions",
                button { class: "danger", onclick: delete,
                    if confirm_delete() { "Click again to delete" } else { "Delete" }
                }
                button { class: "primary", onclick: save, "Save" }
            }
        }
    }
}
