//! Visual options, data folder, backups, export, platforms and accounts.

use dioxus::prelude::*;

use super::cabinet::{GameBox, SpineHours, color_of, count_text, score_label, score_style, total_hours_text};
use super::{AppState, Modal};
use crate::platforms::everyday_name;
use crate::config::{Config, DB_FILE_NAME, RatingDisplay};
use crate::db::{Db, Game};
use crate::shelf::Spot;
use crate::{export, igdb};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Look,
    Games,
    Data,
    Help,
}

const TABS: [(Tab, &str, &str); 4] =
    [(Tab::Look, "look", "Look"), (Tab::Games, "games", "Games and accounts"), (Tab::Data, "data", "Your data"), (Tab::Help, "help", "Updates and help")];

#[component]
pub fn SettingsView() -> Element {
    let state = use_context::<AppState>();
    // What the Games and accounts tab needs you for, if anything.
    let needs = state.steam.read().problem.is_some().then_some("Steam has a problem");
    let mut tab = use_signal(|| if needs.is_some() { Tab::Games } else { Tab::Look });
    let mut own_keys = use_signal(|| false);
    let mut steam = use_signal(|| false);
    use_effect(move || {
        let mut asked = state.own_keys;
        if asked() {
            asked.set(false);
            tab.set(Tab::Games);
            own_keys.set(true);
        }
        let mut asked = state.link_steam;
        if asked() {
            asked.set(false);
            tab.set(Tab::Games);
            steam.set(true);
            // Once it has unfolded.
            document::eval(
                "requestAnimationFrame(() => requestAnimationFrame(() => document.querySelector('#panel-games .g-help')?.closest('.opt').scrollIntoView({ block: 'center', behavior: 'instant' })))",
            );
        }
    });
    let onkeydown = move |e: KeyboardEvent| {
        let at = TABS.iter().position(|(t, ..)| *t == tab()).unwrap_or_default();
        let to = match e.key() {
            Key::ArrowDown | Key::ArrowRight => (at + 1) % TABS.len(),
            Key::ArrowUp | Key::ArrowLeft => (at + TABS.len() - 1) % TABS.len(),
            Key::Home => 0,
            Key::End => TABS.len() - 1,
            _ => return,
        };
        e.prevent_default();
        tab.set(TABS[to].0);
        document::eval(&format!("document.getElementById('tab-{}')?.focus()", TABS[to].1));
    };
    rsx! {
        div { class: "settings",
            h1 { class: "settings-title", "Settings" }
            div { class: "cab settings-cab",
                div { class: "tabs", role: "tablist", "aria-label": "Settings", onkeydown,
                    for (this, id, name) in TABS {
                        button {
                            key: "{id}",
                            id: "tab-{id}",
                            role: "tab",
                            "aria-controls": "panel-{id}",
                            "aria-selected": if tab() == this { "true" } else { "false" },
                            tabindex: if tab() == this { "0" } else { "-1" },
                            onclick: move |_| tab.set(this),
                            "{name}"
                            if let Some(needs) = needs.filter(|_| this == Tab::Games) {
                                span { class: "dot", role: "img", "aria-label": ", {needs}", title: "{needs}" }
                            }
                        }
                    }
                }
                // All four stay in the page, so typed keys and a running check
                // outlive a switch to another tab.
                for (this, id, _) in TABS {
                    div { key: "{id}", class: "panel", id: "panel-{id}", role: "tabpanel", "aria-labelledby": "tab-{id}", hidden: tab() != this,
                        match this {
                            Tab::Look => rsx! { Look {} },
                            Tab::Games => rsx! { Games { own_keys, steam } },
                            Tab::Data => rsx! { Data {} },
                            Tab::Help => rsx! { Help {} },
                        }
                    }
                }
            }
        }
    }
}

/// One setting: its name and a line about it, what you can do, and what one of
/// those buttons opened below them.
pub fn row(name: Element, about: Element, actions: Element, fold: Option<Element>) -> Element {
    rsx! {
        div { class: "opt",
            div { class: "about",
                b { {name} }
                {about}
            }
            div { class: "row", {actions} }
            if let Some(fold) = fold {
                div { class: "fold", {fold} }
            }
        }
    }
}

/// The green word after a name, such as Connected.
pub fn all_good(text: &str) -> Element {
    rsx! {
        span { class: "state",
            svg { width: "16", height: "16", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2.2", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true",
                path { d: "M4.500 12.500l5 5 10-11" }
            }
            "{text}"
        }
    }
}

/// A button that opens and closes the rest of its row.
#[component]
pub fn Opener(text: &'static str, open: Signal<bool>) -> Element {
    rsx! {
        button { class: "btn", "aria-expanded": if open() { "true" } else { "false" }, onclick: move |_| open.toggle(),
            "{text}"
            svg { width: "16", height: "16", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2.2", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true",
                path { d: "m6 9.500 6 6 6-6" }
            }
        }
    }
}

/// On its own and never redrawn, because a redraw while typing puts the old
/// text back.
#[component]
pub fn KeyField(name: &'static str, value: Signal<String>, #[props(default)] secret: bool, #[props(default)] hint: &'static str) -> Element {
    rsx! {
        label { class: "f", "{name}"
            input {
                r#type: if secret { "password" } else { "text" },
                autocomplete: "off",
                spellcheck: "false",
                placeholder: "{hint}",
                initial_value: "{value.peek()}",
                oninput: move |e| value.set(e.value()),
            }
        }
    }
}

#[component]
fn Look() -> Element {
    let state = use_context::<AppState>();
    let _ = (state.revision)();
    let config = state.config.read().clone();
    // The sample shelf: your 7s, or else the best score that has games.
    let ranked = state.check(state.db().ranked()).unwrap_or_default();
    let sample_score = if ranked.iter().any(|g| g.rating == Some(7)) { Some(7) } else { ranked.first().and_then(|g| g.rating) };
    let sample: Vec<Game> = ranked.into_iter().filter(|g| g.rating == sample_score).collect();
    let sample_hours: f64 = sample.iter().filter_map(|g| SpineHours::Mine.of(g)).sum();
    let mut sample_info = count_text(sample.len());
    if sample_hours > 0.0 && !config.hide_hours {
        sample_info = format!("{sample_info}, {}", total_hours_text(sample_hours));
    }
    let sample_color = sample.first().map(color_of).unwrap_or_default();
    rsx! {
        if let Some(score) = sample_score {
            div { class: "sample", "aria-hidden": "true",
                // Boxes that don't fit wrap out of sight.
                div { class: "line",
                    for game in sample {
                        GameBox {
                            key: "{game.id}",
                            hours: if config.hide_hours { None } else { SpineHours::Mine.of(&game) },
                            game,
                            height: 114.0,
                            spot: Spot { index: 0, front: true, flip: false },
                            kind: SpineHours::Mine,
                            margin: 12.0,
                            drag: false,
                            sample: true,
                        }
                    }
                }
                div {
                    class: "slab",
                    style: "background: linear-gradient({sample_color}38, {sample_color}14), #ffffff17; --lip: #ffffff80",
                    b { style: score_style(config.rating_display), {score_label(score, config.rating_display)} }
                    span { "{sample_info}" }
                }
            }
        }
        div { class: "opts",
            div { class: "opt",
                div { class: "about",
                    b { "Ratings" }
                    span { class: "soft", "Saved as 1 to 10 whichever you pick." }
                }
                div { class: "row", role: "group", "aria-label": "Show ratings as",
                    for (choice, name) in [(RatingDisplay::OutOfTen, "1 to 10"), (RatingDisplay::Stars, "Stars"), (RatingDisplay::Ranks, "Ranks")] {
                        button {
                            key: "{name}",
                            class: if config.rating_display == choice { "btn on" } else { "btn" },
                            "aria-pressed": if config.rating_display == choice { "true" } else { "false" },
                            onclick: move |_| state.change_config(|c| c.rating_display = choice),
                            "{name}"
                        }
                    }
                }
                if config.rating_display == RatingDisplay::Ranks {
                    ol { class: "ranks",
                        for score in 1..=10 {
                            li { key: "{score}",
                                super::Rank { score, big: false }
                                b { "{crate::ranks::name(score)}" }
                                span { "{score}" }
                            }
                        }
                    }
                }
            }
            Switch {
                name: "Hours",
                about: "On the spines, and added up on the shelf edges.",
                on: !config.hide_hours,
                onclick: move |_| state.change_config(|c| c.hide_hours = !c.hide_hours),
            }
            Switch {
                name: "Animations",
                about: "Boxes fly off the shelf, lift and tilt.",
                on: !config.no_animations,
                onclick: move |_| state.change_config(|c| c.no_animations = !c.no_animations),
            }
        }
    }
}

#[component]
fn Games(own_keys: Signal<bool>, steam: Signal<bool>) -> Element {
    let mut state = use_context::<AppState>();
    let _ = (state.revision)();
    let all = state.check(state.db().all()).unwrap_or_default();
    // (color, name, how many games are on it, used to own)
    let tags: Vec<(&str, String, String, bool)> = state
        .platforms()
        .list
        .iter()
        .map(|t| {
            let p = &t.platform;
            let games = all.iter().filter(|g| g.owned_on.contains(&p.igdb_id)).count();
            let note = if p.used_to_own { "used to own".to_string() } else { count_text(games) };
            (crate::platforms::badge_color(p), everyday_name(p), note, p.used_to_own)
        })
        .collect();
    rsx! {
        div { class: "opts",
            {row(
                rsx! { "Platforms" },
                rsx! {
                    if tags.is_empty() {
                        span { class: "soft", "None picked yet. Search and adding only offer the ones you pick." }
                    } else {
                        ul { class: "tags",
                            for (color, name, note, used) in tags {
                                li { key: "{name}", class: if used { "used" }, style: "--c: {color}", "{name} " span { "{note}" } }
                            }
                        }
                    }
                },
                rsx! {
                    button { class: "btn", onclick: move |_| state.modal.set(Some(Modal::Platforms)), {super::icon_pencil()} "Change" }
                },
                None,
            )}
            GameSearch { open: own_keys }
            super::steam::SteamRow { open: steam }
            {row(
                rsx! { "Backloggd" },
                rsx! {
                    span { class: "soft",
                        "Brings in the games you rated there. Ratings already here stay."
                    }
                },
                rsx! {
                    button { class: "btn", onclick: move |_| state.modal.set(Some(Modal::Backloggd)), "Import ratings" }
                },
                None,
            )}
        }
    }
}

/// Game search works by itself. Keys of one's own are kept out of the way.
#[component]
fn GameSearch(open: Signal<bool>) -> Element {
    let state = use_context::<AppState>();
    let mut client_id = use_signal(|| state.config.peek().igdb_client_id.clone());
    let mut client_secret = use_signal(|| state.config.peek().igdb_client_secret.clone());
    let mut testing = use_signal(|| false);
    // What the last test said, or None before one.
    let mut tested = use_signal(|| None::<Result<(), String>>);
    let mut show_help = use_signal(|| false);
    // Counts up to empty the fields, which otherwise keep what was typed.
    let mut cleared = use_signal(|| 0);
    let has_keys = state.config.read().has_igdb_credentials();
    let missing = client_id.read().trim().is_empty() || client_secret.read().trim().is_empty();

    let test = move |_| {
        if testing() {
            return;
        }
        let creds = igdb::Credentials { client_id: client_id().trim().to_string(), client_secret: client_secret().trim().to_string() };
        testing.set(true);
        tested.set(None);
        spawn(async move {
            // Asking for the platforms proves the keys work. Only then are
            // they saved, so a typo can't take search away.
            let result = igdb::all_platforms(&creds).await.map_err(String::from).and_then(|list| state.db().cache_catalog_platforms(&list));
            if result.is_ok() {
                state.change_config(|c| {
                    c.igdb_client_id = creds.client_id;
                    c.igdb_client_secret = creds.client_secret;
                });
            }
            tested.set(Some(result));
            testing.set(false);
        });
    };
    let remove = move |_| {
        state.change_config(|c| {
            c.igdb_client_id.clear();
            c.igdb_client_secret.clear();
        });
        client_id.set(String::new());
        client_secret.set(String::new());
        cleared += 1;
        tested.set(None);
        open.set(false);
        state.notify("Your keys are gone from this computer");
    };

    let trouble = igdb::trouble().filter(|_| !has_keys);
    let about = match &trouble {
        Some(igdb::Error::Limit(_)) => "It has reached its limit for today. Your shelves still work, and your own keys would bring it back now.",
        Some(_) => "The app’s search server is down. Your shelves still work, and your own keys would bring it back now.",
        None if has_keys => "Goes straight to IGDB with your own keys.",
        None => "Finds games and covers on IGDB. Nothing to set up.",
    };
    row(
        rsx! {
            "Game search"
            match trouble {
                Some(igdb::Error::Limit(until)) => rsx! { span { class: "state off", "Back at {igdb::clock(until)}" } },
                Some(_) => rsx! { span { class: "state off", "Not answering" } },
                None => all_good(if has_keys { "Using your keys" } else { "Ready" }),
            }
        },
        rsx! { span { class: "soft", "{about}" } },
        {
            let text = if has_keys { "Your keys" } else { "Use your own keys" };
            rsx! { Opener { text, open } }
        },
        open().then(|| rsx! {
            p { class: "soft lead", "Optional. With your own free Twitch keys, the app goes straight to IGDB and never uses our search server. Your keys stay on this computer." }
            for n in [cleared()] {
                div { key: "{n}", class: "keys",
                    KeyField { name: "Client ID", value: client_id }
                    KeyField { name: "Client secret", value: client_secret, secret: true }
                }
            }
            div { class: "row",
                button { class: "btn", disabled: missing || testing(), onclick: test, if testing() { "Testing…" } else { "Save and test" } }
                if has_keys {
                    button { class: "btn plain", disabled: testing(), onclick: remove, "Remove keys" }
                } else {
                    button { class: "btn plain", "aria-expanded": if show_help() { "true" } else { "false" }, onclick: move |_| show_help.toggle(), "How to get keys" }
                }
                match tested() {
                    Some(Ok(())) => rsx! { span { role: "status", class: "good", "Your keys work" } },
                    Some(Err(problem)) => rsx! { span { role: "status", class: "bad-text", "{problem} Nothing was saved." } },
                    None => rsx! {},
                }
            }
            if show_help() && !has_keys {
                super::guide::TwitchSteps {}
            }
        }),
    )
}

#[component]
fn Data() -> Element {
    let state = use_context::<AppState>();
    let _ = (state.revision)();
    let config = state.config.read().clone();
    let all = state.check(state.db().all()).unwrap_or_default();
    let rated = all.iter().filter(|g| g.rating.is_some()).count();
    let last = match latest_backup(&config) {
        Some(when) => format!("Last one {when}. Each is a dated copy."),
        None => "None yet. Each is a dated copy.".to_string(),
    };

    // Picks a new folder and moves your data there: database, backups,
    // exports and covers. Copies are checked before anything old is removed.
    // A folder that already has a database is opened as-is; nothing is
    // overwritten or deleted then.
    let choose_folder = move |_| {
        spawn(async move {
            let Some(handle) = rfd::AsyncFileDialog::new().set_title("Choose where to keep your game data").pick_folder().await else {
                return;
            };
            let folder = handle.path().to_path_buf();
            let old_folder = state.config.read().data_folder();
            let new_db = folder.join(DB_FILE_NAME);

            if new_db.exists() {
                state.db().release();
                state.change_config(|c| c.data_folder = Some(folder.clone()));
                state.check(state.db().init());
                state.notify(format!(
                    "That folder already had a database, so the app is using it now. Nothing was moved; your previous data is still in {}",
                    old_folder.display()
                ));
                state.refresh();
                state.fill_colors();
                state.check_steam(false);
                return;
            }

            let Some(copied) = state.check(crate::relocate::copy_to(&old_folder, &folder)) else { return };
            state.change_config(|c| c.data_folder = Some(folder.clone()));
            if state.config.read().data_folder() != folder {
                return; // config couldn't be saved; the old files stay and the error is showing
            }
            state.check(state.db().init());
            let failed = crate::relocate::remove_old(&old_folder, &copied);
            let mut message = format!("Moved your data to {}", folder.display());
            if failed + copied.kept.len() > 0 {
                message.push_str(&format!(
                    ". {} file(s) were left in {} (a same-named file was already in the new folder, or it couldn't be removed)",
                    failed + copied.kept.len(),
                    old_folder.display()
                ));
            }
            state.notify(message);
            state.refresh();
            state.fill_colors();
            state.check_steam(false);
        });
    };

    let run = move |task: fn(&Db, &std::path::Path) -> Result<std::path::PathBuf, String>, what: &str| {
        let folder = state.config.read().data_folder();
        if let Some(path) = state.check(task(&state.db(), &folder)) {
            state.notify(format!("{what} saved to {}", path.display()));
            state.refresh();
        }
    };

    let restore = move |_| {
        spawn(async move {
            if let Some(safety) = restore_backup(state).await {
                state.notify(format!("Restored. Your previous data was saved as {}", safety.display()));
            }
        });
    };

    rsx! {
        div { class: "opts",
            {row(
                rsx! { "Backups" },
                rsx! { span { class: "soft", "{last}" } },
                rsx! {
                    button { class: "btn", onclick: move |_| run(export::backup, "Backup"), "Back up now" }
                    button { class: "btn", onclick: restore, "Restore" }
                    button { class: "btn", onclick: move |_| open_folder(&state.config.read().backups_folder()), "Open folder" }
                },
                None,
            )}
            {row(
                rsx! { "Where it’s kept" },
                rsx! {
                    span { class: "soft",
                        span { class: "path-line", "{config.db_path().display()}" }
                        br {}
                        "{count_text(all.len())}, {rated} rated, in one file on this computer."
                    }
                },
                rsx! { button { class: "btn", onclick: choose_folder, "Move" } },
                None,
            )}
            {row(
                rsx! { "Export" },
                rsx! { span { class: "soft", "A copy to open in other apps." } },
                rsx! {
                    button { class: "btn", onclick: move |_| run(export::export_csv, "CSV export"), "CSV" }
                    button { class: "btn", onclick: move |_| run(export::export_json, "JSON export"), "JSON" }
                },
                None,
            )}
        }
    }
}

#[component]
fn Help() -> Element {
    let mut state = use_context::<AppState>();
    rsx! {
        div { class: "opts",
            {row(
                rsx! { "Version {crate::update::VERSION}" },
                rsx! { span { class: "soft", "The app looks for a newer one each time it opens." } },
                rsx! { button { class: "btn", onclick: move |_| state.modal.set(Some(Modal::News(false))), "What’s new" } },
                None,
            )}
            Switch {
                name: "Get test versions",
                about: "Offers new versions early, while they’re still being tried out.",
                on: state.config.read().test_versions,
                onclick: move |_| state.toggle_test_versions(),
            }
            {row(
                rsx! { "Something not working?" },
                rsx! { span { class: "soft", "Opens GitHub in your browser, where you need a free account. Your games and keys are never included." } },
                rsx! { button { class: "btn", onclick: move |_| state.report(None), "Report an issue" } },
                None,
            )}
        }
    }
}

/// Asks for a backup and restores it. Returns where the previous data went, or
/// None when nothing was picked or it failed.
pub async fn restore_backup(state: AppState) -> Option<std::path::PathBuf> {
    let backups = state.config.peek().backups_folder();
    let file = rfd::AsyncFileDialog::new()
        .set_title("Pick a backup to restore")
        .set_directory(&backups)
        .add_filter("Game Tracker backup", &["sqlite"])
        .pick_file()
        .await?;
    let safety = backups.join(format!("before-restore-{}.sqlite", chrono::Local::now().format("%Y-%m-%d_%H%M%S")));
    let _ = std::fs::create_dir_all(&backups);
    state.check(state.db().restore_from(file.path(), &safety))?;
    state.refresh();
    state.fill_colors();
    state.check_steam(false);
    Some(safety)
}

/// An on and off option. The whole row can be pressed.
#[component]
fn Switch(name: &'static str, about: &'static str, on: bool, onclick: EventHandler<MouseEvent>) -> Element {
    rsx! {
        button {
            class: "opt",
            role: "switch",
            "aria-checked": if on { "true" } else { "false" },
            onclick: move |e| onclick.call(e),
            span {
                b { "{name}" }
                span { class: "soft", "{about}" }
            }
            span { class: if on { "track on" } else { "track" }, "aria-hidden": "true", span { class: "knob" } }
        }
    }
}

/// "today 9:02 AM" style description of the newest backup file, if any.
fn latest_backup(config: &Config) -> Option<String> {
    let newest = std::fs::read_dir(config.backups_folder())
        .ok()?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.metadata().ok()?.modified().ok())
        .max()?;
    let when: chrono::DateTime<chrono::Local> = newest.into();
    let day = if when.date_naive() == chrono::Local::now().date_naive() {
        "today".to_string()
    } else {
        when.format("%b %-d").to_string()
    };
    Some(format!("{day} at {}", when.format("%-I:%M %p")))
}

fn open_folder(path: &std::path::Path) {
    let _ = std::fs::create_dir_all(path);
    let program = if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(program).arg(path).spawn();
}
