//! "What do you play on?": pick the platforms you own (first launch and
//! Settings). Common ones are tiles; anything else comes from the IGDB list
//! and gets a tile too.

use dioxus::prelude::*;

use super::AppState;
use crate::db::MyPlatform;
use crate::platforms::{COMMON, everyday_name};

#[component]
pub fn PlatformPicker() -> Element {
    let mut state = use_context::<AppState>();
    let db = state.db();
    let mut chosen = use_signal(|| state.check(db.my_platforms()).unwrap_or_default());
    let catalog = use_hook(|| state.check(db.cached_catalog_platforms()).unwrap_or_default());
    let mut search = use_signal(String::new);

    // A built-in id is corrected from the IGDB list when the names match.
    let tiles: Vec<MyPlatform> = COMMON
        .iter()
        .map(|b| MyPlatform {
            igdb_id: catalog.iter().find(|(_, n, _)| n == b.name).map_or(b.igdb_id, |(id, _, _)| *id),
            name: b.name.to_string(),
            abbreviation: b.abbreviation.to_string(),
            used_to_own: false,
        })
        .collect();

    // Your other platforms get tiles after those, so they can be switched off
    // the same way. Their tiles stay until the page closes, to undo a slip.
    let common: Vec<i64> = tiles.iter().map(|t| t.igdb_id).collect();
    let mut extra = use_signal(|| chosen.peek().iter().filter(|c| !common.contains(&c.igdb_id)).cloned().collect::<Vec<_>>());
    let tiles: Vec<MyPlatform> = tiles.into_iter().chain(extra()).collect();

    let mut toggle = move |p: MyPlatform| {
        let mut list = chosen();
        if let Some(i) = list.iter().position(|c| c.igdb_id == p.igdb_id) {
            list.remove(i);
        } else {
            list.push(p);
        }
        chosen.set(list);
    };

    let mut finish = move |save: bool| {
        if save {
            state.check(state.db().save_my_platforms(&chosen()));
        }
        let mut config = state.config.read().clone();
        config.platforms_asked = true;
        state.check(config.save());
        state.config.set(config);
        state.modal.set(None);
        state.refresh();
    };

    let needle = search().trim().to_lowercase();
    let matches: Vec<(i64, String, String)> = if needle.len() < 2 {
        Vec::new()
    } else {
        catalog
            .iter()
            .filter(|(id, n, a)| {
                (n.to_lowercase().contains(&needle) || a.to_lowercase().contains(&needle))
                    && !chosen().iter().any(|c| c.igdb_id == *id)
            })
            .take(8)
            .cloned()
            .collect()
    };
    let count = chosen().len();

    rsx! {
        div {
            class: "ov",
            tabindex: "-1",
            role: "dialog",
            "aria-modal": "true",
            "aria-label": "Choose your platforms",
            style: "background: #0f0e11",
            onkeydown: move |e: KeyboardEvent| {
                if e.key() == Key::Escape {
                    finish(false);
                }
            },
            div { class: "sheet",
                h2 { class: "pick-title", "What do you play on?" }
                p { class: "soft", style: "font-size: 17px; margin-top: 10px", "Pick what you own. You can change it any time in Settings." }
                div { class: "tiles",
                    for (n, tile) in tiles.into_iter().enumerate() {
                        PlatformTile {
                            key: "{tile.igdb_id}",
                            first: n == 0,
                            on: chosen().iter().any(|c| c.igdb_id == tile.igdb_id),
                            note: COMMON.iter().find(|b| b.name == tile.name).map(|b| b.note).unwrap_or(""),
                            on_toggle: toggle,
                            platform: tile,
                        }
                    }
                }
                label { class: "f", style: "max-width: 480px", "Something else"
                    input {
                        placeholder: if catalog.is_empty() { "Test your IGDB keys in Settings to search all platforms" } else { "Wii, PlayStation 3, Game Boy" },
                        disabled: catalog.is_empty(),
                        value: "{search}",
                        oninput: move |e| search.set(e.value()),
                    }
                }
                if !matches.is_empty() {
                    div { class: "row other-results",
                        for (id, name, abbreviation) in matches {
                            button {
                                key: "{id}",
                                class: "btn dash",
                                onclick: move |_| {
                                    let platform = MyPlatform {
                                        igdb_id: id,
                                        name: name.clone(),
                                        abbreviation: if abbreviation.is_empty() { name.clone() } else { abbreviation.clone() },
                                        used_to_own: false,
                                    };
                                    if !COMMON.iter().any(|b| b.name == name) && !extra.peek().iter().any(|e| e.igdb_id == id) {
                                        extra.write().push(platform.clone());
                                    }
                                    toggle(platform);
                                    search.set(String::new());
                                },
                                "Add {name}"
                            }
                        }
                    }
                }
                if count > 0 {
                    section { style: "margin-top: 34px; display: flex; flex-direction: column; gap: 10px",
                        h3 { "Do you still own them?" }
                        p { class: "soft", style: "margin-bottom: 8px", "A platform you used to own stays on your old games but isn't offered for new ones." }
                        for (i, p) in chosen().into_iter().enumerate() {
                            div { key: "{p.igdb_id}", class: "own-row",
                                span { "{everyday_name(&p)}" }
                                div { class: "row", role: "group", "aria-label": "Do you still own {everyday_name(&p)}?",
                                    button {
                                        class: if !p.used_to_own { "btn on" } else { "btn" },
                                        "aria-pressed": if !p.used_to_own { "true" } else { "false" },
                                        onclick: move |_| if let Some(c) = chosen.write().get_mut(i) { c.used_to_own = false; },
                                        "Own it"
                                    }
                                    button {
                                        class: if p.used_to_own { "btn on" } else { "btn" },
                                        "aria-pressed": if p.used_to_own { "true" } else { "false" },
                                        onclick: move |_| if let Some(c) = chosen.write().get_mut(i) { c.used_to_own = true; },
                                        "Used to own"
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "row", style: "margin-top: 34px",
                    button { class: "btn pri lg", onclick: move |_| finish(true),
                        if count == 1 { "Save 1 platform" } else { "Save {count} platforms" }
                    }
                    button { class: "btn plain lg", onclick: move |_| finish(false), if state.config.read().platforms_asked { "Cancel" } else { "Skip for now" } }
                }
            }
        }
    }
}

#[component]
fn PlatformTile(platform: MyPlatform, on: bool, first: bool, note: &'static str, on_toggle: EventHandler<MyPlatform>) -> Element {
    let name = everyday_name(&platform);
    let note = if note == name { "" } else { note };
    rsx! {
        button {
            class: if on { "tile on" } else { "tile" },
            "aria-pressed": if on { "true" } else { "false" },
            onmounted: move |e| async move {
                if first {
                    let _ = e.set_focus(true).await;
                }
            },
            onclick: move |_| on_toggle.call(platform.clone()),
            b { "{name}" }
            span { "{note}" }
        }
    }
}
