//! Data folder, backups, export, ratings display, platforms and IGDB keys.

use dioxus::prelude::*;

use super::cabinet::{color_of, count_text, score_label, total_hours_text};
use super::{AppState, Modal};
use crate::platforms::everyday_name;
use crate::config::{Config, DB_FILE_NAME, RatingDisplay};
use crate::db::Db;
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
                save_config(&|c| c.data_folder = Some(folder.clone()));
                state.check(state.db().init());
                state.notify(format!(
                    "That folder already had a database, so the app is using it now. Nothing was moved; your previous data is still in {}",
                    old_folder.display()
                ));
                state.refresh();
                state.fill_colors();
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
            let backups = state.config.read().backups_folder();
            let Some(file) = rfd::AsyncFileDialog::new()
                .set_title("Pick a backup to restore")
                .set_directory(&backups)
                .add_filter("Game Tracker backup", &["sqlite"])
                .pick_file()
                .await
            else {
                return;
            };
            let safety = backups.join(format!("before-restore-{}.sqlite", chrono::Local::now().format("%Y-%m-%d_%H%M%S")));
            let _ = std::fs::create_dir_all(&backups);
            if state.check(state.db().restore_from(file.path(), &safety)).is_some() {
                state.notify(format!("Restored. Your previous data was saved as {}", safety.display()));
                state.refresh();
                state.fill_colors();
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

    // A live sample of a shelf edge, with your own 7s.
    let sevens: Vec<&crate::db::Game> = all.iter().filter(|g| g.rating == Some(7)).collect();
    let sample_hours: f64 = sevens.iter().filter_map(|g| g.hours).sum();
    let mut sample_info = count_text(sevens.len());
    if sample_hours > 0.0 && !config.hide_hours {
        sample_info = format!("{sample_info}, {}", total_hours_text(sample_hours));
    }
    let sample_color = sevens.first().map(|g| color_of(g)).unwrap_or_else(|| crate::cover_color::NEUTRAL.to_string());
    let stars = config.rating_display == RatingDisplay::Stars;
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
                        h3 { "Ratings" }
                        p { class: "soft set-note", "Saved as 1 to 10 either way. Stars show half the score." }
                    }
                    div {
                        div { class: "row", role: "group", "aria-label": "Show ratings as",
                            button {
                                class: if !stars { "btn on" } else { "btn" },
                                "aria-pressed": if !stars { "true" } else { "false" },
                                onclick: move |_| save_config(&|c| c.rating_display = RatingDisplay::OutOfTen),
                                "1 to 10"
                            }
                            button {
                                class: if stars { "btn on" } else { "btn" },
                                "aria-pressed": if stars { "true" } else { "false" },
                                onclick: move |_| save_config(&|c| c.rating_display = RatingDisplay::Stars),
                                "Stars"
                            }
                        }
                        div {
                            class: "slab sample-edge",
                            style: "background: linear-gradient({sample_color}38, {sample_color}14), #ffffff17; --lip: #ffffff80",
                            b { style: if stars { "font-size: 32px; min-width: 132px" } else { "font-size: 32px; min-width: 46px" }, {score_label(7, config.rating_display)} }
                            span { "{sample_info}" }
                        }
                    }
                }
                section { class: "set",
                    div {
                        h3 { "Animations" }
                        p { class: "soft set-note", "Boxes fly off the shelf, lift and tilt. They also stay still when Windows is set to show fewer animations." }
                    }
                    div { class: "row",
                        button {
                            class: "btn",
                            "aria-pressed": if config.no_animations { "false" } else { "true" },
                            onclick: move |_| state.change_config(|c| c.no_animations = !c.no_animations),
                            span { class: if config.no_animations { "track" } else { "track on" }, "aria-hidden": "true", span { class: "knob" } }
                            "Animations"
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
                        p { class: "soft set-note", "Everything is one file on this computer. Only game searches go online." }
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
                            ol { class: "soft help",
                                li { "Sign in at dev.twitch.tv/console/apps and register an application (it's free)." }
                                li { "Use the redirect URL https://localhost, which is never used, and the client type Confidential." }
                                li { "Copy its Client ID, make a new Client Secret, and paste both here." }
                            }
                        }
                    }
                }
            }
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
