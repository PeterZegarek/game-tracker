//! Side panel for viewing and editing one game.

use dioxus::prelude::*;

use super::add_game::{has_platform, toggle_platform};
use super::library::Cover;
use super::{AppState, format_duration, format_rating};
use crate::db::{Game, HoursCategory, Status};
use crate::igdb::{self, Credentials};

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
    let display = state.rating_display();
    let _ = (state.revision)();
    // Possible base games for DLC: every non-DLC game except this one.
    let base_games: Vec<Game> = state
        .check(state.db().all())
        .unwrap_or_default()
        .into_iter()
        .filter(|g| !g.is_dlc && g.id != id)
        .collect();

    let mut close = move || state.selected.set(None);

    let save = move |_| {
        if let Some(game) = draft()
            && state.check(state.db().update(&game)).is_some()
        {
            // Reload so positions assigned by the database show up.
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
        let Some(igdb_id) = draft().and_then(|g| g.igdb_id) else {
            return;
        };
        let config = state.config.read().clone();
        let creds = Credentials {
            client_id: config.igdb_client_id,
            client_secret: config.igdb_client_secret,
        };
        fetching.set(true);
        spawn(async move {
            match igdb::time_to_beat(&creds, igdb_id).await {
                Ok(ttb) => {
                    let ttb = ttb.unwrap_or_default();
                    state.check(state.db().set_time_to_beat(
                        id,
                        ttb.hastily,
                        ttb.normally,
                        ttb.completely,
                    ));
                    if let Some(g) = draft.write().as_mut() {
                        g.ttb_hastily = ttb.hastily;
                        g.ttb_normally = ttb.normally;
                        g.ttb_completely = ttb.completely;
                    }
                    if ttb.normally.is_none() && ttb.hastily.is_none() && ttb.completely.is_none() {
                        state.notify("IGDB has no time-to-beat data for this game yet");
                    }
                    state.refresh();
                }
                Err(message) => state.error(message),
            }
            fetching.set(false);
        });
    };

    // Helper so each field's handler stays one line.
    let mut edit = move |change: &dyn Fn(&mut Game)| {
        if let Some(g) = draft.write().as_mut() {
            change(g);
        }
    };

    let has_estimate =
        game.ttb_hastily.is_some() || game.ttb_normally.is_some() || game.ttb_completely.is_some();

    rsx! {
        aside { class: "detail",
            div { class: "detail-header",
                Cover { url: game.cover_url.clone(), title: game.title.clone() }
                div {
                    input {
                        class: "title-input",
                        value: "{game.title}",
                        oninput: move |e| edit(&|g| g.title = e.value()),
                    }
                    if let Some(year) = game.release_year {
                        div { class: "hint", "Released {year}" }
                    }
                    if game.completed_100 {
                        span { class: "badge gold", "100%" }
                    }
                }
                button { class: "close", title: "Close", onclick: move |_| close(), "×" }
            }

            div { class: "field",
                label { "Status" }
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

            div { class: "field",
                label { "Platforms" }
                div { class: "inline",
                    input {
                        r#type: "text",
                        placeholder: "Steam, Switch",
                        value: "{game.platforms}",
                        oninput: move |e| edit(&|g| g.platforms = e.value()),
                    }
                    for name in ["Steam", "Switch"] {
                        button {
                            class: if has_platform(&game.platforms, name) { "chip on" } else { "chip" },
                            onclick: move |_| edit(&|g| g.platforms = toggle_platform(&g.platforms, name)),
                            "{name}"
                        }
                    }
                }
            }

            div { class: "field",
                label { "Rating" }
                select {
                    onchange: move |e| {
                        let rating = e.value().parse::<i64>().ok();
                        edit(&|g| g.rating = rating);
                    },
                    option { value: "", selected: game.rating.is_none(), "Not rated" }
                    for score in (1..=10).rev() {
                        option { value: "{score}", selected: game.rating == Some(score),
                            "{format_rating(score, display)}"
                        }
                    }
                }
            }

            div { class: "field",
                label { "Hours played" }
                div { class: "inline",
                    input {
                        r#type: "number",
                        min: "0",
                        step: "0.5",
                        class: "hours-input",
                        value: game.hours.map(|h| h.to_string()).unwrap_or_default(),
                        oninput: move |e| {
                            let hours = e.value().trim().parse::<f64>().ok();
                            edit(&|g| g.hours = hours);
                        },
                    }
                    select {
                        onchange: move |e| {
                            let category = HoursCategory::parse(&e.value());
                            edit(&|g| g.hours_category = category);
                        },
                        option { value: "", selected: game.hours_category.is_none(), "Run type…" }
                        for category in HoursCategory::ALL {
                            option { value: category.as_str(), selected: game.hours_category == Some(category),
                                "{category.label()}"
                            }
                        }
                    }
                }
            }

            div { class: "field",
                label { "Typical time to beat (IGDB)" }
                div { class: "inline",
                    if has_estimate {
                        span { class: "estimates",
                            {estimate("Rushed", game.ttb_hastily)}
                            {estimate("Normal", game.ttb_normally)}
                            {estimate("Completionist", game.ttb_completely)}
                        }
                    } else {
                        span { class: "hint", "No estimate" }
                    }
                    if game.igdb_id.is_some() {
                        button { class: "small", disabled: fetching(), onclick: refresh_estimate,
                            if fetching() { "Fetching…" } else { "Refresh" }
                        }
                    }
                }
            }

            div { class: "field checkbox",
                label {
                    input {
                        r#type: "checkbox",
                        checked: game.completed_100,
                        onchange: move |e| edit(&|g| g.completed_100 = e.checked()),
                    }
                    " Completed 100%"
                }
            }

            div { class: "field two-col",
                div {
                    label { "Started" }
                    input {
                        r#type: "date",
                        value: game.start_date.clone().unwrap_or_default(),
                        oninput: move |e| edit(&|g| g.start_date = Some(e.value())),
                    }
                }
                div {
                    label { "Finished" }
                    input {
                        r#type: "date",
                        value: game.end_date.clone().unwrap_or_default(),
                        oninput: move |e| edit(&|g| g.end_date = Some(e.value())),
                    }
                }
            }

            div { class: "field checkbox",
                label {
                    input {
                        r#type: "checkbox",
                        checked: game.is_dlc,
                        onchange: move |e| edit(&|g| g.is_dlc = e.checked()),
                    }
                    " This is DLC"
                }
                if game.is_dlc {
                    select {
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

            div { class: "field",
                label { "Thoughts" }
                textarea {
                    rows: "6",
                    placeholder: "Optional",
                    value: "{game.thoughts}",
                    oninput: move |e| edit(&|g| g.thoughts = e.value()),
                }
            }

            div { class: "detail-actions",
                button { class: "primary", onclick: save, "Save" }
                button { class: "danger", onclick: delete,
                    if confirm_delete() { "Click again to delete" } else { "Delete" }
                }
            }
        }
    }
}

fn estimate(label: &str, seconds: Option<i64>) -> Element {
    match seconds {
        Some(s) => rsx! { span { "{label} {format_duration(s)}" } },
        None => rsx! {},
    }
}
