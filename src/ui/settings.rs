//! Data folder, backups, export, ratings display, platforms and IGDB keys.

use dioxus::prelude::*;

use super::cover::PlatformChip;
use super::{AppState, Modal};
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

    rsx! {
        section { class: "page-header", h1 { "Settings" } }
        div { class: "settings-grid",
            section { class: "card",
                h2 { "Your data" }
                p { class: "hint", "Everything lives in one file on this computer. Only catalog searches go online." }
                div { class: "inline",
                    code { class: "grow", "{config.db_path().display()}" }
                    button { onclick: choose_folder, "Change…" }
                }
                p { class: "hint", "{all.len()} games · {rated} rated" }
            }
            section { class: "card",
                h2 { "Backups" }
                p { class: "hint",
                    match last_backup {
                        Some(when) => format!("Last backup: {when}. Each one is a dated copy in the backups folder."),
                        None => "No backups yet. Each one is a dated copy in the backups folder.".to_string(),
                    }
                }
                div { class: "inline",
                    button { class: "primary", onclick: move |_| run(export::backup, "Backup"), "Back up now" }
                    button { onclick: move |_| open_folder(&state.config.read().backups_folder()), "Open backups folder" }
                    button { onclick: restore, "Restore a backup…" }
                }
            }
            section { class: "card",
                h2 { "Export" }
                p { class: "hint", "A spreadsheet-friendly CSV, or JSON with every field." }
                div { class: "inline",
                    button { onclick: move |_| run(export::export_csv, "CSV export"), "Export CSV" }
                    button { onclick: move |_| run(export::export_json, "JSON export"), "Export JSON" }
                }
            }
            section { class: "card",
                h2 { "Ratings" }
                p { class: "hint", "Stored as 1–10 either way. Stars show half the score: 7 is 3½ stars." }
                div { class: "inline", role: "group", "aria-label": "Rating display",
                    button {
                        class: if config.rating_display == RatingDisplay::OutOfTen { "primary" } else { "" },
                        onclick: move |_| save_config(&|c| c.rating_display = RatingDisplay::OutOfTen),
                        "1–10"
                    }
                    button {
                        class: if config.rating_display == RatingDisplay::Stars { "primary" } else { "" },
                        onclick: move |_| save_config(&|c| c.rating_display = RatingDisplay::Stars),
                        "★★★½ stars"
                    }
                }
            }
            section { class: "card wide",
                div { class: "inline spread",
                    h2 { "My platforms" }
                    button { class: "link", onclick: move |_| state.modal.set(Some(Modal::Platforms)), "Edit platforms" }
                }
                p { class: "hint", "Search and adding only offer these. Switch 2, PS5 and Xbox Series also count their older console's games." }
                div { class: "inline",
                    if platforms.list.is_empty() {
                        span { class: "hint", "None picked yet." }
                    }
                    for tag in platforms.list.clone() {
                        span { key: "{tag.platform.igdb_id}", class: if tag.platform.used_to_own { "platform-pill retired" } else { "platform-pill" },
                            PlatformChip { label: tag.platform.abbreviation.clone(), color: tag.color }
                            "{tag.platform.name}"
                            if tag.platform.used_to_own {
                                span { class: "hint", " · used to own" }
                            }
                        }
                    }
                }
            }
            section { class: "card wide",
                h2 { "Game catalog (IGDB)" }
                p { class: "hint",
                    "Used for search, covers, platforms and typical time to beat. Free: register an app at dev.twitch.tv/console/apps "
                    "(redirect URL https://localhost, which is never used; client type Confidential), then paste its Client ID and a new Client Secret. "
                    "They're stored only in this computer's app settings."
                }
                div { class: "two-col",
                    label { class: "field",
                        span { "Client ID" }
                        input { value: "{client_id}", oninput: move |e| client_id.set(e.value()) }
                    }
                    label { class: "field",
                        span { "Client secret" }
                        input { r#type: "password", value: "{client_secret}", oninput: move |e| client_secret.set(e.value()) }
                    }
                }
                div { class: "inline",
                    button { disabled: testing(), onclick: test_connection,
                        if testing() { "Testing…" } else { "Save and test connection" }
                    }
                    match connection() {
                        Some(Ok(count)) => rsx! { span { class: "ok", "Connected · {count} platforms loaded" } },
                        Some(Err(message)) => rsx! { span { class: "error-text", "{message}" } },
                        None => rsx! {},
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
