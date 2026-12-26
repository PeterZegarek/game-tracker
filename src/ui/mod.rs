//! The user interface. Shared state lives in `AppState`, which every
//! component reads with `use_context::<AppState>()`.

mod add;
mod backloggd;
mod cabinet;
mod detail;
mod finish;
mod guide;
mod home;
mod import;
mod lists;
mod picker;
mod settings;
mod share;
mod steam;
mod update;

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use dioxus::prelude::*;

use crate::config::{Config, RatingDisplay};
use crate::db::{Db, Deleted, MyPlatform};
use crate::export;
use crate::platforms;

/// Plain CSS, compiled into the app so `cargo run` works without extra tooling.
const CSS: &str = concat!(include_str!("../../assets/main.css"), include_str!("../../assets/glow.css"));

/// The styles plus the Rubik font, embedded so nothing is fetched from the web.
fn styles() -> &'static str {
    use base64::Engine;
    static STYLES: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let font = base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../assets/fonts/Rubik.ttf"));
        // WebKitGTK (the Linux window) draws box reflections without their
        // fade, so they cover the shelves below. Windows and macOS keep them.
        let extra = if cfg!(target_os = "linux") { ".line { -webkit-box-reflect: none; }" } else { "" };
        format!("@font-face {{ font-family: Rubik; font-weight: 300 900; src: url(data:font/ttf;base64,{font}) format('truetype'); }}\n{CSS}\n{extra}")
    });
    &STYLES
}

const TILT_JS: &str = "if (!window.__tilt) { window.__tilt = true; document.addEventListener('mousemove', (e) => {
  const ov = e.target.closest && e.target.closest('.ov'); if (!ov) return;
  const b = ov.querySelector('.big'); if (!b || ov.matches('.flying, .still *') || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  const r = ov.getBoundingClientRect();
  b.style.setProperty('--ry', (30 - ((e.clientX - r.left) / r.width - 0.3) * 50).toFixed(1) + 'deg');
  b.style.setProperty('--rx', (((e.clientY - r.top) / r.height - 0.5) * -14).toFixed(1) + 'deg');
}); }";

/// Esc closes the top full-page view even when focus has fallen out of it,
/// such as when the focused Move up button turns disabled. Focus goes back
/// into the view and the key is handed to it.
const ESCAPE_JS: &str = "if (!window.__esc) { window.__esc = true; document.addEventListener('keydown', (e) => {
  if (e.key !== 'Escape') return;
  const all = document.querySelectorAll('.ov'); const ov = all[all.length - 1];
  if (!ov || ov.contains(e.target)) return;
  ov.focus({ preventScroll: true });
  ov.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', bubbles: true }));
}); }";

/// Marks the page while it scrolls, so covers under the mouse lie flat until it
/// stops: a cover turned in 3D makes every scrolled frame slow to draw.
const SCROLL_JS: &str = "if (!window.__scroll) { window.__scroll = true; let timer; const root = document.documentElement;
document.addEventListener('scroll', () => {
  root.classList.add('scrolling');
  clearTimeout(timer);
  timer = setTimeout(() => root.classList.remove('scrolling'), 150);
}, { capture: true, passive: true }); }";

/// The box flying between its shelf and its page.
const FLIGHT_JS: &str = include_str!("../../assets/flight.js");

/// Dragging boxes. Sends (game, shelf, the game it goes before) for each drop.
const DRAG_JS: &str = include_str!("../../assets/drag.js");

/// Opens a game's search results on HowLongToBeat.
pub fn open_how_long_to_beat(title: &str) {
    let query: String = title.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    open_in_browser(&format!("https://howlongtobeat.com/?q={query}"));
}

#[cfg(test)]
pub use cabinet::typical_hours;

/// Opens a web address in the normal browser, never in the app window.
pub fn open_in_browser(url: &str) {
    let result = if cfg!(target_os = "windows") {
        std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    drop(result);
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum View {
    Rankings,
    Lists,
    Settings,
}

/// Dialogs drawn over the current view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Modal {
    Add,
    Finish(i64),
    Platforms,
    /// The first launch guide.
    Guide,
    Share,
    /// Picking games and hours to bring in from Steam.
    SteamImport,
    Backloggd,
    /// Downloading and installing a newer version.
    Update,
}

/// State shared by the whole app. Signals are cheap handles, so this is `Copy`.
#[derive(Clone, Copy)]
pub struct AppState {
    pub config: Signal<Config>,
    pub view: Signal<View>,
    pub modal: Signal<Option<Modal>>,
    /// The game open in the side panel.
    pub selected: Signal<Option<i64>>,
    /// A game that was just dropped, until its shelf takes it.
    pub dropped: Signal<Option<cabinet::Dropped>>,
    /// The cabinet's measured width.
    pub case_width: Signal<f64>,
    /// Bumped after every write so views reload from the database.
    pub revision: Signal<u64>,
    pub toast: Signal<Option<Toast>>,
    pub steam: Signal<steam::SteamStatus>,
    /// Why the IGDB keys didn't work when they were last tested.
    pub keys_problem: Signal<Option<String>>,
    /// What was found on a Steam account, while its import is open.
    pub linking: Signal<Option<crate::steam::Link>>,
    /// A newer version of the app, once one is found.
    pub update: Signal<Option<crate::update::Release>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    pub text: String,
    pub is_error: bool,
    /// A game that was just deleted, for the Undo button.
    pub deleted: Option<(String, Rc<Deleted>)>,
    /// Which message it is, so the time of an earlier one can't close it.
    number: u64,
}

impl AppState {
    pub fn db(&self) -> Db {
        Db::new(self.config.read().db_path())
    }

    /// Call after changing data so every view re-reads the database.
    pub fn refresh(mut self) {
        *self.revision.write() += 1;
    }

    pub fn notify(self, text: impl Into<String>) {
        self.show(text.into(), false, None, 4);
    }

    pub fn error(self, text: impl Into<String>) {
        // Long enough to read it and press Report.
        self.show(text.into(), true, None, 12);
    }

    /// Says a game is deleted, with ten seconds to change your mind.
    pub fn offer_undo(self, title: String, deleted: Deleted) {
        self.show(format!("Deleted {title}"), false, Some((title, Rc::new(deleted))), 10);
    }

    /// Puts a deleted game back.
    fn undo(self, title: &str, deleted: &Deleted) {
        if self.check(self.db().restore(deleted)).is_some() {
            self.notify(format!("{title} is back"));
            self.refresh();
        }
    }

    /// Shows a message at the bottom that closes by itself after `seconds`
    /// (errors stay a little longer).
    fn show(mut self, text: String, is_error: bool, deleted: Option<(String, Rc<Deleted>)>, seconds: u64) {
        static SHOWN: AtomicU64 = AtomicU64::new(0);
        let number = SHOWN.fetch_add(1, Ordering::Relaxed);
        self.toast.set(Some(Toast { text, is_error, deleted, number }));
        let mut toast = self.toast;
        // Not tied to the screen that showed it, which may close first.
        dioxus::dioxus_core::spawn_forever(async move {
            tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
            if toast.peek().as_ref().is_some_and(|t| t.number == number) {
                toast.set(None);
            }
        });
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

    /// Changes a setting and saves it, so it's remembered between launches.
    pub fn change_config(mut self, change: impl FnOnce(&mut Config)) {
        let mut config = self.config.peek().clone();
        change(&mut config);
        if let Err(e) = config.save() {
            self.error(e);
        }
        self.config.set(config);
    }

    /// Opens the browser on a new issue. See report.rs.
    pub fn report(self, error: Option<String>) {
        let config = self.config.peek().clone();
        // It outlives the message it came from, and stays off the window's thread.
        dioxus::dioxus_core::spawn_forever(async move {
            if let Ok(url) = tokio::task::spawn_blocking(move || crate::report::issue_url(&config, error.as_deref())).await {
                open_in_browser(&url);
            }
        });
    }

    /// Runs a database write, then refreshes the views.
    pub fn write(self, result: Result<(), String>) {
        self.check(result);
        self.refresh();
    }

    /// Finds box colors for games that have a cover and no color yet, in the
    /// background. Run at launch, after adding a game, after a restore and
    /// after switching data folders.
    pub fn fill_colors(self) {
        let db = self.db();
        let cache = crate::covers::cache_dir(&self.config.peek().data_folder());
        dioxus::dioxus_core::spawn_forever(async move {
            if crate::covers::fill_colors(db, cache).await > 0 {
                self.refresh();
            }
        });
    }

    /// Asks IGDB once how many people its saved times come from, so games
    /// added before that was kept lose the unreliable ones. Games from an
    /// import get their times this way too.
    pub fn fill_reports(self) {
        let creds = self.credentials();
        let db = self.db();
        // Up to 500, which is what fits in one answer.
        let games = db.missing_counts().unwrap_or_default();
        if games.is_empty() || creds.client_id.is_empty() || creds.client_secret.is_empty() {
            return;
        }
        dioxus::dioxus_core::spawn_forever(async move {
            let more = games.len() == 500;
            let ids: Vec<i64> = games.iter().map(|(_, igdb_id)| *igdb_id).collect();
            // Offline or a bad key: tried again at the next launch.
            let Ok(found) = crate::igdb::times_to_beat(&creds, &ids).await else { return };
            let times: Vec<_> = games
                .into_iter()
                .map(|(id, igdb_id)| (id, found.iter().find(|(g, _)| *g == igdb_id).map(|(_, t)| *t).unwrap_or_default()))
                .collect();
            // One save, off the window's thread: 50 separate ones froze the
            // window for about 14 seconds on a hard disk.
            if let Ok(Ok(())) = tokio::task::spawn_blocking(move || db.set_times_to_beat(&times)).await {
                self.refresh();
                if more {
                    self.fill_reports();
                }
            }
        });
    }

    pub fn rating_display(&self) -> RatingDisplay {
        self.config.read().rating_display
    }

    pub fn credentials(&self) -> crate::igdb::Credentials {
        let config = self.config.read();
        crate::igdb::Credentials {
            client_id: config.igdb_client_id.clone(),
            client_secret: config.igdb_client_secret.clone(),
        }
    }

    /// The user's platforms with tag colors, read fresh from the database.
    pub fn platforms(&self) -> Platforms {
        let _ = (self.revision)();
        let db = self.db();
        let mine = self.check(db.my_platforms()).unwrap_or_default();
        Platforms::new(mine, |name| db.platform_id_for_name(name))
    }
}

/// The user's platforms plus what each can run.
#[derive(Debug, Clone, PartialEq)]
pub struct Platforms {
    pub list: Vec<PlatformTag>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlatformTag {
    pub platform: MyPlatform,
    pub color: &'static str,
    /// Platform ids whose games this one runs (itself plus older compatible ones).
    pub plays: Vec<i64>,
}

impl Platforms {
    pub fn new(mine: Vec<MyPlatform>, id_for_name: impl Fn(&str) -> Option<i64>) -> Self {
        let list = mine
            .into_iter()
            .enumerate()
            .map(|(i, p)| PlatformTag {
                color: platforms::tag_color(i, &p),
                plays: platforms::playable_ids(&p, &id_for_name),
                platform: p,
            })
            .collect();
        Platforms { list }
    }

    pub fn tag(&self, id: i64) -> Option<&PlatformTag> {
        self.list.iter().find(|t| t.platform.igdb_id == id)
    }

    /// Your platforms that can run a game listed on `catalog`: natively first,
    /// and the ones you used to own after the ones you have. An empty catalog
    /// (a game added by hand) means any of them.
    pub fn can_run(&self, catalog: &[i64]) -> Vec<&PlatformTag> {
        let native = |t: &PlatformTag| catalog.is_empty() || catalog.contains(&t.platform.igdb_id);
        let mut runs: Vec<&PlatformTag> =
            self.list.iter().filter(|t| native(t) || t.plays.iter().any(|id| catalog.contains(id))).collect();
        runs.sort_by_key(|t| (t.platform.used_to_own, !native(t)));
        runs
    }
}

#[component]
pub fn App() -> Element {
    let config = use_signal(Config::load);
    let state = use_context_provider(|| AppState {
        config,
        view: Signal::new(View::Rankings),
        modal: Signal::new(None),
        selected: Signal::new(None),
        dropped: Signal::new(None),
        case_width: Signal::new(1376.0),
        revision: Signal::new(0),
        toast: Signal::new(None),
        steam: Signal::new(Default::default()),
        keys_problem: Signal::new(None),
        linking: Signal::new(None),
        update: Signal::new(None),
    });

    // Covers are served from the data folder's cache, downloading on first use.
    dioxus::desktop::use_asset_handler(crate::covers::ROUTE, move |request, responder| {
        let url = crate::covers::url_from_src(request.uri().path());
        let cache = crate::covers::cache_dir(&state.config.peek().data_folder());
        spawn(async move {
            let bytes = match url {
                Some((url, true)) => crate::covers::fetch_for_screen(&url, &cache).await,
                Some((url, false)) => crate::covers::fetch(&url, &cache).await,
                None => None,
            };
            let response = match bytes {
                Some(bytes) => dioxus::desktop::wry::http::Response::builder()
                    .header("Content-Type", "image/jpeg")
                    .header("Cache-Control", "max-age=31536000, immutable")
                    .body(bytes),
                None => dioxus::desktop::wry::http::Response::builder().status(404).body(Vec::new()),
            };
            if let Ok(response) = response {
                responder.respond(response);
            }
        });
    });

    dioxus::desktop::use_asset_handler(crate::ranks::ROUTE, move |request, responder| {
        let response = match crate::ranks::picture(request.uri().path()) {
            Some(bytes) => dioxus::desktop::wry::http::Response::builder()
                .header("Content-Type", "image/png")
                .header("Cache-Control", "max-age=31536000, immutable")
                .body(bytes.to_vec()),
            None => dioxus::desktop::wry::http::Response::builder().status(404).body(Vec::new()),
        };
        if let Ok(response) = response {
            responder.respond(response);
        }
    });

    // Create the database (or upgrade its schema) once, and open the guide on
    // first launch.
    use_hook(move || {
        let mut state = state;
        state.check(state.db().init());
        if guide::is_wanted(state) {
            state.modal.set(Some(Modal::Guide));
        }
        state.fill_colors();
        state.fill_reports();
        state.check_steam(false);
        state.check_update();
        // The big box on a game's page turns with the mouse. Done in the page
        // so mouse moves don't go through Rust.
        document::eval(TILT_JS);
        document::eval(ESCAPE_JS);
        document::eval(SCROLL_JS);
        document::eval(FLIGHT_JS);
        let mut drops = document::eval(DRAG_JS);
        spawn(async move {
            while let Ok((id, shelf, before)) = drops.recv::<(i64, String, Option<i64>)>().await {
                state.dropped.set(Some(cabinet::Dropped { id, shelf, before }));
            }
        });
    });

    let view = (state.view)();
    let selected = (state.selected)();
    let modal = (state.modal)();
    let covered = selected.is_some() || modal.is_some();

    rsx! {
        style { {styles()} }
        div { class: if state.config.read().no_animations { "page still" } else { "page" },
            // The page behind a full-page view can't be reached with Tab.
            div { class: "behind", inert: if covered { Some("true") } else { None },
                TopBar {}
                match view {
                    View::Rankings => rsx! { home::HomeView {} },
                    View::Lists => rsx! { lists::ListsView {} },
                    View::Settings => rsx! { settings::SettingsView {} },
                }
            }
            if let Some(id) = selected {
                detail::GameDetail { key: "{id}", id }
            }
            match modal {
                Some(Modal::Add) => rsx! { add::AddGame {} },
                Some(Modal::Finish(id)) => rsx! { finish::FinishGame { key: "{id}", id } },
                Some(Modal::Platforms) => rsx! { picker::PlatformPicker {} },
                Some(Modal::Guide) => rsx! { guide::FirstLaunch {} },
                Some(Modal::Share) => rsx! { share::ShareImage {} },
                Some(Modal::SteamImport) => rsx! { import::SteamImport {} },
                Some(Modal::Backloggd) => rsx! { backloggd::BackloggdImport {} },
                Some(Modal::Update) => rsx! { update::UpdatePage {} },
                None => rsx! {},
            }
            ToastView {}
        }
    }
}

#[component]
fn TopBar() -> Element {
    let mut state = use_context::<AppState>();
    let current = (state.view)();

    let mut go = move |view: View| {
        state.view.set(view);
        state.selected.set(None);
    };

    let backup = move |_| {
        let folder = state.config.read().data_folder();
        if let Some(path) = state.check(export::backup(&state.db(), &folder)) {
            state.notify(format!("Backup saved to {}", path.display()));
        }
    };

    let tab = |view: View| if current == view { "btn" } else { "btn plain" };

    rsx! {
        header { class: "top",
            strong { class: "brand", "Game Tracker" }
            nav { class: "row", style: "gap: 6px",
                button { class: tab(View::Rankings), onclick: move |_| go(View::Rankings), "Rankings" }
                button { class: tab(View::Lists), onclick: move |_| go(View::Lists), "Backlog & lists" }
            }
            span { class: "fill" }
            update::UpdateButton {}
            button { class: "btn find", onclick: move |_| state.modal.set(Some(Modal::Add)),
                {icon_search()}
                "Find or add a game"
            }
            button { class: "btn", onclick: backup,
                {icon_download()}
                "Back up"
            }
            button {
                class: if current == View::Settings { "btn sq" } else { "btn sq plain" },
                title: "Settings",
                "aria-label": "Settings",
                onclick: move |_| go(View::Settings),
                {icon_gear()}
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
    let class = if toast.is_error { "toast error" } else { "toast" };
    let undo = toast.deleted.is_some();
    rsx! {
        div {
            class,
            role: "status",
            // Clicking it closes it sooner, except where a click just beside
            // Undo would lose it.
            onclick: move |_| if !undo { state.toast.set(None) },
            span { "{toast.text}" }
            if let Some((title, deleted)) = toast.deleted.clone() {
                button { class: "toast-do", onclick: move |_| state.undo(&title, &deleted), "Undo" }
            }
            if toast.is_error {
                button {
                    class: "toast-do",
                    onclick: move |e| {
                        e.stop_propagation();
                        state.toast.set(None);
                        state.report(Some(toast.text.clone()));
                    },
                    "Report"
                }
            }
            button { class: "toast-close", "aria-label": "Close", onclick: move |_| state.toast.set(None), "×" }
        }
    }
}

// ---- Icons (inline SVG, drawn with the text color) ----

fn icon_out() -> Element {
    rsx! {
        svg { width: "17", height: "17", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2.2", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true",
            path { d: "M14 4h6v6M20 4l-9 9M18 14v6H4V6h6" }
        }
    }
}

fn icon_search() -> Element {
    rsx! {
        svg { width: "17", height: "17", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2.2", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true",
            circle { cx: "11", cy: "11", r: "7" }
            path { d: "m20 20-3.5-3.5" }
        }
    }
}

fn icon_pencil() -> Element {
    rsx! {
        svg { width: "17", height: "17", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2.2", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true",
            path { d: "M4 20l1-5L16.5 3.5a2.1 2.1 0 0 1 3 0l1 1a2.1 2.1 0 0 1 0 3L9 19zM14 6l4 4" }
        }
    }
}

fn icon_download() -> Element {
    rsx! {
        svg { width: "17", height: "17", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2.2", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true",
            path { d: "M12 3v12m0 0-4-4m4 4 4-4M4 17v3h16v-3" }
        }
    }
}

fn icon_gear() -> Element {
    rsx! {
        svg { width: "19", height: "19", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2.2", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true",
            // Cog outline from Lucide (ISC license).
            path { d: "M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z" }
            circle { cx: "12", cy: "12", r: "3" }
        }
    }
}

// ---- Small display helpers shared by several views ----

/// Plain-text rating for places that can only hold text (dropdowns,
/// button captions): 7 -> "7", "3.5 stars" or "Prized".
pub fn format_rating(rating: i64, display: RatingDisplay) -> String {
    match display {
        RatingDisplay::OutOfTen => format!("{rating}"),
        RatingDisplay::Stars => {
            let stars = rating as f64 / 2.0;
            if stars == 1.0 { "1 star".to_string() } else { format!("{stars} stars") }
        }
        RatingDisplay::Ranks => crate::ranks::name(rating).to_string(),
    }
}

/// A rating as drawn on screen: the number, star shapes where a half point is
/// a real half star, or a rank and its name. `star` is each star's size in pixels.
#[component]
pub fn Rating(rating: i64, display: RatingDisplay, star: Option<u32>) -> Element {
    if display == RatingDisplay::OutOfTen {
        return rsx! { "{rating}" };
    }
    if display == RatingDisplay::Ranks {
        return rsx! {
            span { class: "rank",
                Rank { score: rating, big: false }
                "{crate::ranks::name(rating)}"
            }
        };
    }
    let size = star.unwrap_or(14);
    let full = (rating / 2) as usize;
    let half = rating % 2 == 1;
    let label = format_rating(rating, display);
    rsx! {
        span { class: "stars", role: "img", "aria-label": "{label}", title: "{label}",
            for i in 0..full {
                StarShape { key: "{i}", size, half: false }
            }
            if half {
                StarShape { size, half: true }
            }
        }
    }
}

/// A score's rank. Its name is always written next to it.
#[component]
pub fn Rank(score: i64, big: bool) -> Element {
    rsx! { img { src: crate::ranks::src(score, big), alt: "", draggable: "false", decoding: "sync" } }
}

#[component]
fn StarShape(size: u32, half: bool) -> Element {
    rsx! {
        svg {
            width: "{size}",
            height: "{size}",
            view_box: "0 0 24 24",
            // A half star is the left half of a star, not a smaller one.
            style: if half { "clip-path: inset(0 50% 0 0); margin-right: -{size / 2}px" } else { "" },
            "aria-hidden": "true",
            path { fill: "currentColor", d: "{STAR_PATH}" }
        }
    }
}

/// Five-pointed star in a 24x24 box (outer radius 11.5, inner 4.6).
pub const STAR_PATH: &str = "M12 0.5 L14.7 8.3 L22.9 8.4 L16.4 13.4 L18.8 21.3 L12 16.6 L5.2 21.3 L7.6 13.4 L1.1 8.4 L9.3 8.3 Z";

/// "2026-11-28" -> "Nov 28"; anything unparseable is shown as-is.
pub fn format_date(date: &str) -> String {
    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map(|d| d.format("%b %-d").to_string())
        .unwrap_or_else(|_| date.to_string())
}

pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratings_map_to_half_stars() {
        assert_eq!(format_rating(7, RatingDisplay::Stars), "3.5 stars");
        assert_eq!(format_rating(10, RatingDisplay::Stars), "5 stars");
        assert_eq!(format_rating(2, RatingDisplay::Stars), "1 star");
        assert_eq!(format_rating(7, RatingDisplay::OutOfTen), "7");
        assert_eq!(format_rating(7, RatingDisplay::Ranks), "Prized");
    }

    #[test]
    fn can_run_prefers_native_platforms() {
        let p = |id, name: &str| MyPlatform { igdb_id: id, name: name.into(), abbreviation: String::new(), used_to_own: false };
        let mine = Platforms::new(vec![p(508, "Nintendo Switch 2"), p(130, "Nintendo Switch"), p(6, "PC (Microsoft Windows)")], platforms::builtin_id_for_name);
        let ids = |list: Vec<&PlatformTag>| list.iter().map(|t| t.platform.igdb_id).collect::<Vec<_>>();
        assert_eq!(ids(mine.can_run(&[130])), [130, 508]);
        assert_eq!(ids(mine.can_run(&[6, 167])), [6]);
        assert!(mine.can_run(&[167]).is_empty());
        // One you used to own is offered too, after the ones you have.
        let old = MyPlatform { used_to_own: true, ..p(5, "Wii") };
        let mine = Platforms::new(vec![old, p(6, "PC (Microsoft Windows)")], platforms::builtin_id_for_name);
        assert_eq!(ids(mine.can_run(&[5])), [5]);
        assert_eq!(ids(mine.can_run(&[5, 6])), [6, 5]);
        assert_eq!(ids(mine.can_run(&[])), [6, 5]);
    }
}
