//! Data folder, IGDB credentials, rating display, backup and export.

use dioxus::prelude::*;

use super::AppState;
use crate::config::{DB_FILE_NAME, RatingDisplay};
use crate::db::Db;
use crate::export;

#[component]
pub fn SettingsView() -> Element {
    let mut state = use_context::<AppState>();
    let config = state.config.read().clone();
    let mut client_id = use_signal(|| config.igdb_client_id.clone());
    let mut client_secret = use_signal(|| config.igdb_client_secret.clone());
    let data_folder = config.data_folder();

    let mut save_config = move |change: &dyn Fn(&mut crate::config::Config)| {
        let mut updated = state.config.read().clone();
        change(&mut updated);
        if state.check(updated.save()).is_some() {
            state.config.set(updated);
        }
    };

    let save_credentials = move |_| {
        save_config(&|c| {
            c.igdb_client_id = client_id().trim().to_string();
            c.igdb_client_secret = client_secret().trim().to_string();
        });
        state.notify("IGDB credentials saved");
    };

    // Picks a new folder. If it has no database yet, the current one is copied there.
    let choose_folder = move |_| {
        spawn(async move {
            let Some(handle) = rfd::AsyncFileDialog::new()
                .set_title("Choose where to keep your game data")
                .pick_folder()
                .await
            else {
                return;
            };
            let folder = handle.path().to_path_buf();
            let old_db = state.config.read().db_path();
            let new_db = folder.join(DB_FILE_NAME);
            if !new_db.exists()
                && old_db.exists()
                && state.check(Db::new(&old_db).backup_to(&new_db)).is_none()
            {
                return;
            }
            save_config(&|c| c.data_folder = Some(folder.clone()));
            state.check(state.db().init());
            state.notify(format!("Now using {}", new_db.display()));
            state.refresh();
        });
    };

    let run = move |task: fn(&Db, &std::path::Path) -> Result<std::path::PathBuf, String>,
                    what: &str| {
        let folder = state.config.read().data_folder();
        if let Some(path) = state.check(task(&state.db(), &folder)) {
            state.notify(format!("{what} saved to {}", path.display()));
        }
    };

    rsx! {
        header { class: "view-header", h1 { "Settings" } }

        section { class: "settings-section",
            h2 { "Data folder" }
            p { class: "hint", "Your database, backups and exports live here." }
            div { class: "inline",
                code { "{data_folder.display()}" }
                button { onclick: choose_folder, "Change…" }
            }
        }

        section { class: "settings-section",
            h2 { "Backup and export" }
            div { class: "inline",
                button { onclick: move |_| run(export::backup, "Backup"), "Back up now" }
                button { onclick: move |_| run(export::export_csv, "CSV export"), "Export CSV" }
                button { onclick: move |_| run(export::export_json, "JSON export"), "Export JSON" }
            }
        }

        section { class: "settings-section",
            h2 { "Rating display" }
            p { class: "hint", "Ratings are always stored as 1–10. This only changes how they look." }
            div { class: "inline",
                for (mode, label) in [(RatingDisplay::OutOfTen, "1–10"), (RatingDisplay::Stars, "½–5 stars")] {
                    label {
                        input {
                            r#type: "radio",
                            name: "rating-display",
                            checked: config.rating_display == mode,
                            onchange: move |_| save_config(&|c| c.rating_display = mode),
                        }
                        " {label}"
                    }
                }
            }
        }

        section { class: "settings-section",
            h2 { "IGDB catalog" }
            p { class: "hint",
                "Free for personal use. Create an application at dev.twitch.tv/console/apps "
                "(OAuth redirect: http://localhost, category: Application Integration), "
                "then paste its Client ID and a new Client Secret here. They're stored only on this computer."
            }
            div { class: "field",
                label { "Client ID" }
                input { r#type: "text", value: "{client_id}", oninput: move |e| client_id.set(e.value()) }
            }
            div { class: "field",
                label { "Client secret" }
                input { r#type: "password", value: "{client_secret}", oninput: move |e| client_secret.set(e.value()) }
            }
            button { class: "primary", onclick: save_credentials, "Save credentials" }
        }
    }
}
