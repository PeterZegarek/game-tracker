//! Find a game in the catalog (or type one in) and add it. Results you can
//! play on your platforms come first; the rest can only go on the wishlist.

use dioxus::prelude::*;

use super::cover::PlatformChip;
use super::{AppState, Platforms};
use crate::db::{NewGame, Status};
use crate::igdb::{self, SearchResult};

/// What is about to be added, from a search result or typed by hand.
#[derive(Debug, Clone, PartialEq)]
struct Pending {
    game: NewGame,
    /// Owned platforms that can run it; the chips offered.
    choices: Vec<i64>,
    /// None of your platforms run it.
    wishlist_only: bool,
}

#[component]
pub fn AddGame() -> Element {
    let mut state = use_context::<AppState>();
    let mut query = use_signal(String::new);
    let mut results = use_signal(Vec::<SearchResult>::new);
    let mut searching = use_signal(|| false);
    let mut searched = use_signal(|| false);
    let mut show_all = use_signal(|| false);
    let mut pending = use_signal(|| None::<Pending>);
    let mut status = use_signal(|| Status::Backlog);
    let mut owned_on = use_signal(Vec::<i64>::new);
    let mut manual_title = use_signal(String::new);

    let has_credentials = state.config.read().has_igdb_credentials();
    let _ = (state.revision)();
    let in_library = state.check(state.db().igdb_ids()).unwrap_or_default();
    let platforms = state.platforms();
    let mut close = move || state.modal.set(None);

    // Searches as you type: waits for a short pause, and drops answers that
    // arrive after a newer search started. One search is one IGDB request,
    // so this stays well under IGDB's 4 requests a second.
    let mut generation = use_signal(|| 0u64);
    let mut run_search = move |delay_ms: u64| {
        *generation.write() += 1;
        let mine = generation();
        let text = query().trim().to_string();
        spawn(async move {
            if delay_ms > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
            }
            if generation() != mine {
                return; // typed again since
            }
            if text.chars().count() < 2 {
                results.set(Vec::new());
                searching.set(false);
                searched.set(false);
                return;
            }
            searching.set(true);
            let found = igdb::search(&state.credentials(), &text).await;
            if generation() != mine {
                return;
            }
            searching.set(false);
            match found {
                Ok(found) => {
                    results.set(found);
                    searched.set(true);
                }
                Err(message) => {
                    searched.set(false);
                    state.error(message);
                }
            }
        });
    };

    // Picks a result: works out which of your platforms can run it and
    // pre-selects the game's own platform when you have it.
    let mut select = {
        let platforms = platforms.clone();
        move |game: NewGame| {
            let runs: Vec<i64> = platforms.can_run(&game.catalog_platforms).iter().map(|t| t.platform.igdb_id).collect();
            let wishlist_only = runs.is_empty() && !platforms.list.is_empty();
            // Manual entries have no native platform, so nothing is pre-selected.
            let native = if game.catalog_platforms.is_empty() { None } else { runs.first().copied() };
            owned_on.set(native.into_iter().collect());
            if wishlist_only {
                status.set(Status::Wishlist);
            }
            pending.set(Some(Pending { game, choices: runs, wishlist_only }));
        }
    };

    let add = move |_| {
        let Some(p) = pending() else { return };
        let mut game = p.game.clone();
        let st = status();
        game.owned_on = if st == Status::Wishlist { Vec::new() } else { owned_on() };
        let Some(id) = state.check(state.db().insert(&game, st)) else { return };
        state.notify(format!("Added {} to {}", game.title, st.label()));
        pending.set(None);
        state.refresh();
        // Fetch the typical time to beat in the background.
        if let Some(igdb_id) = game.igdb_id {
            let creds = state.credentials();
            spawn(async move {
                if let Ok(Some(ttb)) = igdb::time_to_beat(&creds, igdb_id).await {
                    state.check(state.db().set_time_to_beat(id, ttb.hastily, ttb.normally, ttb.completely));
                    state.refresh();
                }
            });
        }
    };

    // Sort: playable first, then the rest; hide the rest unless "show all".
    let mut rows: Vec<(SearchResult, bool)> = results()
        .into_iter()
        .map(|r| {
            let ids: Vec<i64> = r.platforms.iter().map(|(id, _)| *id).collect();
            let playable = platforms.list.is_empty() || !platforms.can_run(&ids).is_empty();
            (r, playable)
        })
        .collect();
    rows.sort_by_key(|(_, playable)| !*playable);
    let hidden = if show_all() { 0 } else { rows.iter().filter(|(_, p)| !p).count() };
    if !show_all() {
        rows.retain(|(_, p)| *p);
    }

    rsx! {
        div { class: "backdrop", onclick: move |_| close(),
            section { class: "dialog add", role: "dialog", "aria-label": "Add a game", onclick: move |e| e.stop_propagation(),
                if has_credentials {
                    form {
                        class: "dialog-search",
                        onsubmit: move |e| {
                            e.prevent_default();
                            run_search(0);
                        },
                        {super::icon_search()}
                        input {
                            "aria-label": "Search the catalog",
                            placeholder: "Search the catalog by title",
                            autofocus: true,
                            value: "{query}",
                            oninput: move |e| {
                                query.set(e.value());
                                run_search(350);
                            },
                        }
                        if searching() {
                            span { class: "hint", "Searching…" }
                        }
                        label { class: "checkbox hint",
                            input { r#type: "checkbox", checked: show_all(), onchange: move |e| show_all.set(e.checked()) }
                            " Show all platforms"
                        }
                        button { r#type: "button", class: "close", "aria-label": "Close", onclick: move |_| close(), "×" }
                    }
                } else {
                    div { class: "dialog-search",
                        span { class: "grow", "Catalog search needs your IGDB keys in Settings. You can still add games by hand below." }
                        button { r#type: "button", class: "close", "aria-label": "Close", onclick: move |_| close(), "×" }
                    }
                }

                div { class: "results",
                    if searched() && rows.is_empty() {
                        p { class: "hint pad", "No matches you can play. Try another title, tick “Show all platforms”, or add it by hand." }
                    }
                    for (result, playable) in rows {
                        ResultRow {
                            key: "{result.igdb_id}",
                            result: result.clone(),
                            playable,
                            in_library: in_library.contains(&result.igdb_id),
                            selected: pending().is_some_and(|p| p.game.igdb_id == Some(result.igdb_id)),
                            platforms: platforms.clone(),
                            on_select: select.clone(),
                        }
                    }
                    if hidden > 0 {
                        p { class: "hint pad", "{hidden} more on platforms you don't have. Tick “Show all platforms” to see them." }
                    }
                }

                if let Some(p) = pending() {
                    div { class: "add-panel",
                        span { class: "strong", "Adding: {p.game.title}" }
                        div { class: "inline",
                            span { class: "hint label-col", "Add to" }
                            for st in Status::ALL {
                                button {
                                    class: if status() == st { "chip on" } else { "chip" },
                                    disabled: p.wishlist_only && st != Status::Wishlist,
                                    onclick: move |_| status.set(st),
                                    "{st.label()}"
                                }
                            }
                        }
                        if status() != Status::Wishlist && !p.choices.is_empty() {
                            div { class: "inline",
                                span { class: "hint label-col", "I own it on" }
                                for pid in p.choices.clone() {
                                    if let Some(tag) = platforms.tag(pid) {
                                        button {
                                            key: "{pid}",
                                            class: if owned_on().contains(&pid) { "chip on" } else { "chip" },
                                            onclick: move |_| {
                                                let mut list = owned_on();
                                                if let Some(i) = list.iter().position(|x| *x == pid) {
                                                    list.remove(i);
                                                } else {
                                                    list.push(pid);
                                                }
                                                owned_on.set(list);
                                            },
                                            "{tag.platform.name}"
                                        }
                                    }
                                }
                            }
                        }
                        if p.wishlist_only {
                            span { class: "hint", "None of your platforms run this, so it can only go on the wishlist." }
                        }
                        div { class: "dialog-actions end",
                            button { class: "link", onclick: move |_| pending.set(None), "Cancel" }
                            button { class: "primary", onclick: add, "Add to {status().label().to_lowercase()}" }
                        }
                    }
                }

                form {
                    class: "manual",
                    onsubmit: move |e| {
                        e.prevent_default();
                        let title = manual_title().trim().to_string();
                        if title.is_empty() {
                            return;
                        }
                        select(NewGame { title, ..Default::default() });
                        manual_title.set(String::new());
                    },
                    span { class: "hint", "Not in the catalog? Add it by hand:" }
                    input {
                        "aria-label": "Title to add by hand",
                        placeholder: "Title",
                        value: "{manual_title}",
                        oninput: move |e| manual_title.set(e.value()),
                    }
                    button { r#type: "submit", "Use this title" }
                }
            }
        }
    }
}

#[component]
fn ResultRow(
    result: SearchResult,
    playable: bool,
    in_library: bool,
    selected: bool,
    platforms: Platforms,
    on_select: EventHandler<NewGame>,
) -> Element {
    let ids: Vec<i64> = result.platforms.iter().map(|(id, _)| *id).collect();
    let runs = platforms.can_run(&ids);
    let note = if platforms.list.is_empty() {
        String::new()
    } else if runs.is_empty() {
        "Not on your platforms · wishlist only".to_string()
    } else if runs.len() == 1 {
        format!("Plays on your {}", runs[0].platform.name)
    } else {
        format!("Plays on {} of your platforms", runs.len())
    };
    // Your platforms in their colors, then the rest in grey.
    let mut chips: Vec<(String, String, bool)> = Vec::new();
    for (id, label) in &result.platforms {
        match platforms.tag(*id) {
            Some(tag) => chips.insert(0, (tag.platform.abbreviation.clone(), tag.color.to_string(), false)),
            None => chips.push((label.clone(), "#5D6170".to_string(), true)),
        }
    }
    chips.truncate(6);
    let class = match (selected, playable) {
        (true, _) => "result selected",
        (false, false) => "result dim",
        _ => "result",
    };
    let new_game = NewGame {
        igdb_id: Some(result.igdb_id),
        title: result.title.clone(),
        cover_url: result.cover_url.clone(),
        release_year: result.release_year,
        owned_on: Vec::new(),
        catalog_platforms: ids,
    };

    rsx! {
        div { class,
            div {
                class: "cover small",
                style: result.cover_url.as_ref().map(|u| format!("background-image: url('{u}')")).unwrap_or_default(),
            }
            div { class: "grow",
                div { class: "strong",
                    "{result.title}"
                    if let Some(year) = result.release_year {
                        span { class: "hint", " {year}" }
                    }
                }
                div { class: "inline tight",
                    for (label, color, dim) in chips {
                        PlatformChip { label, color, dim }
                    }
                    span { class: "hint", "{note}" }
                }
            }
            if in_library {
                span { class: "hint", "In library" }
            } else {
                button { class: if selected { "small on" } else { "small" }, onclick: move |_| on_select.call(new_game.clone()),
                    if playable { "Add" } else { "Wishlist" }
                }
            }
        }
    }
}

