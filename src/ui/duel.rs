//! The "Which is better?" page: two boxes at a time, until a shelf is in order
//! or a game that was just finished has its place. The steps are in src/duel.rs.

use std::rc::Rc;

use dioxus::prelude::*;

use super::cabinet::{GameBox, SpineHours, color_of, count_text};
use super::{AppState, Rating};
use crate::config::RatingDisplay;
use crate::db::{Game, SortColumn};
use crate::duel::{self, Pick, Question};
use crate::shelf::{self, Item, SIDE_GAP, Spot};

/// How the games of a score are called: "8s", "4 star games", "Prized games".
pub fn games_of(score: i64, display: RatingDisplay) -> String {
    match display {
        RatingDisplay::OutOfTen => format!("{score}s"),
        RatingDisplay::Stars => format!("{} star games", score as f64 / 2.0),
        RatingDisplay::Ranks => format!("{} games", crate::ranks::name(score)),
    }
}

/// Games on a score's shelf, in order.
fn on_shelf(state: AppState, score: i64) -> Vec<Game> {
    state.check(state.db().ranked()).unwrap_or_default().into_iter().filter(|g| g.rating == Some(score)).collect()
}

/// Sorts a whole shelf, or with `entrant` finds that game's place on it.
/// `on_place` gets the place, or None for "Never mind".
#[component]
pub fn Duel(score: i64, entrant: Option<Game>, on_place: Option<EventHandler<Option<usize>>>) -> Element {
    let mut state = use_context::<AppState>();
    // The shelf as it was when the page opened, and with the entrant last.
    let games = use_hook(|| {
        let mut games = on_shelf(state, score);
        if let Some(new) = &entrant {
            games.retain(|g| g.id != new.id);
            games.push(new.clone());
        }
        Rc::new(games)
    });
    let new_id = entrant.as_ref().map(|g| g.id);
    let list = use_hook(|| Rc::new(games.iter().map(|g| g.id).filter(|id| Some(*id) != new_id).collect::<Vec<i64>>()));
    let mut picks = use_signal(Vec::<Pick>::new);
    let mut stopped = use_signal(|| false);
    // The pick being shown for a moment, before the next two games.
    let mut chosen = use_signal(|| None::<Pick>);
    let mut size = use_signal(window_size);

    let step: Result<Vec<i64>, Question> = match new_id {
        Some(id) => duel::place(id, &list, &picks.read()).map(|_| Vec::new()),
        None => duel::sort(&list, &picks.read()),
    };

    let placing = list.clone();
    let choose = use_callback(move |pick: Pick| {
        if chosen.peek().is_some() {
            return;
        }
        chosen.set(Some(pick));
        let list = placing.clone();
        spawn(async move {
            if pick != Pick::Tie && !state.config.peek().no_animations {
                tokio::time::sleep(std::time::Duration::from_millis(260)).await;
            }
            picks.write().push(pick);
            chosen.set(None);
            if let (Some(id), Some(done)) = (new_id, on_place)
                && let Ok(at) = duel::place(id, &list, &picks.peek())
            {
                return done.call(Some(at));
            }
            // The box that was pressed may be gone, and the arrow keys with it.
            document::eval("setTimeout(() => { const o = document.querySelector('.duel-ov'); if (o && !o.contains(document.activeElement)) o.focus({ preventScroll: true }); }, 30)");
        });
    });
    let mut back = move || {
        if chosen.peek().is_none() {
            if stopped() {
                stopped.set(false);
            } else {
                picks.write().pop();
            }
        }
    };
    let mut leave = move || match on_place {
        Some(done) => done.call(None),
        None => state.modal.set(None),
    };
    let mut stop = move || {
        if chosen.peek().is_some() {
            return;
        }
        if new_id.is_some() || picks.peek().is_empty() || stopped() {
            leave();
        } else {
            stopped.set(true);
        }
    };

    let display = state.rating_display();
    let hours_on = !state.config.read().hide_hours;
    let hours_of = move |g: &Game| SpineHours::Mine.of(g).filter(|_| hours_on);
    let named = games_of(score, display);
    let find = |id: i64| games.iter().find(|g| g.id == id);
    let (width, height) = size();
    let label = rsx! { Rating { rating: score, display, star: 20 } };

    let question = match step {
        Err(question) if !stopped() => question,
        step => {
            // Done, or stopped partway.
            let sorted = step.as_ref().err().map(|q| q.placed.len());
            let order = step.unwrap_or_else(|q| duel::stopped(&list, &q));
            let shown: Vec<(Game, i64)> = order
                .iter()
                .enumerate()
                .filter_map(|(at, id)| Some((find(*id)?.clone(), list.iter().position(|x| x == id)? as i64 - at as i64)))
                .collect();
            let moved = shown.iter().any(|(_, by)| *by != 0);
            // On as many shelves as they need.
            let room = width.min(1120.0) - 150.0;
            let mut rows: Vec<Vec<(Game, i64)>> = Vec::new();
            let mut x = f64::MAX;
            for (game, by) in shown.iter().cloned() {
                let w = shelf::spine_width(hours_of(&game)) + shelf::cover_width(160.0) + 16.0;
                if x + w > room {
                    rows.push(Vec::new());
                    x = 0.0;
                }
                x += w;
                rows.last_mut().unwrap().push((game, by));
            }
            let color = shown.first().map(|(g, _)| color_of(g)).unwrap_or_default();
            let n = picks.read().len();
            let summary = match sorted {
                Some(sorted) => format!("You sorted {sorted} of {}. The rest stay where they were.", order.len()),
                None if n == 1 => "1 pick".to_string(),
                None => format!("{n} picks"),
            };
            let keep_named = named.clone();
            let keep = move |_| {
                if state.check(state.db().reorder(SortColumn::RankInScore, &order)).is_some() {
                    state.notify(format!("Your {keep_named} are in their new order"));
                    state.refresh();
                    state.modal.set(None);
                }
            };
            return rsx! {
                div {
                    class: "ov duel-ov",
                    tabindex: "-1",
                    role: "dialog",
                    "aria-modal": "true",
                    "aria-label": "The new order",
                    onkeydown: move |e: KeyboardEvent| if e.key() == Key::Escape { leave() },
                    div { class: "ov-bg", style: "background: radial-gradient(70% 60% at 50% 40%, {color}40, transparent), #0f0e11" }
                    div { class: "sheet", style: "position: relative",
                        div { class: "fin-head", style: "margin-bottom: 28px",
                            div {
                                p { class: "soft", style: "font-size: 17px; margin-bottom: 6px", "{summary}" }
                                h2 { class: "fin-title",
                                    if moved { "Your {named}, in order" } else { "Your {named} were already in order" }
                                }
                            }
                        }
                        div { class: "mini-cab",
                            // Every box faces out, so each can show how far it moved.
                            for (r, row) in rows.iter().enumerate() {
                                div { key: "{r}",
                                    if r > 0 {
                                        div { class: "strip" }
                                    }
                                    div { class: "line done-line",
                                        for (game, by) in row.iter().cloned() {
                                            div { key: "{game.id}", class: "done-box",
                                                GameBox {
                                                    hours: hours_of(&game),
                                                    game,
                                                    height: 160.0,
                                                    spot: Spot { index: 0, front: true, flip: false },
                                                    kind: SpineHours::Mine,
                                                    margin: 0.0,
                                                    drag: false,
                                                    sample: true,
                                                }
                                                if by != 0 {
                                                    span { class: if by < 0 { "moved down" } else { "moved" },
                                                        if by > 0 { "Up {by}" } else { "Down {-by}" }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            div { class: "slab", style: "padding: 0 36px; --lip: #fff; background: linear-gradient({color}38, {color}14), #ffffff17",
                                b { style: "font-size: 32px", {label} }
                                span { "{count_text(shown.len())}" }
                            }
                        }
                        div { class: "row", style: "margin-top: 30px",
                            if moved {
                                button { class: "btn pri lg", onmounted: focus, onclick: keep, "Keep this order" }
                                button { class: "btn lg", onclick: move |_| leave(), "Leave it how it was" }
                            } else {
                                button { class: "btn pri lg", onmounted: focus, onclick: move |_| leave(), "Done" }
                            }
                            if n > 0 {
                                button { class: "btn plain lg", onclick: move |_| back(), "Back to picking" }
                            }
                        }
                    }
                }
            };
        }
    };

    // They swap sides every time, so neither side is always the newcomer.
    let mut pair = [(question.other, Pick::Other), (question.new, Pick::New)];
    if picks.read().len() % 2 == 1 {
        pair.reverse();
    }
    let sides = pair.map(|(_, pick)| pick);
    let colors = pair.map(|(id, _)| find(id).map(color_of).unwrap_or_default());
    let boxes: Vec<(Game, Pick)> = pair.iter().filter_map(|(id, pick)| Some((find(*id)?.clone(), *pick))).collect();
    let tall = (height - 440.0).clamp(230.0, 370.0).round();
    let placed: Vec<Game> = question.placed.iter().filter_map(|id| find(*id).cloned()).collect();
    let items: Vec<Item> = placed.iter().map(|g| Item { hours: hours_of(g), keep_front: false }).collect();
    let row = shelf::pack(&items, 96.0, (width - 40.0).min(1000.0) - 50.0, 10.0).into_iter().next().unwrap_or_default();
    let start = picks.read().is_empty();
    let most = duel::most_picks(list.len());

    rsx! {
        div {
            class: "ov duel-ov",
            tabindex: "-1",
            role: "dialog",
            "aria-modal": "true",
            "aria-label": "Which is better?",
            style: "background: radial-gradient(45% 60% at 27% 48%, {colors[0]}66, transparent), radial-gradient(45% 60% at 73% 48%, {colors[1]}66, transparent), #0f0e11",
            onmounted: focus,
            onresize: move |e: Event<ResizeData>| {
                if let Ok(now) = e.get_border_box_size()
                    && *size.peek() != (now.width, now.height)
                {
                    size.set((now.width, now.height));
                }
            },
            onkeydown: move |e: KeyboardEvent| match e.key() {
                Key::Escape => stop(),
                Key::ArrowLeft => choose.call(sides[0]),
                Key::ArrowRight => choose.call(sides[1]),
                _ => {}
            },
            div { class: "duel",
                div { class: "duel-top",
                    div {
                        h1 { "Which is better?" }
                        p { class: "soft",
                            if new_id.is_some() {
                                "Finding its place among your {named}, {most} "
                                if most == 1 { "pick" } else { "picks" }
                                " at most"
                            } else {
                                "Sorting your {named}. The scores stay the same."
                            }
                        }
                    }
                    button { class: "btn", onclick: move |_| stop(), if new_id.is_some() { "Never mind" } else { "Stop here" } }
                }
                div { class: if chosen().is_some_and(|c| c != Pick::Tie) { "pair chose" } else { "pair" },
                    for (game, pick) in boxes {
                        button {
                            key: "{game.id}",
                            class: if chosen() == Some(pick) { "one won" } else { "one" },
                            "aria-label": "{game.title}",
                            onclick: move |_| choose.call(pick),
                            GameBox {
                                game: game.clone(),
                                height: tall,
                                spot: Spot { index: 0, front: true, flip: false },
                                hours: hours_of(&game),
                                kind: SpineHours::Mine,
                                margin: 0.0,
                                drag: false,
                                sample: true,
                                at_once: true,
                            }
                            b { "{game.title}" }
                        }
                    }
                }
                div { class: "duel-foot",
                    div { class: "row",
                        button { class: if start { "btn off" } else { "btn" }, disabled: start, onclick: move |_| back(), "Back" }
                        button { class: "btn", onclick: move |_| choose.call(Pick::Tie), "Too close to call" }
                    }
                    if new_id.is_none() {
                        div { class: "mini-cab",
                            div { class: "line",
                                for spot in row {
                                    GameBox {
                                        key: "{placed[spot.index].id}",
                                        game: placed[spot.index].clone(),
                                        height: 96.0,
                                        spot: Spot { flip: false, ..spot },
                                        hours: items[spot.index].hours,
                                        kind: SpineHours::Mine,
                                        margin: if spot.front { 10.0 } else { SIDE_GAP },
                                        drag: false,
                                        sample: true,
                                    }
                                }
                            }
                            div { class: "slab", style: "--lip: #ffffff80; background: #ffffff17",
                                b { style: "font-size: 24px", {label} }
                                span { "{placed.len()} of {list.len()} in order so far" }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn focus(e: MountedEvent) {
    spawn(async move {
        let _ = e.set_focus(true).await;
    });
}

/// The page's size before it's measured.
fn window_size() -> (f64, f64) {
    let window = dioxus::desktop::window();
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    (size.width, size.height)
}
