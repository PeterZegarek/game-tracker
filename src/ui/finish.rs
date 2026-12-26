//! "You finished": pick a score and the box lands last on that real shelf.
//! Drag it along the shelf, click a neighbor to go before it, or use Move up
//! and Move down, or compare it with the others. Hours, thoughts, dates, a
//! year and 100% wait behind pills.

use std::time::Duration;

use dioxus::prelude::*;

use super::cabinet::{Shelf, ShelfKey, Sizes, SpineHours, color_of, hours_text, score_label};
use super::detail::{BigBox, close_game};
use super::duel::Duel;
use super::steam::shows_steam;
use super::years::{Year, YearLock, YearPills, this_year};
use super::{AppState, format_rating, today};
use crate::config::RatingDisplay;
use crate::db::{Game, HoursCategory, HoursFrom, Status};

fn read_hours(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|h| *h >= 0.0)
}

#[component]
pub fn FinishGame(id: i64) -> Element {
    let mut state = use_context::<AppState>();
    let mut draft = use_signal(|| state.check(state.db().get(id)).flatten());
    let mut score = use_signal(|| draft.peek().as_ref().and_then(|g| g.rating));
    // Index among the chosen score's other games; None = last.
    let mut position = use_signal(|| None::<usize>);
    // Open from the start when Steam has a number to look at.
    let has_steam = move |g: &Game| shows_steam(state, g) && g.steam_hours().is_some();
    let mut show_hours = use_signal(|| draft.peek().as_ref().is_some_and(has_steam));
    // What's in the hours field right now, before it's done being typed. Only
    // the small parts below read it: redrawing the field would undo the typing.
    let mut typing = use_signal(|| None::<Option<f64>>);
    let mut show_thoughts = use_signal(|| false);
    let mut show_dates = use_signal(|| false);
    let mut show_year = use_signal(|| draft.peek().as_ref().is_some_and(|g| g.finish_year.is_some()));
    // The finish date it had before, if any.
    let first_end = use_hook(|| draft.peek().as_ref().and_then(|g| g.end_date.clone()));
    // "Which is better?" is open, and whether it found the place.
    let mut comparing = use_signal(|| false);
    let mut compared = use_signal(|| false);
    let mut saving = use_signal(|| false);

    // Steam's newest total comes in while this page is open. A number typed
    // here stays.
    use_hook(move || state.check_steam(false));
    use_effect(move || {
        let _ = (state.revision)();
        let Ok(Some(now)) = state.db().get(id) else { return };
        let Some(mut g) = draft.peek().clone() else { return };
        if (g.steam_appid, g.steam_minutes) == (now.steam_appid, now.steam_minutes) {
            return;
        }
        let had_steam = has_steam(&g);
        (g.steam_appid, g.steam_minutes) = (now.steam_appid, now.steam_minutes);
        if g.hours_from != HoursFrom::Typed && typing.peek().is_none() {
            (g.hours, g.hours_from) = (now.hours, now.hours_from);
        }
        if !had_steam && has_steam(&g) {
            show_hours.set(true);
        }
        draft.set(Some(g));
    });

    let Some(game) = draft() else {
        return rsx! {};
    };
    let display = state.rating_display();
    let hours_on = !state.config.read().hide_hours;
    let mut close = move || {
        state.modal.set(None);
        close_game(state, id);
    };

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
    let placed = Game { status: Status::Finished, rating: score(), ..game.clone() };
    let mut row = others.clone();
    row.insert(index, placed);
    let place_text = match score() {
        Some(_) if others.is_empty() => "First one on this shelf".to_string(),
        Some(_) => format!("{} of {} on this shelf", index + 1, others.len() + 1),
        None => "Pick a score and it goes on that shelf".to_string(),
    };
    let other_ids: Vec<i64> = others.iter().map(|g| g.id).collect();
    let pick_ids = other_ids.clone();

    // Sizes from the mockup: 180px boxes on a shelf as wide as the sheet.
    let window = (state.case_width)() + 64.0;
    let inner = window.min(1120.0) - 2.0 * (window * 0.03).clamp(20.0, 44.0) - 60.0 + 72.0 - 14.0;
    let sizes = Sizes::fixed(inner, 36.0, 14.0);

    let before = others.get(index).map(|g| g.id);
    let mut save = move |with_score: bool| {
        let Some(mut game) = draft().filter(|_| !saving()) else { return };
        saving.set(true);
        game.status = Status::Finished;
        // A year on its own stays without a date.
        if game.year().is_none() {
            game.end_date = Some(today());
        }
        game.rating = if with_score { score() } else { None };
        spawn(async move {
            // Where the boxes stand now, so they can slide aside for this one.
            // A time limit on both scripts closes the page even if they fail.
            let pack = document::eval("return window.gtFlight.pack()");
            let flies = matches!(tokio::time::timeout(Duration::from_millis(300), pack.join::<bool>()).await, Ok(Ok(true)));
            let db = state.db();
            if state.check(db.update(&game)).is_none() {
                document::eval("document.querySelector('.fin-ov').style.pointerEvents = ''");
                saving.set(false);
                return;
            }
            if let Some(s) = game.rating {
                state.check(db.place_in_score(id, Some(s), before));
            }
            state.view.set(super::View::Rankings);
            // It has to be on the page to land there.
            if !matches!(*state.year.peek(), Year::In(year) if Some(year) == game.year()) {
                state.year.set(Year::All);
            }
            state.refresh();
            if flies {
                let shelve = document::eval(&format!("return await window.gtFlight.shelve({id})"));
                let _ = tokio::time::timeout(Duration::from_millis(2000), shelve.join::<bool>()).await;
            }
            let display = state.rating_display();
            state.notify(match game.rating {
                Some(s) => format!("{} is on the {} shelf", game.title, format_rating(s, display)),
                None => format!("{} is finished, not rated yet", game.title),
            });
            state.modal.set(None);
            close_game(state, id);
        });
    };

    let open_dates = move |_| {
        show_dates.toggle();
        if let Some(g) = draft.write().as_mut() {
            // Today, unless it only gets a year. Closing them takes it back.
            g.end_date = match (show_dates(), g.year()) {
                (true, None) => Some(today()),
                (true, Some(_)) => return,
                (false, _) => first_end.clone(),
            };
        }
    };
    let pick_year = move |year: Option<i32>| {
        if let Some(g) = draft.write().as_mut() {
            // This year is what today's date gives it anyway.
            g.finish_year = year.filter(|y| *y != this_year() && g.finish_year != Some(*y));
            if show_dates() && g.finish_year.is_none() {
                g.end_date = Some(today());
            }
        }
    };

    let steam_hours = game.steam_hours().filter(|_| shows_steam(state, &game));
    let typed = game.hours_from != HoursFrom::Steam;
    let color = color_of(&game);
    let toggle = |on: bool| if on { "btn on" } else { "btn dash" };
    let label = match score() {
        Some(s) => score_label(s, display),
        None => rsx! {},
    };
    let runs = HoursCategory::ALL;
    let current_run = game.hours_category;

    rsx! {
        div {
            class: "ov fin-ov",
            inert: if comparing() { Some("true") } else { None },
            tabindex: "-1",
            role: "dialog",
            "aria-modal": "true",
            "aria-label": "Finished {game.title}",
            onkeydown: move |e: KeyboardEvent| {
                // While it flies to its shelf, Escape skips to the end (flight.js).
                if e.key() == Key::Escape && !saving() {
                    close();
                }
            },
            div { class: "ov-bg", style: "background: radial-gradient(70% 60% at 50% 40%, {color}40, transparent), #0f0e11" }
            div { class: "sheet",
                div { class: "fin-head",
                    div {
                        p { class: "soft", style: "font-size: 17px; margin-bottom: 6px", "You finished" }
                        h2 { class: "fin-title", "{game.title}" }
                    }
                    button { class: "btn", onclick: move |_| close(), "Not yet" }
                }
                div { class: if display == RatingDisplay::Ranks { "fin-ranks" } else { "fin-scores" }, role: "group", "aria-label": "Score",
                    for s in 1..=10 {
                        button {
                            class: if score() == Some(s) { "btn on" } else { "btn" },
                            "aria-label": if display == RatingDisplay::Ranks { format!("{}, {s} out of 10", format_rating(s, display)) } else { format_rating(s, display) },
                            "aria-pressed": if score() == Some(s) { "true" } else { "false" },
                            onmounted: move |e| async move {
                                if s == 1 {
                                    let _ = e.set_focus(true).await;
                                }
                            },
                            onclick: move |_| {
                                score.set(Some(s));
                                position.set(None);
                                compared.set(false);
                            },
                            match display {
                                RatingDisplay::OutOfTen => rsx! { "{s}" },
                                RatingDisplay::Stars => rsx! { super::Rating { rating: s, display, star: 16 } },
                                RatingDisplay::Ranks => rsx! {
                                    super::Rank { score: s, big: true }
                                    b { "{format_rating(s, display)}" }
                                    span { "{s}" }
                                },
                            }
                        }
                    }
                }
                div { class: "mini-cab",
                    Shelf {
                        shelf: ShelfKey::Finishing,
                        games: row,
                        base_height: 180.0,
                        sizes,
                        label,
                        info: place_text,
                        kind: SpineHours::Mine,
                        hours_on,
                        placing: if score().is_some() { Some(id) } else { None },
                        aim: true,
                        line_style: "padding: 46px 24px 0 36px; min-height: 226px".to_string(),
                        on_pick: move |picked: i64| {
                            if let Some(n) = pick_ids.iter().position(|x| *x == picked) {
                                position.set(Some(n));
                                compared.set(false);
                            }
                        },
                        on_drop: move |(dragged, before): (i64, Option<i64>)| {
                            if dragged == id && score().is_some() {
                                let n = before.and_then(|b| other_ids.iter().position(|x| *x == b)).unwrap_or(other_ids.len());
                                position.set(Some(n));
                                compared.set(false);
                            }
                        },
                    }
                }
                div { class: "row", style: "margin: 16px 0 30px",
                    if others.len() > 1 {
                        button { class: "btn", onclick: move |_| comparing.set(true), "Which is better?" }
                    }
                    button {
                        class: if score().is_some() && index > 0 { "btn" } else { "btn off" },
                        disabled: score().is_none() || index == 0,
                        onclick: move |_| {
                            position.set(Some(index.saturating_sub(1)));
                            compared.set(false);
                        },
                        "Move up"
                    }
                    button {
                        class: if score().is_some() && index < others.len() { "btn" } else { "btn off" },
                        disabled: score().is_none() || index >= others.len(),
                        onclick: move |_| {
                            position.set(Some(index + 1));
                            compared.set(false);
                        },
                        "Move down"
                    }
                    span { class: "soft", style: "font-size: 15px; margin-left: 8px", 
                        if compared() {
                            "Placed by your picks."
                        } else if others.len() > 1 {
                            "It starts last. Compare it, drag it, or leave it for later."
                        } else {
                            "It starts last. Drag it along the shelf, or leave it and sort it out later."
                        }
                    }
                }
                div { class: "row",
                    span { style: "font-weight: 800; font-size: 17px; margin-right: 6px", "Add if you like" }
                    button { class: toggle(show_hours()), "aria-pressed": "{show_hours()}", onclick: move |_| show_hours.toggle(), "Hours" }
                    button { class: toggle(show_thoughts()), "aria-pressed": "{show_thoughts()}", onclick: move |_| show_thoughts.toggle(), "Thoughts" }
                    button { class: toggle(show_dates()), "aria-pressed": "{show_dates()}", onclick: open_dates, "Dates" }
                    button { class: toggle(show_year()), "aria-pressed": "{show_year()}", onclick: move |_| show_year.toggle(), "Year" }
                    button {
                        class: toggle(game.completed_100),
                        "aria-pressed": "{game.completed_100}",
                        onclick: move |_| {
                            if let Some(g) = draft.write().as_mut() {
                                g.completed_100 = !g.completed_100;
                            }
                        },
                        "100% complete"
                    }
                }
                if show_hours() {
                    div { class: "fin-hours",
                        label { class: "f", style: "width: 150px", "Hours"
                            input {
                                r#type: "number",
                                min: "0",
                                step: "0.5",
                                value: game.hours.map(|h| h.to_string()).unwrap_or_default(),
                                placeholder: "Optional",
                                // The scores keep the focus when it's open from the start.
                                onmounted: move |e| async move {
                                    if steam_hours.is_none() {
                                        let _ = e.set_focus(true).await;
                                    }
                                },
                                oninput: move |e| typing.set(Some(read_hours(&e.value()))),
                                // On change, not every keystroke, so typing "1." isn't cleared.
                                onchange: move |e| {
                                    let hours = read_hours(&e.value());
                                    if let Some(g) = draft.write().as_mut() {
                                        g.hours = hours;
                                        g.hours_from = if hours.is_some() && hours == steam_hours { HoursFrom::Steam } else { HoursFrom::Typed };
                                    }
                                },
                            }
                        }
                        if let Some(steam) = steam_hours {
                            UseSteams {
                                typing,
                                typed,
                                steam,
                                onclick: move |_| {
                                    if let Some(g) = draft.write().as_mut() {
                                        g.hours = Some(steam);
                                        g.hours_from = HoursFrom::Steam;
                                    }
                                    typing.set(None);
                                    document::eval("document.querySelector('.fin-hours input').focus()");
                                },
                            }
                        }
                        div { class: "f", "Run type",
                            div { class: "row", role: "group", "aria-label": "Run type",
                                for c in runs {
                                    button {
                                        class: if current_run == Some(c) { "btn on" } else { "btn" },
                                        "aria-pressed": if current_run == Some(c) { "true" } else { "false" },
                                        onclick: move |_| {
                                            if let Some(g) = draft.write().as_mut() {
                                                g.hours_category = if g.hours_category == Some(c) { None } else { Some(c) };
                                            }
                                        },
                                        "{c.label()}"
                                    }
                                }
                            }
                        }
                    }
                    if let Some(steam) = steam_hours {
                        SteamNote { typing, typed, steam }
                    }
                }
                if show_thoughts() {
                    label { class: "f", style: "margin-top: 18px", "Thoughts"
                        textarea {
                            rows: "3",
                            placeholder: "What did you think?",
                            value: "{game.thoughts}",
                            oninput: move |e| {
                                if let Some(g) = draft.write().as_mut() {
                                    g.thoughts = e.value();
                                }
                            },
                        }
                    }
                }
                if show_year() {
                    div { class: "f", style: "margin-top: 18px", "Year"
                        if game.has_end_date() {
                            YearLock { game: game.clone() }
                        } else {
                            YearPills { value: Some(game.finish_year.unwrap_or_else(this_year)), on_pick: pick_year }
                            span { class: "soft year-note", role: "status",
                                if let Some(year) = game.finish_year {
                                    "Saves just {year}, with no finish date."
                                } else {
                                    "It saves today as the finish date. Finished it earlier? Pick the year and it saves just that."
                                }
                            }
                        }
                    }
                }
                if show_dates() {
                    div { class: "row", style: "gap: 16px; margin-top: 18px; align-items: flex-start",
                        label { class: "f", "Started"
                            input {
                                r#type: "date",
                                value: game.start_date.clone().unwrap_or_default(),
                                oninput: move |e| {
                                    if let Some(g) = draft.write().as_mut() {
                                        g.start_date = Some(e.value());
                                    }
                                },
                            }
                        }
                        label { class: "f", "Finished"
                            input {
                                r#type: "date",
                                value: game.end_date.clone().unwrap_or_default(),
                                oninput: move |e| {
                                    if let Some(g) = draft.write().as_mut() {
                                        g.end_date = Some(e.value());
                                    }
                                },
                            }
                        }
                    }
                }
                div { class: "row", style: "margin-top: 34px",
                    button {
                        class: if score().is_some() { "btn pri lg" } else { "btn pri lg off" },
                        disabled: score().is_none(),
                        onclick: move |_| save(true),
                        if score().is_some() { "Put it on the shelf" } else { "Pick a score first" }
                    }
                    button { class: "btn plain lg", onclick: move |_| save(false), "Save without a score" }
                }
            }
            // The box that flies to the shelf, hidden until then.
            div { class: "lander", BigBox { game: game.clone(), height: 440.0, kind: SpineHours::Mine } }
        }
        if let Some(s) = score().filter(|_| comparing()) {
            Duel {
                score: s,
                entrant: game.clone(),
                on_place: move |place: Option<usize>| {
                    if place.is_some() {
                        position.set(place);
                        compared.set(true);
                    }
                    comparing.set(false);
                },
            }
        }
    }
}

/// Whether the hours are the user's own: what's being typed, or else the draft.
fn is_own(typing: Signal<Option<Option<f64>>>, typed: bool, steam: f64) -> bool {
    typing().map_or(typed, |hours| hours != Some(steam))
}

/// The button that puts Steam's number back. It shows while typing, and stays
/// put when the field loses focus, so the first click on it counts.
#[component]
fn UseSteams(typing: Signal<Option<Option<f64>>>, typed: bool, steam: f64, onclick: EventHandler<()>) -> Element {
    if !is_own(typing, typed, steam) {
        return rsx! {};
    }
    let number = hours_text(steam).replace(" h", "");
    rsx! {
        button { class: "btn", onclick: move |_| onclick.call(()), "Use Steam's {number}" }
    }
}

#[component]
fn SteamNote(typing: Signal<Option<Option<f64>>>, typed: bool, steam: f64) -> Element {
    rsx! {
        div { class: "soft from",
            if is_own(typing, typed, steam) { "Yours stays, even as Steam goes up." } else { "From Steam. Type over it and yours stays." }
        }
    }
}
