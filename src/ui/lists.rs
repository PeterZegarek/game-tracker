//! Backlog & lists: the same cabinet, with a shelf per status. The backlog
//! keeps its priority order (next up on the left). Drag a game to another
//! shelf to change its status, or onto now playing to start it.

use dioxus::prelude::*;

use super::cabinet::{Cabinet, HoursSwitch, NowPlaying, Shelf, ShelfKey, Sizes, SpineHours, count_text, total_hours_text};
use super::AppState;
use crate::db::{Game, Status};
use crate::platforms::everyday_name;

#[component]
pub fn ListsView() -> Element {
    let state = use_context::<AppState>();
    let _ = (state.revision)();
    let db = state.db();
    let platforms = state.platforms();
    let hours_on = !state.config.read().hide_hours;
    let sizes = Sizes::new((state.case_width)());
    let playing = state.check(db.by_status(Status::Playing)).unwrap_or_default();

    let shelves = [
        (Status::Backlog, 190.0, "Next up is on the left"),
        (Status::Wishlist, 140.0, "Not owned yet"),
        (Status::Paused, 140.0, "Started, on hold"),
        (Status::Dropped, 140.0, "Not finishing"),
    ];

    let place = move |status: Status, (id, before): (i64, Option<i64>)| {
        let old = state.db().get(id).ok().flatten();
        state.write(state.db().place_in_status(id, status, before));
        if let Some(old) = old
            && old.status != status
        {
            state.notify(format!("{} moved to {}", old.title, status.label()));
        }
    };

    // Platform tab on each cover: the first platform it's owned on.
    let tag_of = |g: &Game| g.owned_on.iter().find_map(|p| platforms.tag(*p)).map(|t| (g.id, everyday_name(&t.platform)));

    rsx! {
        h1 { class: "vh", "Backlog and lists" }
        NowPlaying { games: playing, sizes, accepts_drop: true, tools: rsx! { HoursSwitch {} } }
        Cabinet {
            for (status, base, hint) in shelves {
                {
                    let games = state.check(db.by_status(status)).unwrap_or_default();
                    let mut info = count_text(games.len());
                    let times: Vec<f64> = games.iter().filter_map(|g| SpineHours::Typical.of(g)).collect();
                    let typical: f64 = times.iter().sum();
                    if status == Status::Backlog && hours_on && typical > 0.0 {
                        info = format!("{info}, about {}", total_hours_text(typical));
                        if times.len() < games.len() {
                            info = format!("{info} for {} of them", times.len());
                        }
                    }
                    let tags: Vec<(i64, String)> = games.iter().filter_map(tag_of).collect();
                    rsx! {
                        Shelf {
                            key: "{status}",
                            shelf: ShelfKey::Status(status),
                            games,
                            base_height: base,
                            sizes,
                            label: rsx! { "{status.label()}" },
                            small_label: true,
                            info,
                            hint: hint.to_string(),
                            kind: SpineHours::Typical,
                            hours_on,
                            tags,
                            want: status == Status::Wishlist,
                            bright: status == Status::Backlog,
                            on_drop: move |drop| place(status, drop),
                        }
                    }
                }
            }
        }
    }
}
