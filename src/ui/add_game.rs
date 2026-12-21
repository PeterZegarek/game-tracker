//! Search IGDB and add games, or add one by hand.

use dioxus::prelude::*;

use super::library::Cover;
use super::{AppState, View};
use crate::db::{NewGame, Status};
use crate::igdb::{self, Credentials, SearchResult};

#[component]
pub fn AddGameView() -> Element {
    let mut state = use_context::<AppState>();
    let mut query = use_signal(String::new);
    let mut results = use_signal(Vec::<SearchResult>::new);
    let mut searching = use_signal(|| false);
    let mut searched = use_signal(|| false);
    let mut add_status = use_signal(|| Status::Backlog);
    let mut platforms = use_signal(String::new);

    let has_credentials = state.config.read().has_igdb_credentials();
    let _ = (state.revision)();
    let owned_ids = state.check(state.db().igdb_ids()).unwrap_or_default();

    let mut run_search = move || {
        let text = query().trim().to_string();
        if text.is_empty() || searching() {
            return;
        }
        let config = state.config.read().clone();
        let creds = Credentials {
            client_id: config.igdb_client_id,
            client_secret: config.igdb_client_secret,
        };
        searching.set(true);
        spawn(async move {
            match igdb::search(&creds, &text).await {
                Ok(found) => results.set(found),
                Err(message) => state.error(message),
            }
            searching.set(false);
            searched.set(true);
        });
    };

    // Adds a game, then fetches its time-to-beat estimate in the background.
    let add = move |game: NewGame| {
        let status = add_status();
        let Some(id) = state.check(state.db().insert(&game, status)) else {
            return;
        };
        state.notify(format!("Added {} to {}", game.title, status.label()));
        state.refresh();

        let Some(igdb_id) = game.igdb_id else { return };
        let config = state.config.read().clone();
        let creds = Credentials {
            client_id: config.igdb_client_id,
            client_secret: config.igdb_client_secret,
        };
        spawn(async move {
            if let Ok(Some(ttb)) = igdb::time_to_beat(&creds, igdb_id).await {
                state.check(state.db().set_time_to_beat(
                    id,
                    ttb.hastily,
                    ttb.normally,
                    ttb.completely,
                ));
                state.refresh();
            }
        });
    };

    rsx! {
        header { class: "view-header",
            h1 { "Add a game" }
        }

        div { class: "add-options",
            label { "Add to "
                select {
                    onchange: move |e| add_status.set(Status::parse(&e.value()).unwrap_or(Status::Backlog)),
                    for status in Status::ALL {
                        option { value: status.as_str(), selected: add_status() == status, "{status.label()}" }
                    }
                }
            }
            label { "My platforms "
                input {
                    r#type: "text",
                    placeholder: "Steam, Switch",
                    value: "{platforms}",
                    oninput: move |e| platforms.set(e.value()),
                }
            }
            for name in ["Steam", "Switch"] {
                button {
                    class: if has_platform(&platforms(), name) { "chip on" } else { "chip" },
                    onclick: move |_| platforms.set(toggle_platform(&platforms(), name)),
                    "{name}"
                }
            }
        }

        if has_credentials {
            form {
                class: "search-bar",
                onsubmit: move |e| {
                    e.prevent_default();
                    run_search();
                },
                input {
                    r#type: "search",
                    placeholder: "Search IGDB by title",
                    autofocus: true,
                    value: "{query}",
                    oninput: move |e| query.set(e.value()),
                }
                button { r#type: "submit", disabled: searching(),
                    if searching() { "Searching…" } else { "Search" }
                }
            }
        } else {
            div { class: "notice",
                p { "Catalog search needs IGDB credentials (free). Add them in Settings, or add games by hand below." }
                button { onclick: move |_| state.view.set(View::Settings), "Open Settings" }
            }
        }

        if searched() && results.read().is_empty() {
            p { class: "hint", "No matches. Try a shorter title, or add it by hand below." }
        }

        div { class: "results",
            for result in results() {
                div { key: "{result.igdb_id}", class: "result",
                    Cover { url: result.cover_url.clone(), title: result.title.clone(), small: true }
                    div { class: "row-main",
                        div { class: "row-title",
                            "{result.title}"
                            if let Some(year) = result.release_year {
                                span { class: "year", " ({year})" }
                            }
                        }
                        div { class: "row-meta", "{result.platforms.join(\", \")}" }
                    }
                    if owned_ids.contains(&result.igdb_id) {
                        span { class: "in-library", "In library" }
                    } else {
                        button {
                            onclick: {
                                let result = result.clone();
                                move |_| add(NewGame {
                                    igdb_id: Some(result.igdb_id),
                                    title: result.title.clone(),
                                    cover_url: result.cover_url.clone(),
                                    release_year: result.release_year,
                                    platforms: platforms(),
                                })
                            },
                            "Add"
                        }
                    }
                }
            }
        }

        ManualAdd { on_add: add }
    }
}

/// For games IGDB doesn't have, or when no credentials are set up.
#[component]
fn ManualAdd(on_add: EventHandler<NewGame>) -> Element {
    let mut title = use_signal(String::new);
    let mut year = use_signal(String::new);

    rsx! {
        details { class: "manual-add",
            summary { "Add by hand" }
            form {
                onsubmit: move |e| {
                    e.prevent_default();
                    if title().trim().is_empty() {
                        return;
                    }
                    on_add.call(NewGame {
                        title: title(),
                        release_year: year().trim().parse().ok(),
                        ..Default::default()
                    });
                    title.set(String::new());
                    year.set(String::new());
                },
                input {
                    r#type: "text",
                    placeholder: "Title",
                    value: "{title}",
                    oninput: move |e| title.set(e.value()),
                }
                input {
                    r#type: "number",
                    class: "year-input",
                    placeholder: "Year",
                    value: "{year}",
                    oninput: move |e| year.set(e.value()),
                }
                button { r#type: "submit", "Add" }
            }
        }
    }
}

fn platform_list(platforms: &str) -> Vec<String> {
    platforms
        .split(',')
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

pub fn has_platform(platforms: &str, name: &str) -> bool {
    platform_list(platforms)
        .iter()
        .any(|p| p.eq_ignore_ascii_case(name))
}

/// Adds `name` to a comma-separated list, or removes it if present.
pub fn toggle_platform(platforms: &str, name: &str) -> String {
    let mut list = platform_list(platforms);
    if let Some(index) = list.iter().position(|p| p.eq_ignore_ascii_case(name)) {
        list.remove(index);
    } else {
        list.push(name.to_string());
    }
    list.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_toggle() {
        assert_eq!(toggle_platform("", "Steam"), "Steam");
        assert_eq!(toggle_platform("Steam", "Switch"), "Steam, Switch");
        assert_eq!(toggle_platform("Steam, Switch", "steam"), "Switch");
    }
}
