//! "What do you play on?": pick the platforms you own (first launch and
//! Settings). Common ones are tiles; anything else comes from the IGDB list.

use dioxus::prelude::*;

use super::AppState;
use crate::db::MyPlatform;
use crate::platforms::COMMON;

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
        div { class: "backdrop",
            section { class: "dialog picker", role: "dialog", "aria-label": "Choose your platforms",
                div {
                    h1 { "What do you play on?" }
                    p { class: "hint", "Pick what you own. Search and adding only offer these. Change it any time in Settings." }
                }
                div { class: "tile-grid",
                    for tile in tiles {
                        PlatformTile {
                            key: "{tile.igdb_id}",
                            on: chosen().iter().any(|c| c.igdb_id == tile.igdb_id),
                            note: COMMON.iter().find(|b| b.name == tile.name).map(|b| b.note).unwrap_or(""),
                            on_toggle: toggle,
                            platform: tile,
                        }
                    }
                }
                div { class: "field",
                    input {
                        "aria-label": "Find another platform",
                        placeholder: if catalog.is_empty() { "Other platforms load once your IGDB keys are tested in Settings" } else { "Add another platform, e.g. Wii or PlayStation 3" },
                        disabled: catalog.is_empty(),
                        value: "{search}",
                        oninput: move |e| search.set(e.value()),
                    }
                    if !matches.is_empty() {
                        div { class: "inline",
                            for (id, name, abbreviation) in matches {
                                button {
                                    key: "{id}",
                                    class: "chip dashed",
                                    onclick: move |_| {
                                        toggle(MyPlatform {
                                            igdb_id: id,
                                            name: name.clone(),
                                            abbreviation: if abbreviation.is_empty() { name.clone() } else { abbreviation.clone() },
                                            used_to_own: false,
                                        });
                                        search.set(String::new());
                                    },
                                    "+ {name}"
                                }
                            }
                        }
                    }
                }
                if count > 0 {
                    section { class: "selection",
                        h2 { "Your selection" }
                        for (i, p) in chosen().into_iter().enumerate() {
                            div { key: "{p.igdb_id}", class: "selection-row",
                                span { class: "chip-platform", style: "background: {crate::platforms::tag_color(i, &p)}", "{p.abbreviation}" }
                                span { class: "strong grow", "{p.name}" }
                                select {
                                    "aria-label": "Do you still own {p.name}?",
                                    onchange: move |e| {
                                        let used = e.value() == "used";
                                        if let Some(c) = chosen.write().get_mut(i) {
                                            c.used_to_own = used;
                                        }
                                    },
                                    option { value: "own", selected: !p.used_to_own, "Own it" }
                                    option { value: "used", selected: p.used_to_own, "Used to own" }
                                }
                            }
                        }
                        span { class: "hint", "“Used to own” keeps a platform on your old games but stops offering it for new ones." }
                    }
                }
                div { class: "dialog-actions end",
                    button { class: "link", onclick: move |_| finish(false), "Skip for now" }
                    button { class: "primary", onclick: move |_| finish(true),
                        if count == 1 { "Save 1 platform" } else { "Save {count} platforms" }
                    }
                }
            }
        }
    }
}

#[component]
fn PlatformTile(platform: MyPlatform, on: bool, note: &'static str, on_toggle: EventHandler<MyPlatform>) -> Element {
    rsx! {
        button {
            class: if on { "tile on" } else { "tile" },
            "aria-pressed": if on { "true" } else { "false" },
            onclick: move |_| on_toggle.call(platform.clone()),
            span { class: "tile-top",
                span { class: "strong", "{platform.name}" }
                span { class: "tile-check", if on { "✓" } }
            }
            span { class: "hint", "{note}" }
        }
    }
}
