//! A game's cover tile: art (or its initial), title, badges, and drag-and-drop.

use dioxus::prelude::*;

use super::{AppState, Platforms};
use crate::db::Game;

#[component]
pub fn Cover(
    game: Game,
    /// "#12" shown in the top-left corner.
    rank: Option<usize>,
    small: Option<bool>,
    /// Show the platform tag in the top-right corner.
    show_platform: Option<bool>,
    /// Line under the tile, such as "~27h".
    caption: Option<String>,
    platforms: Option<Platforms>,
    /// Makes the tile draggable; dropping another game on it calls this with
    /// this game's id, meaning "put the dragged game before me".
    on_drop_before: Option<EventHandler<i64>>,
) -> Element {
    let mut state = use_context::<AppState>();
    let small = small.unwrap_or(false);
    let id = game.id;
    let draggable = on_drop_before.is_some();
    let is_dragging = (state.dragging)() == Some(id);
    let mut hovered = use_signal(|| false);

    let tag = show_platform
        .unwrap_or(false)
        .then(|| platforms.as_ref().and_then(|p| game.owned_on.iter().find_map(|g| p.tag(*g)).cloned()))
        .flatten();

    let mut class = if small { "cover small".to_string() } else { "cover".to_string() };
    if is_dragging {
        class.push_str(" dragging");
    }
    if hovered() && !is_dragging && (state.dragging)().is_some() {
        class.push_str(" drop-before");
    }
    let style = match &game.cover_url {
        Some(url) => format!("background-image: url('{url}')"),
        None => String::new(),
    };
    let has_art = game.cover_url.is_some();

    rsx! {
        div { class: "cover-wrap",
            div {
                class,
                style,
                draggable: if draggable { "true" } else { "false" },
                title: "{game.title}",
                onclick: move |_| state.selected.set(Some(id)),
                ondragstart: move |event: DragEvent| {
                    // Some webviews only start a drag when data is attached.
                    let _ = event.data_transfer().set_data("text/plain", &id.to_string());
                    state.dragging.set(Some(id));
                },
                ondragend: move |_| {
                    state.dragging.set(None);
                    hovered.set(false);
                },
                ondragover: move |event: DragEvent| {
                    if draggable {
                        event.prevent_default();
                        hovered.set(true);
                    }
                },
                ondragleave: move |_| hovered.set(false),
                ondrop: move |event: DragEvent| {
                    if let Some(handler) = on_drop_before {
                        event.prevent_default();
                        event.stop_propagation();
                        hovered.set(false);
                        if (state.dragging)().is_some_and(|d| d != id) {
                            handler.call(id);
                        }
                        state.dragging.set(None);
                    }
                },
                if let Some(rank) = rank {
                    span { class: "chip-rank", "#{rank}" }
                }
                div { class: "corner-badges",
                    if game.completed_100 {
                        span { class: "chip-gold", "100%" }
                    }
                    if game.is_dlc {
                        span { class: "chip-light", "DLC" }
                    }
                    if let Some(tag) = tag {
                        span { class: "chip-platform", style: "background: {tag.color}", "{tag.platform.abbreviation}" }
                    }
                }
                if !has_art {
                    span { class: "cover-title", "{game.title}" }
                }
            }
            if let Some(caption) = caption {
                span { class: "cover-caption", "{caption}" }
            }
        }
    }
}

/// A platform abbreviation chip in its tag color.
#[component]
pub fn PlatformChip(label: String, color: String, dim: Option<bool>) -> Element {
    let class = if dim.unwrap_or(false) { "chip-platform dim" } else { "chip-platform" };
    rsx! { span { class, style: "background: {color}", "{label}" } }
}
