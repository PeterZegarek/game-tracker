//! The user interface. Shared state lives in `AppState`, which every
//! component can read with `use_context::<AppState>()`.

mod add_game;
mod backlog;
mod game_detail;
mod library;
mod ranking;
mod settings;
mod sortable;

use dioxus::prelude::*;

use crate::config::{Config, RatingDisplay};
use crate::db::{Db, Status};
use crate::export;

/// Plain CSS, compiled into the app so `cargo run` works without extra tooling.
const CSS: &str = include_str!("../../assets/main.css");

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum View {
    Status(Status),
    Ranking,
    AddGame,
    Settings,
}

/// State shared by the whole app. Signals are cheap handles, so this is `Copy`.
#[derive(Clone, Copy)]
pub struct AppState {
    pub config: Signal<Config>,
    pub view: Signal<View>,
    /// The game open in the side panel.
    pub selected: Signal<Option<i64>>,
    /// Bumped after every write so lists reload from the database.
    pub revision: Signal<u64>,
    pub toast: Signal<Option<Toast>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    pub text: String,
    pub is_error: bool,
}

impl AppState {
    pub fn db(&self) -> Db {
        Db::new(self.config.read().db_path())
    }

    /// Call after changing data so every list re-reads the database.
    pub fn refresh(mut self) {
        *self.revision.write() += 1;
    }

    pub fn notify(mut self, text: impl Into<String>) {
        self.toast.set(Some(Toast {
            text: text.into(),
            is_error: false,
        }));
    }

    pub fn error(mut self, text: impl Into<String>) {
        self.toast.set(Some(Toast {
            text: text.into(),
            is_error: true,
        }));
    }

    /// Shows an error toast if `result` failed, and returns the value otherwise.
    pub fn check<T>(self, result: Result<T, String>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(message) => {
                self.error(message);
                None
            }
        }
    }

    pub fn rating_display(&self) -> RatingDisplay {
        self.config.read().rating_display
    }
}

#[component]
pub fn App() -> Element {
    let config = use_signal(Config::load);
    let state = use_context_provider(|| AppState {
        config,
        view: Signal::new(View::Status(Status::Playing)),
        selected: Signal::new(None),
        revision: Signal::new(0),
        toast: Signal::new(None),
    });

    // Create the database (or upgrade its schema) once at startup.
    use_hook(move || {
        state.check(state.db().init());
    });

    let view = (state.view)();
    let selected = (state.selected)();

    rsx! {
        style { {CSS} }
        div { class: "app",
            Sidebar {}
            main { class: "content",
                match view {
                    View::Status(Status::Backlog) => rsx! { backlog::BacklogView {} },
                    View::Status(status) => rsx! { library::LibraryView { key: "{status}", status } },
                    View::Ranking => rsx! { ranking::RankingView {} },
                    View::AddGame => rsx! { add_game::AddGameView {} },
                    View::Settings => rsx! { settings::SettingsView {} },
                }
            }
            if let Some(id) = selected {
                game_detail::GameDetail { key: "{id}", id }
            }
            ToastView {}
        }
    }
}

#[component]
fn Sidebar() -> Element {
    let mut state = use_context::<AppState>();
    let current = (state.view)();

    let nav_item = move |view: View, label: &'static str| {
        let class = if current == view {
            "nav-item active"
        } else {
            "nav-item"
        };
        rsx! {
            button {
                class,
                onclick: move |_| {
                    state.view.set(view);
                    state.selected.set(None);
                },
                "{label}"
            }
        }
    };

    let backup = move |_| {
        let data_folder = state.config.read().data_folder();
        if let Some(path) = state.check(export::backup(&state.db(), &data_folder)) {
            state.notify(format!("Backup saved to {}", path.display()));
        }
    };

    rsx! {
        nav { class: "sidebar",
            div { class: "brand", "Game Tracker" }
            button {
                class: "add-button",
                onclick: move |_| {
                    state.view.set(View::AddGame);
                    state.selected.set(None);
                },
                "+ Add game"
            }
            div { class: "nav-group",
                for status in Status::ALL {
                    {nav_item(View::Status(status), status.label())}
                }
            }
            div { class: "nav-group",
                {nav_item(View::Ranking, "Rankings")}
                {nav_item(View::Settings, "Settings")}
            }
            div { class: "sidebar-footer",
                button { class: "backup-button", onclick: backup, "Back up now" }
            }
        }
    }
}

#[component]
fn ToastView() -> Element {
    let mut state = use_context::<AppState>();
    let Some(toast) = (state.toast)() else {
        return rsx! {};
    };
    let class = if toast.is_error {
        "toast error"
    } else {
        "toast"
    };
    rsx! {
        div { class, onclick: move |_| state.toast.set(None),
            span { "{toast.text}" }
            span { class: "toast-close", "×" }
        }
    }
}

// ---- Small display helpers shared by several views ----

/// 7 -> "7/10" or "★★★½" depending on the chosen display.
pub fn format_rating(rating: i64, display: RatingDisplay) -> String {
    match display {
        RatingDisplay::OutOfTen => format!("{rating}/10"),
        RatingDisplay::Stars => {
            let full = (rating / 2) as usize;
            let half = if rating % 2 == 1 { "½" } else { "" };
            format!("{}{half}", "★".repeat(full))
        }
    }
}

/// Seconds -> "12h" (rounded to the nearest half hour below 10h).
pub fn format_duration(seconds: i64) -> String {
    let hours = seconds as f64 / 3600.0;
    if hours < 10.0 {
        let rounded = (hours * 2.0).round() / 2.0;
        format!("{rounded}h")
    } else {
        format!("{}h", hours.round() as i64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratings_map_to_half_stars() {
        assert_eq!(format_rating(7, RatingDisplay::Stars), "★★★½");
        assert_eq!(format_rating(10, RatingDisplay::Stars), "★★★★★");
        assert_eq!(format_rating(1, RatingDisplay::Stars), "½");
        assert_eq!(format_rating(7, RatingDisplay::OutOfTen), "7/10");
    }

    #[test]
    fn durations_round_sensibly() {
        assert_eq!(format_duration(5400), "1.5h");
        assert_eq!(format_duration(3600 * 42 + 1000), "42h");
    }
}
