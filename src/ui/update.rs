//! The Update button and the page shown while an update runs.

use dioxus::dioxus_core::spawn_forever;
use dioxus::prelude::*;

use super::{AppState, Modal};
use crate::export;
use crate::update::{self, RELEASES};

impl AppState {
    /// Looks for a newer version, and says how the last update went.
    pub fn check_update(self) {
        if let Some(went) = update::just_updated() {
            spawn(async move {
                // Once the window is up, or it could be over before it's seen.
                tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                match went {
                    // What's new says it.
                    Ok(_) if *self.modal.peek() == Some(Modal::News(true)) => {}
                    Ok(text) => self.notify(text),
                    Err(text) => self.error(text),
                }
            });
        }
        spawn(async move {
            let _ = tokio::task::spawn_blocking(update::clean_up).await;
            self.find_update().await;
        });
    }

    async fn find_update(mut self) {
        let tests = self.config.peek().test_versions;
        let found = update::check(tests).await;
        // Unless the switch was pressed meanwhile, which looks again.
        if self.config.peek().test_versions == tests {
            self.update.set(found);
        }
    }

    /// Flips "Get test versions" and looks again right away. A test version
    /// that was on offer goes away when it's turned off.
    pub fn toggle_test_versions(mut self) {
        self.change_config(|c| c.test_versions = !c.test_versions);
        self.update.set(None);
        spawn_forever(async move { self.find_update().await });
    }
}

/// Only there when a newer version is.
#[component]
pub fn UpdateButton() -> Element {
    let mut state = use_context::<AppState>();
    let Some(release) = (state.update)() else {
        return rsx! {};
    };
    rsx! {
        button {
            class: "btn pri",
            title: "Backs up your games, then installs {release.version} and reopens",
            onclick: move |_| state.modal.set(Some(Modal::Update)),
            span { "Update" span { class: "upd-to", " to {release.version}" } }
        }
    }
}

#[derive(Clone, PartialEq)]
enum Step {
    Downloading(u64),
    Installing,
    Failed(String),
}

/// Starts as soon as it opens. Closing it stops the download.
#[component]
pub fn UpdatePage() -> Element {
    let mut state = use_context::<AppState>();
    let mut step = use_signal(|| Step::Downloading(0));
    let release = use_hook(|| state.update.peek().clone());

    let wanted = release.clone();
    let run = move || {
        let wanted = wanted.clone();
        spawn(async move {
            let Some(release) = wanted else { return };
            step.set(Step::Downloading(0));
            let installer = match update::download(&release, |percent| step.set(Step::Downloading(percent))).await {
                Ok(path) => path,
                Err(e) => return step.set(Step::Failed(e)),
            };
            step.set(Step::Installing);
            let db = state.db();
            let folder = state.config.peek().data_folder();
            let started = tokio::task::spawn_blocking(move || {
                export::backup(&db, &folder).map_err(|e| format!("Couldn't back up your games first: {e}"))?;
                // Everything is in the one file before the app closes.
                db.release();
                update::install(&installer).inspect_err(|_| {
                    let _ = db.init();
                })
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
            match started {
                Ok(()) => dioxus::desktop::window().close(),
                Err(e) => step.set(Step::Failed(e)),
            }
        });
    };
    let first = run.clone();
    use_hook(first);

    let version = release.map(|r| r.version).unwrap_or_default();
    let mut close = move || {
        if step() != Step::Installing {
            state.modal.set(None);
        }
    };

    rsx! {
        div {
            class: "ov",
            tabindex: "-1",
            role: "dialog",
            "aria-modal": "true",
            "aria-label": "Updating to {version}",
            onmounted: move |e| async move {
                let _ = e.set_focus(true).await;
            },
            onkeydown: move |e: KeyboardEvent| {
                if e.key() == Key::Escape {
                    close();
                }
            },
            div { class: "ov-bg", style: "background: #0f0e11ec" }
            div { class: "upd",
                match step() {
                    Step::Downloading(percent) => rsx! {
                        h2 { "Updating to {version}" }
                        div { class: "upd-bar", role: "progressbar", "aria-valuenow": "{percent}", "aria-valuemin": "0", "aria-valuemax": "100", "aria-label": "Download",
                            i { style: "width: {percent}%" }
                        }
                        p { class: "soft", "Downloading, {percent}%. Your games are backed up before it installs, and the app reopens by itself." }
                        button { class: "btn", onclick: move |_| close(), "Cancel" }
                    },
                    Step::Installing => rsx! {
                        h2 { "Updating to {version}" }
                        div { class: "upd-bar", i { style: "width: 100%" } }
                        p { class: "soft", "Backing up and installing. The app closes and reopens in a moment." }
                    },
                    Step::Failed(why) => rsx! {
                        h2 { "The update didn't work" }
                        p { class: "soft", "{why} You can keep using this version." }
                        div { class: "row",
                            button { class: "btn pri", onclick: move |_| run(), "Try again" }
                            button { class: "btn", onclick: move |_| super::open_in_browser(RELEASES), "Download it myself" }
                            button { class: "btn plain", onclick: move |_| close(), "Not now" }
                        }
                    },
                }
            }
        }
    }
}
