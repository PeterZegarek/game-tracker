//! Find a game in the catalog (or type one in) and add it. Results you can
//! play on your platforms come first; the rest can only go on the wishlist.

use dioxus::prelude::*;

use super::AppState;
use super::cabinet::{GameBox, SpineHours};
use crate::db::{Game, NewGame, Status};
use crate::igdb::{self, SearchResult};
use crate::platforms::everyday_name;
use crate::shelf::Spot;

/// What is about to be added, from a search result or typed by hand.
#[derive(Debug, Clone, PartialEq)]
struct Pending {
    game: NewGame,
    /// Owned platforms that can run it; the chips offered.
    choices: Vec<i64>,
    /// None of your platforms run it.
    wishlist_only: bool,
    /// "2024, plays on PC", under the name.
    note: String,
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

    // Why the search server can't be asked. It stays while typing on, until a
    // search works.
    let mut down = use_signal(|| None::<igdb::Error>);
    let _ = (state.revision)();
    let platforms = state.platforms();
    let mut close = move || state.modal.set(None);
    let _ = &mut close;

    // Searches as you type: waits for a short pause, and drops answers that
    // arrive after a newer search started. One search is one IGDB request,
    // so this stays well under the 4 a second it takes.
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
                    down.set(None);
                    results.set(found);
                    searched.set(true);
                }
                Err(e @ (igdb::Error::Limit(_) | igdb::Error::Down | igdb::Error::Offline)) => {
                    results.set(Vec::new());
                    searched.set(false);
                    down.set(Some(e));
                }
                Err(e) => {
                    searched.set(false);
                    state.error(e);
                }
            }
        });
    };

    // Picks a result: works out which of your platforms can run it and
    // pre-selects the game's own platform when you have it.
    let select = use_callback(move |(game, note): (NewGame, String)| {
        let platforms = state.platforms();
        {
            let runs: Vec<i64> = platforms.can_run(&game.catalog_platforms).iter().map(|t| t.platform.igdb_id).collect();
            let wishlist_only = runs.is_empty() && !platforms.list.is_empty();
            // Manual entries have no native platform, so nothing is pre-selected.
            let native = if game.catalog_platforms.is_empty() { None } else { runs.first().copied() };
            owned_on.set(native.into_iter().collect());
            if wishlist_only {
                status.set(Status::Wishlist);
            } else if *status.peek() == Status::Wishlist {
                // An earlier pick could only be wishlisted; this one can be played.
                status.set(Status::Backlog);
            }
            if let Some(id) = game.igdb_id {
                document::eval(&REACH_JS.replace("ID", &id.to_string()));
            }
            pending.set(Some(Pending { game, choices: runs, wishlist_only, note }));
        }
    });

    let add = move |_| {
        let Some(p) = pending() else { return };
        let mut game = p.game.clone();
        let st = status();
        game.owned_on = if st == Status::Wishlist { Vec::new() } else { owned_on() };
        if state.check(state.db().insert(&game, st)).is_none() {
            return;
        }
        state.notify(format!("Added {} to {}", game.title, st.label()));
        pending.set(None);
        state.refresh();
        state.fill_colors();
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
    let hidden = rows.iter().filter(|(_, p)| !p).count();
    if !show_all() {
        rows.retain(|(_, p)| *p);
    }
    let picked = pending().and_then(|p| p.game.igdb_id);
    let typed = query().trim().to_string();
    let down = down().filter(|_| rows.is_empty() && typed.chars().count() >= 2);
    let count = match rows.len() {
        0 if down.is_some() && !searching() => "Not searched".to_string(),
        0 if searching() => "Searching…".to_string(),
        0 if searched() => "No results".to_string(),
        0 => "No results yet".to_string(),
        1 => "1 result".to_string(),
        n => format!("{n} results"),
    };
    let all_text = if show_all() {
        "Only show my platforms".to_string()
    } else if hidden > 0 {
        format!("Show {hidden} more on other platforms")
    } else {
        "Show all platforms".to_string()
    };
    let empty_text = if typed.chars().count() < 2 {
        "Type a title and the boxes show up here.".to_string()
    } else if searched() && hidden > 0 {
        "Nothing on your platforms.".to_string()
    } else if searched() {
        format!("Nothing found for \u{201c}{typed}\u{201d}.")
    } else {
        String::new()
    };
    let library = state.check(state.db().all()).unwrap_or_default();
    let add_by_hand = move |title: String| {
        let title = title.trim().to_string();
        if !title.is_empty() {
            select.call((NewGame { title, ..Default::default() }, "Added by hand".to_string()));
        }
    };

    rsx! {
        div {
            class: "ov add-ov",
            tabindex: "-1",
            role: "dialog",
            "aria-modal": "true",
            "aria-label": "Find or add a game",
            style: "background: #0f0e11",
            onkeydown: move |e: KeyboardEvent| {
                if e.key() == Key::Escape {
                    // The bar first, then the page.
                    if pending.peek().is_some() { pending.set(None) } else { close() }
                }
            },
            div { class: "sheet add-sheet",
                div { class: "add-search",
                    label { class: "add-field",
                        span { class: "add-icon", {super::icon_search()} }
                        input {
                            "aria-label": "Search for a game",
                            placeholder: "Search by title",
                            value: "{query}",
                            onmounted: |e| async move { let _ = e.set_focus(true).await; },
                            oninput: move |e| {
                                query.set(e.value());
                                pending.set(None);
                                run_search(350);
                            },
                            onkeydown: move |e: KeyboardEvent| {
                                if e.key() == Key::Enter {
                                    run_search(0);
                                }
                            },
                        }
                    }
                    button { class: "btn add-close", onclick: move |_| close(), "Close" }
                }
                div { class: "mini-cab add-cab",
                    div { class: "add-results",
                        if let Some(why) = &down {
                            SearchDown { why: why.clone(), retry: move |_| run_search(0) }
                        } else if rows.is_empty() {
                            p { class: "add-empty", "{empty_text}" }
                        }
                        for (result, playable) in rows {
                            {
                                let ids: Vec<i64> = result.platforms.iter().map(|(id, _)| *id).collect();
                                let owned = library.iter().find(|g| g.igdb_id == Some(result.igdb_id)).map(|g| g.id);
                                let runs = platforms.can_run(&ids);
                                let mut note = Vec::new();
                                if let Some(y) = result.release_year {
                                    note.push(y.to_string());
                                }
                                if owned.is_some() {
                                    note.push("on your shelves".to_string());
                                } else if let Some(t) = runs.first() {
                                    let name = everyday_name(&t.platform).replace(' ', "\u{a0}");
                                    note.push(if t.platform.used_to_own { format!("on your old {name}") } else { format!("plays on {name}") });
                                } else if !platforms.list.is_empty() {
                                    note.push("not on your platforms".to_string());
                                }
                                let note = note.join(", ");
                                let new_game = NewGame {
                                    igdb_id: Some(result.igdb_id),
                                    title: result.title.clone(),
                                    cover_url: result.cover_url.clone(),
                                    release_year: result.release_year,
                                    owned_on: Vec::new(),
                                    catalog_platforms: ids,
                                };
                                let shown = stand_in(&new_game);
                                let picked_note = note.clone();
                                let extra = picked.map(|p| if p == result.igdb_id { "up".to_string() } else { "rest".to_string() });
                                let _ = playable;
                                rsx! {
                                    div { key: "{result.igdb_id}", class: "add-item",
                                        div { class: "add-stand",
                                            GameBox {
                                                game: shown,
                                                height: 176.0,
                                                spot: Spot { index: 0, front: true, flip: false },
                                                kind: SpineHours::Mine,
                                                margin: 0.0,
                                                drag: false,
                                                extra,
                                                on_pick: move |_| {
                                                    if let Some(id) = owned {
                                                        state.modal.set(None);
                                                        state.selected.set(Some(id));
                                                    } else if picked == Some(new_game.igdb_id.unwrap_or_default()) {
                                                        pending.set(None);
                                                    } else {
                                                        select.call((new_game.clone(), picked_note.clone()));
                                                    }
                                                },
                                            }
                                        }
                                        div { class: "add-name", "{result.title}" }
                                        div { class: "soft add-note", "{note}" }
                                    }
                                }
                            }
                        }
                    }
                    div { class: "slab add-slab",
                        span { "{count}" }
                        if down.is_none() {
                            button { class: "btn plain", "aria-pressed": "{show_all()}", onclick: move |_| show_all.toggle(), "{all_text}" }
                        }
                    }
                }

                div { class: "row add-hand",
                    span { class: "soft", if down.is_some() { "Can’t wait?" } else { "Not in the catalog?" } }
                    if typed.chars().count() >= 2 {
                        button { class: "btn", onclick: move |_| add_by_hand(query()), "Add \u{201c}{typed}\u{201d} by hand" }
                    } else {
                        input {
                            class: "add-hand-input",
                            "aria-label": "Title to add by hand",
                            placeholder: "Title",
                            value: "{manual_title}",
                            oninput: move |e| manual_title.set(e.value()),
                            onkeydown: move |e: KeyboardEvent| {
                                if e.key() == Key::Enter {
                                    add_by_hand(manual_title());
                                }
                            },
                        }
                        button { class: "btn", onclick: move |_| add_by_hand(manual_title()), "Add by hand" }
                    }
                }
            }
            if let Some(p) = pending() {
                // At the end of the page and stuck to the window's bottom, so
                // the last results can always scroll above it.
                section { class: "pickbar", "aria-label": "Add {p.game.title}",
                    div { class: if p.game.igdb_id.is_some() { "choose" } else { "choose plainly" },
                        if p.game.igdb_id.is_some() {
                            div { class: "tray-box", "aria-hidden": "true", inert: true,
                                GameBox {
                                    game: stand_in(&p.game),
                                    height: 124.0,
                                    spot: Spot { index: 0, front: true, flip: false },
                                    kind: SpineHours::Mine,
                                    margin: 0.0,
                                    drag: false,
                                    on_pick: |_| {},
                                }
                            }
                        }
                        div { class: "tray-name",
                            h2 { "{p.game.title}" }
                            p { class: "soft", "{p.note}" }
                        }
                        div { class: "tray-set",
                            div { class: "f", "Put it in",
                                div { class: "row", role: "group", "aria-label": "Put it in",
                                    for st in Status::ALL.into_iter().filter(|st| !p.wishlist_only || *st == Status::Wishlist) {
                                        button {
                                            class: if status() == st { "btn on" } else { "btn" },
                                            "aria-pressed": if status() == st { "true" } else { "false" },
                                            onclick: move |_| status.set(st),
                                            "{st.label()}"
                                        }
                                    }
                                }
                            }
                            if !p.choices.is_empty() {
                                // Keeps its room on the wishlist, so the bar doesn't jump.
                                div { class: if status() == Status::Wishlist { "f away" } else { "f" }, "Platforms",
                                    div { class: "row", role: "group", "aria-label": "Platforms",
                                        for pid in p.choices.clone() {
                                            if let Some(tag) = platforms.tag(pid) {
                                                button {
                                                    key: "{pid}",
                                                    class: if owned_on().contains(&pid) { "btn on" } else { "btn" },
                                                    "aria-pressed": if owned_on().contains(&pid) { "true" } else { "false" },
                                                    onclick: move |_| {
                                                        let mut list = owned_on();
                                                        if let Some(i) = list.iter().position(|x| *x == pid) {
                                                            list.remove(i);
                                                        } else {
                                                            list.push(pid);
                                                        }
                                                        owned_on.set(list);
                                                    },
                                                    "{everyday_name(&tag.platform)}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        div { class: "tray-go",
                            button { class: "btn pri lg", onclick: add, "Add to {status().label().to_lowercase()}" }
                            button { class: "btn plain lg", onclick: move |_| pending.set(None), "Cancel" }
                        }
                    }
                }
            }
        }
    }
}

/// Scrolls just enough that the bar doesn't cover the picked game, once both
/// are drawn.
const REACH_JS: &str = "const end = performance.now() + 2000;
const reach = () => {
  const bar = document.querySelector('.pickbar'), box = document.querySelector('.add-item [data-box=\"-ID\"].up'), ov = document.querySelector('.add-ov');
  if (!bar || !box) { if (performance.now() < end) requestAnimationFrame(reach); return; }
  const under = box.closest('.add-item').getBoundingClientRect().bottom + 16 - (innerHeight - bar.offsetHeight);
  const still = document.querySelector('.page.still') || matchMedia('(prefers-reduced-motion: reduce)').matches;
  if (under > 0) ov.scrollBy({ top: under, behavior: still ? 'instant' : 'smooth' });
};
reach();";

/// Where the results would be, when nothing can be searched.
#[component]
fn SearchDown(why: igdb::Error, retry: EventHandler) -> Element {
    let state = use_context::<AppState>();
    let (title, text) = match why {
        igdb::Error::Limit(until) => (
            format!("Game search is back at {}", igdb::clock(until)),
            "It has reached its limit for today. Your shelves still work, and you can add this one by hand without a cover.",
        ),
        igdb::Error::Offline => (
            "You seem to be offline".to_string(),
            "Game search needs the internet. Your shelves still work, and you can add this one by hand without a cover.",
        ),
        _ => (
            "Game search isn’t answering".to_string(),
            "Your internet is fine, the app’s search server is down. Your shelves still work. Try again in a while, or add this one by hand without a cover.",
        ),
    };
    rsx! {
        div { class: "add-down", role: "status",
            h2 { "{title}" }
            p { "{text}" }
            div { class: "row",
                if !matches!(why, igdb::Error::Limit(_)) {
                    button { class: "btn pri", onclick: move |_| retry.call(()), "Try again" }
                }
                if why != igdb::Error::Offline {
                    button { class: "btn", onclick: move |_| state.open_own_keys(), "Use your own keys" }
                }
            }
        }
    }
}

/// A game that isn't added yet, so it can be drawn as a box. The real color
/// comes once it's added.
pub(super) fn stand_in(new: &NewGame) -> Game {
    Game {
        id: -new.igdb_id.unwrap_or_default(),
        igdb_id: new.igdb_id,
        title: new.title.clone(),
        cover_url: new.cover_url.clone(),
        release_year: new.release_year,
        owned_on: Vec::new(),
        catalog_platforms: Vec::new(),
        status: Status::Wishlist,
        backlog_pos: None,
        rating: None,
        rank_in_score: None,
        hours: None,
        hours_category: None,
        thoughts: String::new(),
        start_date: None,
        end_date: None,
        completed_100: false,
        is_dlc: false,
        parent_id: None,
        my_estimate: None,
        hours_from: Default::default(),
        steam_appid: None,
        steam_minutes: None,
        finish_year: None,
        created_at: String::new(),
        updated_at: String::new(),
        cover_color: None,
    }
}
