//! Visual options, data folder, backups, export, platforms and IGDB keys.

use dioxus::prelude::*;

use super::cabinet::{GameBox, SpineHours, color_of, count_text, score_label, score_style, total_hours_text};
use super::{AppState, Modal};
use crate::platforms::everyday_name;
use crate::config::{Config, DB_FILE_NAME, RatingDisplay};
use crate::db::{Db, Game};
use crate::shelf::Spot;
use crate::{export, igdb};

#[component]
pub fn SettingsView() -> Element {
    let mut state = use_context::<AppState>();
    let config = state.config.read().clone();
    let mut client_id = use_signal(|| config.igdb_client_id.clone());
    let mut client_secret = use_signal(|| config.igdb_client_secret.clone());
    let mut testing = use_signal(|| false);
    let mut connection = use_signal(|| None::<Result<usize, String>>);
    let _ = (state.revision)();
    let db = state.db();
    let platforms = state.platforms();
    let all = state.check(db.all()).unwrap_or_default();
    let rated = all.iter().filter(|g| g.rating.is_some()).count();
    let last_backup = latest_backup(&config);

    let mut save_config = move |change: &dyn Fn(&mut Config)| {
        let mut updated = state.config.read().clone();
        change(&mut updated);
        if state.check(updated.save()).is_some() {
            state.config.set(updated);
        }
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
                save_config(&|c| c.data_folder = Some(folder.clone()));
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
            save_config(&|c| c.data_folder = Some(folder.clone()));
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

    let test_connection = move |_| {
        save_config(&|c| {
            c.igdb_client_id = client_id().trim().to_string();
            c.igdb_client_secret = client_secret().trim().to_string();
        });
        let creds = state.credentials();
        testing.set(true);
        spawn(async move {
            // A successful platform fetch proves the keys work, and refreshes
            // the platform list used by "add another platform".
            let result = igdb::all_platforms(&creds).await.and_then(|list| {
                state.db().cache_catalog_platforms(&list)?;
                Ok(list.len())
            });
            connection.set(Some(result));
            testing.set(false);
        });
    };

    // The sample shelf: your 7s, or else the best score that has games.
    let ranked = state.check(db.ranked()).unwrap_or_default();
    let sample_score = if ranked.iter().any(|g| g.rating == Some(7)) { Some(7) } else { ranked.first().and_then(|g| g.rating) };
    let sample: Vec<Game> = ranked.into_iter().filter(|g| g.rating == sample_score).collect();
    let sample_hours: f64 = sample.iter().filter_map(|g| SpineHours::Mine.of(g)).sum();
    let mut sample_info = count_text(sample.len());
    if sample_hours > 0.0 && !config.hide_hours {
        sample_info = format!("{sample_info}, {}", total_hours_text(sample_hours));
    }
    let sample_color = sample.first().map(color_of).unwrap_or_default();
    let last = match last_backup {
        Some(when) => format!("Last backup: {when}. Each one is a dated copy."),
        None => "No backups yet. Each one is a dated copy.".to_string(),
    };
    let mut show_help = use_signal(|| false);
    // (color, name, how many games are on it, used to own)
    let badges: Vec<(&str, String, String, bool)> = platforms
        .list
        .iter()
        .map(|t| {
            let p = &t.platform;
            let games = all.iter().filter(|g| g.owned_on.contains(&p.igdb_id)).count();
            let note = if p.used_to_own { "Used to own".to_string() } else { count_text(games) };
            (crate::platforms::badge_color(p), everyday_name(p), note, p.used_to_own)
        })
        .collect();

    rsx! {
        div { class: "settings",
            h1 { class: "settings-title", "Settings" }
            div { class: "cab settings-cab",
                section { class: "set",
                    div {
                        h3 { "Visual options" }
                        p { class: "soft set-note", "How your shelves look and move." }
                    }
                    div {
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
                                span {
                                    b { "Ratings" }
                                    span { class: "soft", "Saved as 1 to 10 whichever you pick." }
                                }
                                div { class: "row", role: "group", "aria-label": "Show ratings as",
                                    for (choice, name) in [(RatingDisplay::OutOfTen, "1 to 10"), (RatingDisplay::Stars, "Stars"), (RatingDisplay::Ranks, "Ranks")] {
                                        button {
                                            key: "{name}",
                                            class: if config.rating_display == choice { "btn on" } else { "btn" },
                                            "aria-pressed": if config.rating_display == choice { "true" } else { "false" },
                                            onclick: move |_| save_config(&|c| c.rating_display = choice),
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
                                about: "Boxes fly off the shelf, lift and tilt. They also stay still when Windows is set to show fewer animations.",
                                on: !config.no_animations,
                                onclick: move |_| state.change_config(|c| c.no_animations = !c.no_animations),
                            }
                        }
                    }
                }
                section { class: "set",
                    div {
                        h3 { "My platforms" }
                        p { class: "soft set-note", "Search and adding only offer these. Switch 2 also counts Switch games." }
                    }
                    div {
                        if badges.is_empty() {
                            p { class: "soft", style: "margin-bottom: 18px", "None picked yet" }
                        } else {
                            ul { class: "plats",
                                for (color, name, note, used) in badges {
                                    li { key: "{name}", class: if used { "plat used" } else { "plat" }, style: "--c: {color}",
                                        b { "{name}" }
                                        span { "{note}" }
                                    }
                                }
                            }
                        }
                        button { class: "btn", onclick: move |_| state.modal.set(Some(Modal::Platforms)),
                            {super::icon_pencil()}
                            "Change platforms"
                        }
                    }
                }
                section { class: "set",
                    div {
                        h3 { "Backups" }
                        p { class: "soft set-note", "{last}" }
                    }
                    div { class: "row",
                        button { class: "btn pri", onclick: move |_| run(export::backup, "Backup"), "Back up now" }
                        button { class: "btn", onclick: move |_| open_folder(&state.config.read().backups_folder()), "Open backups folder" }
                        button { class: "btn", onclick: restore, "Restore a backup" }
                    }
                }
                section { class: "set",
                    div {
                        h3 { "Your data" }
                        p { class: "soft set-note", "Everything is one file on this computer. Only game searches and Steam hours go online." }
                    }
                    div {
                        code { class: "path", "{config.db_path().display()}" }
                        p { class: "soft", style: "margin-bottom: 12px", "{all.len()} games, {rated} rated" }
                        div { class: "row",
                            button { class: "btn", onclick: choose_folder, "Move to another folder" }
                            button { class: "btn", onclick: move |_| run(export::export_csv, "CSV export"), "Export CSV" }
                            button { class: "btn", onclick: move |_| run(export::export_json, "JSON export"), "Export JSON" }
                        }
                    }
                }
                section { class: "set",
                    div {
                        h3 { "Updates" }
                        p { class: "soft set-note", "You have {crate::update::VERSION}. The app looks for a newer version each time it opens." }
                    }
                    div {
                        div { class: "opts",
                            Switch {
                                name: "Get test versions",
                                about: "Offers new versions early, while they're still being tried out.",
                                on: config.test_versions,
                                onclick: move |_| state.toggle_test_versions(),
                            }
                        }
                    }
                }
                section { class: "set",
                    div {
                        h3 { "Game search (IGDB)" }
                        p { class: "soft set-note", "Finds games, covers and typical play times. The keys stay on this computer." }
                    }
                    div {
                        div { class: "keys",
                            label { class: "f", "Client ID"
                                input { value: "{client_id}", oninput: move |e| client_id.set(e.value()) }
                            }
                            label { class: "f", "Client secret"
                                input { r#type: "password", value: "{client_secret}", oninput: move |e| client_secret.set(e.value()) }
                            }
                        }
                        div { class: "row", style: "margin-top: 14px",
                            button { class: "btn", disabled: testing(), onclick: test_connection,
                                if testing() { "Testing…" } else { "Save and test" }
                            }
                            button { class: "btn plain", "aria-expanded": "{show_help()}", onclick: move |_| show_help.toggle(), "How to get keys" }
                            match connection() {
                                Some(Ok(count)) => rsx! { span { role: "status", class: "good", "Connected, {count} platforms loaded" } },
                                Some(Err(message)) => rsx! { span { role: "status", class: "bad-text", "{message}" } },
                                None => rsx! {},
                            }
                        }
                        if show_help() {
                            super::guide::TwitchSteps { guide: false }
                        }
                    }
                }
                super::steam::SteamSection {}
                super::backloggd::BackloggdSection {}
                section { class: "set",
                    div {
                        h3 { "Something not working?" }
                        p { class: "soft set-note", "Report a problem or suggest something. This opens GitHub in your browser, where you need a free account." }
                    }
                    div {
                        div { class: "row",
                            button { class: "btn", onclick: move |_| state.report(None), "Report an issue" }
                        }
                        p { class: "soft steam-line", "Fills in your app and Windows version. Your games and keys are never included, and nothing is sent until you submit it." }
                    }
                }
            }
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
    Some(format!("{day} {}", when.format("%-I:%M %p")))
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
