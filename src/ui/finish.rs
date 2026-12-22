//! "I finished it": pick a score, see where it lands among that score's
//! games (last by default), and optionally add hours, thoughts and dates.

use dioxus::prelude::*;

use super::cover::Cover;
use super::{AppState, format_duration, format_rating, today};
use crate::db::{Game, HoursCategory, Status};

#[component]
pub fn FinishGame(id: i64) -> Element {
    let mut state = use_context::<AppState>();
    let mut draft = use_signal(|| state.check(state.db().get(id)).flatten());
    let mut score = use_signal(|| draft.peek().as_ref().and_then(|g| g.rating));
    // Index among the chosen score's other games; None = last.
    let mut position = use_signal(|| None::<usize>);
    let mut show_hours = use_signal(|| false);
    let mut show_thoughts = use_signal(|| false);
    let mut show_dates = use_signal(|| false);

    let Some(game) = draft() else {
        return rsx! {};
    };
    let display = state.rating_display();
    let mut close = move || state.modal.set(None);

    // The other games with the chosen score, in rank order.
    let others: Vec<Game> = match score() {
        Some(s) => state
            .check(state.db().ranked())
            .unwrap_or_default()
            .into_iter()
            .filter(|g| g.rating == Some(s) && g.id != id)
            .collect(),
        None => Vec::new(),
    };
    let index = position().unwrap_or(others.len()).min(others.len());
    // The row as it will look: the other games with this one (None) at `index`.
    let mut placement: Vec<Option<Game>> = others.iter().cloned().map(Some).collect();
    placement.insert(index, None);
    let place_label = match score() {
        Some(s) => format!("{}, {} of {} among the {}s", format_rating(s, display), index + 1, others.len() + 1, s),
        None => String::new(),
    };

    let mut edit = move |change: &dyn Fn(&mut Game)| {
        if let Some(g) = draft.write().as_mut() {
            change(g);
        }
    };

    let before = others.get(index).map(|g| g.id);
    let mut save = move |with_score: bool| {
        let Some(mut game) = draft() else { return };
        game.status = Status::Finished;
        if game.end_date.as_deref().unwrap_or("").is_empty() {
            game.end_date = Some(today());
        }
        game.rating = if with_score { score() } else { None };
        let db = state.db();
        if state.check(db.update(&game)).is_none() {
            return;
        }
        if let Some(s) = game.rating {
            state.check(db.place_in_score(id, Some(s), before));
        }
        state.notify(format!("Finished {}", game.title));
        state.modal.set(None);
        state.refresh();
    };

    let started = game.start_date.clone().filter(|d| !d.is_empty());
    let typical: Vec<String> = [("main", game.ttb_normally), ("completionist", game.ttb_completely)]
        .into_iter()
        .filter_map(|(l, s)| s.map(|s| format!("{} {l}", format_duration(s))))
        .collect();

    rsx! {
        div { class: "backdrop", onclick: move |_| close(),
            section {
                class: "dialog finish",
                role: "dialog",
                "aria-label": "Finished {game.title}",
                onclick: move |e| e.stop_propagation(),
                div { class: "dialog-head",
                    Cover { game: game.clone(), small: true }
                    div { class: "grow",
                        span { class: "eyebrow", "Finished" }
                        h1 { "{game.title}" }
                        span { class: "hint",
                            if let Some(start) = started {
                                "Started {super::format_date(&start)} · "
                            }
                            "finish date is today unless you change it"
                        }
                    }
                    button { class: "close", "aria-label": "Close", onclick: move |_| close(), "×" }
                }

                div { class: "step",
                    h2 { "1 · Score" }
                    div { class: "score-buttons",
                        for s in 1..=10 {
                            button {
                                class: if score() == Some(s) { "score-button on" } else { "score-button" },
                                onclick: move |_| {
                                    score.set(Some(s));
                                    position.set(None);
                                },
                                super::Rating { rating: s, display, star: 10 }
                            }
                        }
                    }
                }

                if let Some(s) = score() {
                    div { class: "step",
                        div { class: "inline",
                            h2 { "2 · Where does it sit among your {s}s?" }
                            span { class: "hint", "It starts last. Use the arrows to move it up." }
                        }
                        div { class: "placement",
                            for item in placement.clone() {
                                match item {
                                    Some(other) => rsx! { Cover { key: "{other.id}", game: other, small: true } },
                                    None => rsx! { div { key: "new-{id}", class: "placement-new", Cover { game: game.clone(), small: true } } },
                                }
                            }
                        }
                        div { class: "inline",
                            button { class: "small", disabled: index == 0, onclick: move |_| position.set(Some(index.saturating_sub(1))), "← Up" }
                            button { class: "small", disabled: index >= others.len(), onclick: move |_| position.set(Some(index + 1)), "Down →" }
                            span { class: "hint", "Leave it and fix the order later on the wall." }
                        }
                    }
                }

                div { class: "step",
                    div { class: "inline",
                        h2 { if score().is_some() { "3 · Anything else?" } else { "2 · Anything else?" } }
                        span { class: "hint", "Optional." }
                    }
                    div { class: "inline",
                        button { class: if show_hours() { "chip on" } else { "chip dashed" }, onclick: move |_| show_hours.toggle(), "+ Hours and run type" }
                        button { class: if show_thoughts() { "chip on" } else { "chip dashed" }, onclick: move |_| show_thoughts.toggle(), "+ Thoughts" }
                        button { class: if show_dates() { "chip on" } else { "chip dashed" }, onclick: move |_| show_dates.toggle(), "+ Dates" }
                        button {
                            class: if game.completed_100 { "chip on" } else { "chip dashed" },
                            onclick: move |_| edit(&|g| g.completed_100 = !g.completed_100),
                            if game.completed_100 { "✓ 100% complete" } else { "100% complete" }
                        }
                    }
                    if show_hours() {
                        div { class: "extras",
                            label { class: "field",
                                span { "Hours" }
                                input {
                                    r#type: "number", min: "0", step: "0.5",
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
                                        let c = HoursCategory::parse(&e.value());
                                        edit(&|g| g.hours_category = c);
                                    },
                                    option { value: "", selected: game.hours_category.is_none(), "—" }
                                    for c in HoursCategory::ALL {
                                        option { value: c.as_str(), selected: game.hours_category == Some(c), "{c.label()}" }
                                    }
                                }
                            }
                            if !typical.is_empty() {
                                span { class: "hint align-end", "Typical: {typical.join(\", \")}" }
                            }
                        }
                    }
                    if show_thoughts() {
                        textarea {
                            rows: "3",
                            placeholder: "What did you think?",
                            value: "{game.thoughts}",
                            oninput: move |e| edit(&|g| g.thoughts = e.value()),
                        }
                    }
                    if show_dates() {
                        div { class: "extras",
                            label { class: "field",
                                span { "Started" }
                                input { r#type: "date", value: game.start_date.clone().unwrap_or_default(), oninput: move |e| edit(&|g| g.start_date = Some(e.value())) }
                            }
                            label { class: "field",
                                span { "Finished" }
                                input { r#type: "date", value: game.end_date.clone().unwrap_or_else(today), oninput: move |e| edit(&|g| g.end_date = Some(e.value())) }
                            }
                        }
                    }
                }

                div { class: "dialog-actions",
                    button { class: "link", onclick: move |_| save(false), "Save without a score" }
                    button { class: "primary", disabled: score().is_none(), onclick: move |_| save(true),
                        if score().is_some() { "Save · {place_label}" } else { "Pick a score" }
                    }
                }
            }
        }
    }
}
