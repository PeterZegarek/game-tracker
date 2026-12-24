//! The optional Steam link: its section in Settings, and the lines that say
//! where a game's hours came from. The import itself is in `import`.

use dioxus::prelude::*;

use super::cabinet::{count_text, hours_text};
use super::{AppState, Modal};
use crate::db::{Game, HoursFrom};
use crate::steam::{self, SteamGame};

/// What the last check found, for this launch only.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SteamStatus {
    /// The account's games, to pick one by hand.
    pub games: Vec<SteamGame>,
    pub checking: bool,
    /// "9:02 AM"
    pub checked_at: Option<String>,
    pub problem: Option<String>,
}

/// "22 hours", "1 hour"
pub fn hours_words(hours: f64) -> String {
    if hours == 1.0 { "1 hour".to_string() } else { hours_text(hours).replace(" h", " hours") }
}

/// Whether Steam's side is shown for this game.
pub fn shows_steam(state: AppState, game: &Game) -> bool {
    state.config.read().has_steam() && steam::can_follow(game)
}

impl AppState {
    /// Asks Steam for the current hours, in the background. Problems only show
    /// in Settings, and the hours stay as they are.
    pub fn check_steam(mut self, say: bool) {
        let config = self.config.peek().clone();
        if !config.has_steam() || self.steam.peek().checking {
            return;
        }
        self.steam.write().checking = true;
        let (creds, db, later) = (self.credentials(), self.db(), config.steam_hours_later);
        // Not tied to the page that asked, which may close first.
        dioxus::dioxus_core::spawn_forever(async move {
            let found = steam::check(&config.steam_key, &config.steam_id, &creds, &db).await;
            // Unlinked, linked to another account or moved in the meantime.
            let same = {
                let now = self.config.peek();
                now.steam_id == config.steam_id && now.steam_key == config.steam_key && now.db_path() == config.db_path()
            };
            let result = match found {
                Ok(_) if !same => Ok(None),
                Ok((games, totals)) => match tokio::task::spawn_blocking(move || db.save_steam(&totals, !later)).await {
                    Ok(saved) => saved.map(|changed| Some((games, changed))),
                    Err(e) => Err(e.to_string()),
                },
                Err(e) => Err(e),
            };
            let mut status = self.steam.write();
            status.checking = false;
            match result {
                Ok(None) => {}
                Ok(Some((games, changed))) => {
                    status.games = games;
                    status.checked_at = Some(time_now());
                    status.problem = None;
                    drop(status);
                    if changed {
                        self.refresh();
                    }
                    if say {
                        self.notify("Your Steam hours are up to date");
                    }
                }
                Err(problem) => status.problem = same.then_some(problem),
            }
        });
    }
}

pub fn time_now() -> String {
    chrono::Local::now().format("%-I:%M %p").to_string()
}

/// "Steam games and hours", the last section in Settings.
#[component]
pub fn SteamSection() -> Element {
    let mut state = use_context::<AppState>();
    let _ = (state.revision)();
    let config = state.config.read().clone();
    let mut key = use_signal(String::new);
    let mut profile = use_signal(String::new);
    let mut show_help = use_signal(|| false);
    let mut linking = use_signal(|| false);
    let mut problem = use_signal(|| None::<String>);

    let link = move |_| {
        if linking() {
            return;
        }
        linking.set(true);
        problem.set(None);
        spawn(async move {
            let (creds, db) = (state.credentials(), state.db());
            let config = state.config.peek().clone();
            let found = if config.has_steam() {
                steam::look_again(config.steam_key, config.steam_id, config.steam_name, creds, db).await
            } else {
                steam::link(key(), profile(), creds, db).await
            };
            match found {
                Ok(found) => {
                    state.linking.set(Some(found));
                    state.modal.set(Some(Modal::SteamImport));
                }
                Err(e) => problem.set(Some(e)),
            }
            linking.set(false);
        });
    };
    let unlink = move |_| {
        if state.check(state.db().unlink_steam()).is_none() {
            return;
        }
        state.change_config(|c| {
            c.steam_key.clear();
            c.steam_id.clear();
            c.steam_name.clear();
            c.steam_hours_later = false;
        });
        state.steam.set(SteamStatus::default());
        problem.set(None);
        key.set(String::new());
        profile.set(String::new());
        state.refresh();
        state.notify("Unlinked. Your hours stay.");
    };

    let status = state.steam.read().clone();
    let body = if config.has_steam() {
        let all = state.check(state.db().all()).unwrap_or_default();
        let follow = all.iter().filter(|g| g.hours_from == HoursFrom::Steam).count();
        let typed = all.iter().filter(|g| steam::can_follow(g) && g.hours_from == HoursFrom::Typed && g.hours.is_some() && g.steam_hours().is_some()).count();
        let mut line = format!("{} {} Steam", count_text(follow), if follow == 1 { "follows" } else { "follow" });
        if typed > 0 {
            line = format!("{line}, {typed} {} as you typed {}", if typed == 1 { "stays" } else { "stay" }, if typed == 1 { "it" } else { "them" });
        }
        if status.checking {
            line = format!("{line}. Checking…");
        } else if let Some(at) = &status.checked_at {
            line = format!("{line}. Last checked today at {at}.");
        } else {
            line.push('.');
        }
        rsx! {
            div { class: "steam-state",
                b { "{config.steam_name}" }
                span { class: "soft", role: "status", "{line}" }
            }
            div { class: "row",
                button { class: "btn", disabled: linking(), onclick: link, if linking() { "Looking…" } else { "Import games and hours" } }
                button { class: "btn", disabled: status.checking, onclick: move |_| state.check_steam(true), "Check now" }
                button { class: "btn", onclick: unlink, "Unlink" }
            }
            if let Some(problem) = &status.problem {
                p { class: "steam-line bad-text", role: "status", "The last check didn't work, so your hours stayed the same. {problem}" }
            }
            if let Some(problem) = problem() {
                p { class: "steam-line bad-text", role: "status", "{problem}" }
            }
            p { class: "soft steam-line",
                if config.steam_hours_later {
                    "No hours are filled in until you pick them. Import games and hours shows what Steam has."
                } else {
                    "Importing shows your Steam games again. Games already here and hours you typed stay as they are, and unlinking keeps them too."
                }
            }
        }
    } else {
        rsx! {
            div { class: "keys",
                label { class: "f", "Steam Web API key"
                    input { r#type: "password", autocomplete: "off", value: "{key}", oninput: move |e| key.set(e.value()) }
                }
                label { class: "f", "Your Steam profile link"
                    input { autocomplete: "off", placeholder: "steamcommunity.com/id/you", value: "{profile}", oninput: move |e| profile.set(e.value()) }
                }
            }
            div { class: "row", style: "margin-top: 14px",
                button { class: "btn", disabled: linking(), onclick: link, if linking() { "Looking…" } else { "Save and link" } }
                button { class: "btn plain", "aria-expanded": "{show_help()}", onclick: move |_| show_help.toggle(), "How to get a key" }
            }
            if let Some(problem) = problem() {
                p { class: "steam-line bad-text", role: "status", "{problem}" }
            }
            if show_help() {
                ol { class: "soft help",
                    li { "Turn on Steam Guard in the Steam app on your phone, if it isn't on yet. Steam won't give out a key without it." }
                    li { "Sign in at steamcommunity.com/dev/apikey, type localhost as the domain, and copy the key." }
                    li { "Open your Steam profile, copy its link, and paste both here." }
                }
            }
        }
    };

    rsx! {
        section { class: "set",
            div {
                h3 { "Steam games and hours" }
                p { class: "soft set-note", "Optional. Brings in PC games you pick and keeps their hours up to date. The key stays on this computer, and your profile can stay private." }
            }
            div { {body} }
        }
    }
}

/// Under the hours field while editing: where the number came from.
#[component]
pub fn HoursSource(draft: Signal<Game>) -> Element {
    let state = use_context::<AppState>();
    let mut picking = use_signal(|| false);
    let game = draft();
    if !shows_steam(state, &game) {
        return rsx! {};
    }
    if picking() {
        let list = steam::likely_first(&state.steam.read().games, &game.title);
        return rsx! {
            div { class: "f", "Which Steam game is it?"
                if list.is_empty() {
                    span { class: "soft", "Your Steam games haven't loaded. Press Check now in Settings, then try again." }
                }
                div { class: "steam-games",
                    for g in list {
                        {
                            let (appid, minutes) = (g.appid, g.minutes);
                            let picked = Game { steam_minutes: Some(minutes), ..game.clone() };
                            let hours = picked.steam_hours().map(hours_text).unwrap_or_default();
                            rsx! {
                                button {
                                    key: "{appid}",
                                    class: "btn",
                                    onclick: move |_| {
                                        let mut d = draft.write();
                                        d.steam_appid = Some(appid);
                                        d.steam_minutes = Some(minutes);
                                        // Typed hours stay; the rest take the new game's.
                                        if (steam::is_blank(&d) || d.hours_from == HoursFrom::Steam) && d.steam_hours().is_some() {
                                            d.hours = d.steam_hours();
                                            d.hours_from = HoursFrom::Steam;
                                        }
                                        picking.set(false);
                                    },
                                    span { "{g.name}" }
                                    span { "{hours}" }
                                }
                            }
                        }
                    }
                }
                button { class: "credit-link", style: "align-self: flex-start", onclick: move |_| picking.set(false), "None of these" }
            }
        };
    }
    let pick = |text: &'static str| rsx! {
        button { class: "credit-link", onclick: move |_| picking.set(true), "{text}" }
    };
    let Some(steam_hours) = game.steam_hours() else {
        let matched = game.steam_appid.is_some();
        return rsx! {
            div { class: "soft from",
                if matched { "Steam has no hours for it yet." } else { "Not matched to a Steam game." }
                {pick(if matched { "Wrong game?" } else { "Pick it" })}
            }
        };
    };
    if game.hours_from == HoursFrom::Steam {
        return rsx! {
            div { class: "soft from", "From Steam, and goes up as you play. Type over it and yours stays."
                {pick("Wrong game?")}
            }
        };
    }
    let typed = if game.hours.is_some() { "You typed this. " } else { "" };
    rsx! {
        div { class: "soft from", "{typed}Steam says {hours_words(steam_hours)} in total."
            button {
                class: "credit-link",
                onclick: move |_| {
                    let mut d = draft.write();
                    d.hours = Some(steam_hours);
                    d.hours_from = HoursFrom::Steam;
                },
                "Use Steam's"
            }
            {pick("Wrong game?")}
        }
    }
}

/// On the game page, when a typed number differs from Steam's.
#[component]
pub fn SteamSays(game: Game) -> Element {
    let state = use_context::<AppState>();
    let id = game.id;
    let Some(hours) = game.steam_hours().filter(|_| shows_steam(state, &game)) else {
        return rsx! {};
    };
    if game.hours_from == HoursFrom::Steam || game.hours == Some(hours) {
        return rsx! {};
    }
    rsx! {
        div { class: "soft from steam-says", "Steam says {hours_words(hours)}."
            button { class: "credit-link", onclick: move |_| state.write(state.db().follow_steam(id)), "Use Steam's" }
        }
    }
}
