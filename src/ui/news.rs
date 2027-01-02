//! "What's new": opens by itself once after an update to a new main version,
//! such as 0.8 to 0.9, and from Settings after that. Write its cards again for
//! each of those versions. Small fixes only get a message at the bottom.

use dioxus::prelude::*;

use super::cabinet::{GameBox, SpineHours, color_of, tick};
use super::years::Year;
use super::{AppState, Rating, View};
use crate::cover_color::NEUTRAL;
use crate::db::{Game, Status};
use crate::shelf::Spot;
use crate::update::{RELEASES, VERSION};

/// Changes that only get a line.
const ALSO: [(&str, &str); 3] = [
    ("Wishlist games", "When you get one, press “Move to backlog” on its page."),
    ("Quicker shelves", "You can click again as soon as a box is back on its shelf."),
    (
        "Clearer first setup",
        "It asks if you use Backloggd before showing any steps, and Steam’s directions are easier to follow.",
    ),
];

/// A drawing of a feature, its name, what it does, and a button to try it.
fn card(art: Element, name: &str, about: &str, button: Element) -> Element {
    rsx! {
        section { class: "news",
            div { class: "mini-cab", "aria-hidden": "true", {art} }
            h3 { "{name}" }
            p { "{about}" }
            div { class: "row", {button} }
        }
    }
}

/// `updated` is whether it opened by itself after an update.
#[component]
pub fn WhatsNew(updated: bool) -> Element {
    let mut state = use_context::<AppState>();
    let display = state.rating_display();
    let (hours_on, linked) = {
        let config = state.config.read();
        (!config.hide_hours, config.has_steam())
    };
    let mut looking = use_signal(|| false);

    // The best game, or any at all, then three others for the Steam drawing.
    let ranked = state.check(state.db().ranked()).unwrap_or_default();
    let any_ranked = !ranked.is_empty();
    let mut games = ranked;
    let library = state.check(state.db().all()).unwrap_or_default();
    games.extend(library.into_iter().filter(|g| g.rating.is_none() || g.status != Status::Finished));
    let top = games.first().cloned();
    let mut picks: Vec<Game> = games.into_iter().skip(1).collect();
    picks.sort_by_key(|g| g.cover_url.is_none());
    picks.truncate(3);
    if picks.is_empty() {
        picks.extend(top.clone());
    }
    let done = picks.len().saturating_sub(1).min(2);

    let small = move |game: &Game, height: f64| {
        rsx! {
            GameBox {
                game: game.clone(),
                height,
                spot: Spot { index: 0, front: true, flip: false },
                hours: SpineHours::Mine.of(game).filter(|_| hours_on),
                kind: SpineHours::Mine,
                margin: 0.0,
                drag: false,
                sample: true,
            }
        }
    };
    let color = |game: Option<&Game>| game.map(color_of).unwrap_or_else(|| NEUTRAL.to_string());
    let (left, right) = (color(top.as_ref()), color(picks.get(1).or(picks.first())));
    let mut close = move || state.modal.set(None);

    let top_id = top.as_ref().filter(|_| any_ranked).map(|g| g.id);
    let open_game = move |_| {
        close();
        // Its shelf is behind it, for when it's put back.
        state.view.set(View::Rankings);
        state.year.set(Year::All);
        state.selected.set(top_id);
    };
    let import = move |_| {
        if looking() {
            return;
        }
        looking.set(true);
        spawn(async move {
            if let Err(problem) = super::steam::open_import(state, String::new(), String::new()).await {
                looking.set(false);
                state.check(Err::<(), _>(problem));
            }
        });
    };

    rsx! {
        div {
            class: "ov",
            tabindex: "-1",
            role: "dialog",
            "aria-modal": "true",
            "aria-label": "What’s new",
            onkeydown: move |e: KeyboardEvent| if e.key() == Key::Escape { close() },
            div { class: "ov-bg", style: "background: radial-gradient(55% 60% at 25% 35%, {left}40, transparent), radial-gradient(55% 60% at 78% 35%, {right}40, transparent), #0f0e11" }
            div { class: "sheet news-sheet",
                div { class: "fin-head",
                    div {
                        p { class: "soft", style: "font-size: 17px; margin-bottom: 6px", if updated { "Updated to {VERSION}" } else { "Version {VERSION}" } }
                        h2 { class: "fin-title", "What’s new" }
                    }
                    button {
                        class: "btn pri lg",
                        onmounted: |e| async move { let _ = e.set_focus(true).await; },
                        onclick: move |_| close(),
                        "Got it"
                    }
                }
                div { class: "news-two",
                    {card(
                        rsx! {
                            div { class: "news-page", style: "background: radial-gradient(70% 90% at 28% 45%, {left}73, transparent)",
                                if let Some(game) = &top {
                                    {small(game, 158.0)}
                                    div { class: "news-side",
                                        if let Some(rating) = game.rating {
                                            b { Rating { rating, display, star: 24 } }
                                        }
                                        strong { "{game.title}" }
                                        i {}
                                        i {}
                                    }
                                }
                                span { class: "btn pri", "Put it back" }
                            }
                        },
                        "“Put it back” stays put",
                        "It’s now at the bottom center of the screen on every game’s page. Save and Cancel take the same spot while you edit.",
                        rsx! {
                            if top_id.is_some() {
                                button { class: "btn", onclick: open_game, "Open a game" }
                            }
                        },
                    )}
                    {card(
                        rsx! {
                            div { class: "line",
                                for (i, game) in picks.iter().enumerate() {
                                    span { key: "{game.id}", class: "news-pick", "aria-checked": if i < done { "true" } else { "false" },
                                        {small(game, 132.0)}
                                        {tick()}
                                    }
                                }
                            }
                            div { class: "slab",
                                b { if done > 0 { "{done} finished" } else { "None finished" } }
                                span { "The rest go in Backlog" }
                            }
                        },
                        "Steam asks what you’ve finished",
                        "Pick your Steam games, then click the ones you’ve beaten. The rest go in your backlog, or on another shelf you choose. Games already here stay where they are.",
                        if linked {
                            rsx! { button { class: "btn", disabled: looking(), onclick: import, if looking() { "Looking…" } else { "Import Steam games" } } }
                        } else {
                            rsx! { button { class: "btn", onclick: move |_| state.open_link_steam(), "Link Steam" } }
                        },
                    )}
                }
                dl { class: "news-also",
                    for (name, about) in ALSO {
                        div { key: "{name}",
                            dt { "{name}" }
                            dd { class: "soft", "{about}" }
                        }
                    }
                }
                p { class: "soft news-foot",
                    "You can find this again in Settings, under Updates and help. "
                    button { class: "credit-link", onclick: move |_| super::open_in_browser(&format!("{RELEASES}/tag/v{VERSION}")), "Every change" }
                }
            }
        }
    }
}
