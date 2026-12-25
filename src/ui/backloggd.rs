//! Bringing in ratings from Backloggd, in two steps: copy the pages in the
//! browser, then check what was found. Nothing is saved before the last button.
//! Like the Steam import, both steps are used in two frames: `BackloggdImport`,
//! a page of its own, and the first launch guide.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use dioxus::prelude::*;
use futures_util::StreamExt;

use super::add::stand_in;
use super::cabinet::{GameBox, SpineHours, count_text};
use super::import::{Frame, PLACES, title};
use super::{AppState, Modal, View, format_rating};
use crate::backloggd::{self, Copies};
use crate::covers;
use crate::db::{BackloggdImport as NewImport, Game, NewGame, Status};
use crate::shelf::{self, Item, Spot};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Copy,
    Check,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Show {
    All,
    Rated,
    NotRated,
}

/// A game that was copied.
#[derive(Debug, Clone, PartialEq)]
struct Found {
    /// Backloggd's number for it, which is IGDB's.
    id: i64,
    game: NewGame,
    rating: Option<i64>,
    /// The same game in the app, which stays as it is.
    here: Option<Game>,
}

impl Found {
    fn first_place(&self) -> Status {
        if self.rating.is_some() { Status::Finished } else { Status::Backlog }
    }
}

/// What the last copy was, above the boxes.
#[derive(Debug, Clone, PartialEq)]
struct Note {
    good: bool,
    bold: &'static str,
    rest: String,
}

impl Note {
    fn bad(bold: &'static str, rest: impl Into<String>) -> Note {
        Note { good: false, bold, rest: rest.into() }
    }
}

/// The import while it's open. Games are known by their place in `read`.
#[derive(Clone, Copy)]
pub struct Import {
    frame: Frame,
    step: Signal<Step>,
    /// In the order they were copied.
    read: Signal<Rc<Vec<Found>>>,
    /// How many games Backloggd says there are.
    total: Signal<Option<usize>>,
    note: Signal<Option<Note>>,
    pub picks: Signal<HashMap<usize, Status>>,
    show: Signal<Show>,
    find: Signal<String>,
    show_here: Signal<bool>,
    /// Box colors by cover, only for here: once added, each game gets one the
    /// way every game does.
    colors: Signal<HashMap<String, String>>,
    /// Looking up the games on a page.
    pub busy: Signal<bool>,
    pub saving: Signal<bool>,
}

/// Sets up an import that lasts as long as the page calling this.
pub fn use_import(frame: Frame) -> Import {
    let state = use_context::<AppState>();
    let import = use_context_provider(|| Import {
        frame,
        step: Signal::new(Step::Copy),
        read: Signal::new(Rc::default()),
        total: Signal::new(None),
        note: Signal::new(None),
        picks: Signal::new(HashMap::new()),
        show: Signal::new(Show::All),
        find: Signal::new(String::new()),
        show_here: Signal::new(false),
        colors: Signal::new(HashMap::new()),
        busy: Signal::new(false),
        saving: Signal::new(false),
    });
    let asked = use_hook(|| Rc::new(RefCell::new(HashSet::<String>::new())));
    use_effect(move || {
        let read = import.read();
        let mut asked = asked.borrow_mut();
        let urls: Vec<String> = read.iter().filter_map(|f| f.game.cover_url.clone()).filter(|url| asked.insert(url.clone())).collect();
        if urls.is_empty() {
            return;
        }
        let cache = covers::cache_dir(&state.config.peek().data_folder());
        spawn(async move {
            let jobs = urls.into_iter().map(|url| {
                let cache = cache.clone();
                async move { Some((covers::color(&url, &cache).await?, url)) }
            });
            // Together, so the boxes aren't redrawn for every single cover.
            let mut found = futures_util::stream::iter(jobs).buffer_unordered(8).ready_chunks(8);
            let mut colors = import.colors;
            while let Some(some) = found.next().await {
                colors.write().extend(some.into_iter().flatten().map(|(color, url)| (url, color)));
            }
        });
    });
    import
}

/// What an import did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Added {
    pub count: usize,
    finished: bool,
}

impl Import {
    fn read(&self) -> Rc<Vec<Found>> {
        self.read.read().clone()
    }

    /// How many games were copied so far.
    pub fn count(&self) -> usize {
        self.read.read().len()
    }

    /// Reads a copied page and adds its games.
    async fn take(mut self, state: AppState, html: String) {
        let page = tokio::task::spawn_blocking(move || backloggd::read(&html)).await.unwrap_or_default();
        if page.cards.is_empty() {
            self.note.set(Some(Note::bad("That copy had no Backloggd games in it.", "Press Ctrl+A on your games page before Ctrl+C.")));
            return;
        }
        let count = page.cards.len();
        let read = self.read.peek().clone();
        let new: Vec<_> = page.cards.into_iter().filter(|c| !read.iter().any(|f| f.id == c.igdb_id)).collect();
        if new.is_empty() {
            self.note.set(Some(Note::bad("You already copied that page.", "Go to the next one.")));
            return;
        }
        self.busy.set(true);
        let games = backloggd::look_up(&state.credentials(), &new).await;
        self.busy.set(false);
        let (games, library) = match games.and_then(|games| Ok((games, state.db().all()?))) {
            Ok(both) => both,
            Err(e) => {
                self.note.set(Some(Note::bad("Couldn’t look up those games.", format!("Copy the page again to retry. {e}"))));
                return;
            }
        };
        let mut read = (*read).clone();
        for (card, game) in new.into_iter().zip(games) {
            let here = library.iter().find(|g| is_same(g, &game)).cloned();
            let found = Found { id: card.igdb_id, game, rating: card.rating, here };
            if found.here.is_none() && found.rating.is_some() {
                self.picks.write().insert(read.len(), found.first_place());
            }
            read.push(found);
        }
        // Not every page says how many there are, and it could count others.
        let total = page.total.or(*self.total.peek()).filter(|t| *t >= read.len());
        let note = if total == Some(read.len()) {
            Note { good: true, bold: "That’s all of them.", rest: "Go on to check them.".into() }
        } else {
            Note { good: true, bold: "Page read.", rest: format!("{} on it. If there’s a next page, copy that one too.", count_text(count)) }
        };
        self.total.set(total);
        self.note.set(Some(note));
        self.read.set(Rc::new(read));
    }

    /// "20 of 39 games", or without the total if that's unknown.
    fn count_text(&self) -> String {
        match (self.total)() {
            Some(total) => format!("{} of {}", self.count(), count_text(total)),
            None => count_text(self.count()),
        }
    }

    /// The games that aren't here yet, best first, that pass the search and the
    /// filter. Backloggd's order stays within a score.
    fn shown(&self) -> Vec<usize> {
        let find = self.find.read().trim().to_lowercase();
        let show = (self.show)();
        let read = self.read();
        let matches = |f: &Found| {
            (show == Show::All || (show == Show::Rated) == f.rating.is_some()) && f.game.title.to_lowercase().contains(&find)
        };
        let mut shown: Vec<usize> = (0..read.len()).filter(|i| read[*i].here.is_none() && matches(&read[*i])).collect();
        shown.sort_by_key(|i| std::cmp::Reverse(read[*i].rating));
        shown
    }

    fn toggle(mut self, index: usize) {
        let place = self.read.peek()[index].first_place();
        let mut picks = self.picks.write();
        if picks.remove(&index).is_none() {
            picks.insert(index, place);
        }
    }

    /// What the button that saves everything says.
    pub fn last_button(&self) -> String {
        match self.picks.read().len() {
            _ if (self.saving)() => "Saving…".to_string(),
            0 => "Add nothing".to_string(),
            n => format!("Add {}", count_text(n)),
        }
    }

    /// Saves everything at once, off the window's thread, and starts over.
    /// None when it failed, and then nothing is saved.
    pub async fn save(mut self, state: AppState) -> Option<Added> {
        if *self.saving.peek() {
            return None;
        }
        self.saving.set(true);
        let read = self.read.peek().clone();
        let mut picked: Vec<(usize, Status)> = self.picks.peek().iter().map(|(i, st)| (*i, *st)).collect();
        picked.sort_by_key(|(i, _)| (std::cmp::Reverse(read[*i].rating), *i));
        let games: Vec<NewImport> =
            picked.iter().map(|(i, status)| NewImport { game: read[*i].game.clone(), status: *status, rating: read[*i].rating }).collect();
        let added = Added { count: games.len(), finished: games.iter().any(|g| g.status == Status::Finished) };
        let db = state.db();
        let saved = tokio::task::spawn_blocking(move || db.import_backloggd(&games)).await;
        self.saving.set(false);
        state.check(saved.map_err(|e| e.to_string()).and_then(|r| r))?;
        self.picks.set(HashMap::new());
        self.read.set(Rc::default());
        self.total.set(None);
        self.note.set(None);
        state.refresh();
        state.fill_colors();
        state.fill_reports();
        Some(added)
    }

    fn go(mut self, step: Step) {
        self.step.set(step);
        document::eval("document.querySelector('.imp-ov')?.scrollTo(0, 0)");
    }
}

/// By number, or by name when one of the two has none.
fn is_same(game: &Game, found: &NewGame) -> bool {
    match (game.igdb_id, found.igdb_id) {
        (Some(a), Some(b)) => a == b,
        _ => game.title.trim().to_lowercase() == found.title.trim().to_lowercase(),
    }
}

/// The part of Settings that opens the import.
#[component]
pub fn BackloggdSection() -> Element {
    let mut state = use_context::<AppState>();
    let connected = state.config.read().has_igdb_credentials();
    rsx! {
        section { class: "set",
            div {
                h3 { "Backloggd ratings" }
                p { class: "soft set-note", "Optional. Brings in the games you rated there, already on the right shelves." }
            }
            div {
                div { class: "row",
                    button { class: "btn", disabled: !connected, onclick: move |_| state.modal.set(Some(Modal::Backloggd)), "Import from Backloggd" }
                }
                p { class: "soft steam-line",
                    if connected {
                        "Games already here keep the rating you gave them."
                    } else {
                        "Names and covers come from IGDB, so add its keys above first."
                    }
                }
            }
        }
    }
}

/// The import as a page of its own.
#[component]
pub fn BackloggdImport() -> Element {
    let mut state = use_context::<AppState>();
    let import = use_import(Frame::Page);
    let step = (import.step)();
    let count = import.count();
    let picked = import.picks.read().len();
    let saving = (import.saving)();
    let not_yet = count == 0 || (import.busy)();

    let mut leave = move || {
        if !*import.saving.peek() {
            state.notify("Nothing was added");
            state.modal.set(None);
        }
    };
    let finish = move |_| {
        if picked == 0 {
            leave();
            return;
        }
        spawn(async move {
            let Some(added) = import.save(state).await else { return };
            state.notify(format!("Added {}", count_text(added.count)));
            state.view.set(if added.finished { View::Rankings } else { View::Lists });
            state.modal.set(None);
            document::eval("window.scrollTo(0, 0)");
        });
    };

    rsx! {
        div {
            class: "ov imp-ov",
            tabindex: "-1",
            role: "dialog",
            "aria-modal": "true",
            "aria-label": "Import from Backloggd",
            onmounted: |e| async move { let _ = e.set_focus(true).await; },
            style: "background: radial-gradient(60% 70% at 32% 50%, #6a35b040, transparent), #0f0e11",
            onkeydown: move |e: KeyboardEvent| {
                if e.key() == Key::Escape {
                    leave();
                }
            },
            div { class: "sheet add-sheet",
                div { class: "steps",
                    nav { class: "row", style: "gap: 4px", "aria-label": "Steps",
                        for (to, name) in [(Step::Copy, "1. Copy"), (Step::Check, "2. Check")] {
                            button {
                                key: "{name}",
                                class: "step",
                                "aria-current": if step == to { Some("step") } else { None },
                                disabled: saving || (to == Step::Check && not_yet),
                                onclick: move |_| if step != to { import.go(to) },
                                "{name}"
                            }
                        }
                    }
                    span { class: "fill" }
                    button { class: "btn", disabled: saving, onclick: move |_| leave(), "Not now" }
                }
                match step {
                    Step::Copy => rsx! { CopyStep {} },
                    Step::Check => rsx! { CheckStep {} },
                }
            }
            section { class: "pickbar", "aria-label": "Next",
                div { class: "imp-bar",
                    match step {
                        Step::Copy => rsx! {
                            h2 { if count > 0 { "{count_text(count)} read" } else { "Nothing copied yet" } }
                            span { class: "fill" }
                            button { class: "btn pri lg", disabled: not_yet, onclick: move |_| import.go(Step::Check), "Next: check them" }
                        },
                        Step::Check => rsx! {
                            h2 { role: "status", "{count_text(picked)} checked" }
                            span { class: "fill" }
                            button { class: if picked > 0 { "btn pri lg" } else { "btn lg" }, disabled: saving, onclick: finish, "{import.last_button()}" }
                        },
                    }
                }
            }
        }
    }
}

// ---- 1. Copy ----

/// Only while this is on screen does the app look at the clipboard.
#[component]
pub fn CopyStep() -> Element {
    let state = use_context::<AppState>();
    let mut import = use_context::<Import>();
    use_future(move || async move {
        // Set if the step was left in the middle of looking up a page.
        import.busy.set(false);
        let Ok(mut copies) = tokio::task::spawn_blocking(Copies::new).await else { return };
        let mut last = (String::new(), Instant::now());
        loop {
            tokio::time::sleep(Duration::from_millis(400)).await;
            // Off the window's thread, since another program can hold it up.
            let Ok((again, copy)) = tokio::task::spawn_blocking(move || {
                let copy = copies.newest();
                (copies, copy)
            })
            .await
            else {
                return;
            };
            copies = again;
            let Some(html) = copy else { continue };
            // One copy can count as several while the browser hands it over.
            let echo = html == last.0 && last.1.elapsed() < Duration::from_secs(2);
            if !echo {
                import.take(state, html.clone()).await;
            }
            last = (html, Instant::now());
        }
    });
    let count = import.count();
    let note = (import.note)();
    rsx! {
        {title(import.frame, "Bring your ratings from Backloggd")}
        p { class: "soft g-lead", "Backloggd has no export, so you copy your games page and the app reads it. Each rating lands on the same shelf here." }
        div { class: "bk",
            ol { class: "g-help",
                li { "Open Backloggd, go to your profile, then Games."
                    br {}
                    button { class: "btn", onclick: move |_| super::open_in_browser(backloggd::SITE),
                        "Open Backloggd"
                        {super::icon_out()}
                    }
                }
                li { "Press " kbd { "Ctrl A" } " then " kbd { "Ctrl C" } ". You don’t have to paste it anywhere." }
                li { "If you have more pages, do the same on each one." }
            }
            div {
                p { class: if note.as_ref().is_some_and(|n| !n.good) { "bk-now soft no" } else { "bk-now soft" }, role: "status",
                    if (import.busy)() {
                        "Reading the page…"
                    } else if let Some(note) = &note {
                        b { "{note.bold}" }
                        " {note.rest}"
                        if count > 0 {
                            br {}
                            "{import.count_text()} so far"
                        }
                    } else {
                        "The app only looks at what you copy while this page is open."
                    }
                }
                Copied {}
            }
        }
    }
}

const COPIED_HEIGHT: f64 = 126.0;
const COPIED_GAP: f64 = 12.0;

/// The games so far. The newest face out, and older ones turn to make room.
#[component]
fn Copied() -> Element {
    let import = use_context::<Import>();
    let mut width = use_signal(|| 520.0);
    let read = import.read();
    let rated = read.iter().filter(|f| f.rating.is_some()).count();
    let items = vec![Item::default(); read.len()];
    let rows = if read.is_empty() { Vec::new() } else { shelf::pack_newest(&items, COPIED_HEIGHT, width() - 44.0 + COPIED_GAP, COPIED_GAP, 0.0) };
    let last = rows.len().saturating_sub(1);
    rsx! {
        div {
            class: "mini-cab bk-cab",
            onresize: move |e: Event<ResizeData>| {
                if let Ok(size) = e.get_border_box_size() && (size.width - *width.peek()).abs() > 2.0 {
                    width.set(size.width);
                }
            },
            if read.is_empty() {
                div { class: "line", p { class: "wait soft", "Your games show up here as you copy" } }
                div { class: "slab", b { "Nothing copied yet" } }
            }
            for (r, row) in rows.into_iter().enumerate() {
                div { key: "{r}", class: "line", "aria-hidden": "true",
                    for spot in row {
                        GameBox {
                            key: "{spot.index}",
                            game: drawn(import, &read[spot.index]),
                            height: COPIED_HEIGHT,
                            spot,
                            kind: SpineHours::Mine,
                            margin: if spot.front { COPIED_GAP } else { shelf::SIDE_GAP },
                            drag: false,
                            sample: true,
                        }
                    }
                }
                if r < last {
                    div { class: "strip" }
                }
            }
            if !read.is_empty() {
                div { class: "slab",
                    b { "{import.count_text()}" }
                    span { "{rated} with a rating" }
                }
            }
        }
    }
}

/// A copied game the way its box needs it.
fn drawn(import: Import, found: &Found) -> Game {
    let color = found.game.cover_url.as_ref().and_then(|url| import.colors.read().get(url).cloned());
    // Its own number, away from the ids of real games.
    Game { id: -found.id, cover_color: color, ..stand_in(&found.game) }
}

// ---- 2. Check ----

#[component]
pub fn CheckStep() -> Element {
    let mut import = use_context::<Import>();
    let state = use_context::<AppState>();
    let display = state.rating_display();
    let read = import.read();
    let shown = import.shown();
    let here: Vec<Game> = read.iter().filter_map(|f| f.here.clone()).collect();
    let show_here = (import.show_here)();
    let empty = if here.len() == read.len() { "Every game you copied is already here." } else { "Nothing here with that name." };
    let height = if import.frame == Frame::Guide { 160.0 } else { 176.0 };
    rsx! {
        {title(import.frame, "Here’s what came over")}
        p { class: "soft g-lead", "Rated games are checked and go straight to their shelf. Uncheck any you don’t want. For games without a rating, check them and pick a list." }
        div { class: "imp-tools",
            label { class: "add-field",
                span { class: "add-icon", {super::icon_search()} }
                FindField {}
            }
            div { class: "row", role: "group", "aria-label": "Show",
                for (choice, name) in [(Show::All, "All"), (Show::Rated, "Rated"), (Show::NotRated, "Not rated")] {
                    button {
                        key: "{name}",
                        class: if (import.show)() == choice { "btn on" } else { "btn" },
                        "aria-pressed": if (import.show)() == choice { "true" } else { "false" },
                        onclick: move |_| import.show.set(choice),
                        "{name}"
                    }
                }
            }
            span { class: "fill" }
            CheckAll {}
        }
        div { class: "mini-cab add-cab", style: "margin-top: 18px",
            div { class: "add-results",
                if shown.is_empty() && !show_here {
                    p { class: "add-empty", "{empty}" }
                }
                for index in shown.iter().copied() {
                    Tile { key: "{index}", index }
                }
                if show_here {
                    for game in here.iter().cloned() {
                        div { key: "here-{game.id}", class: "add-item imp-item here",
                            div { class: "add-stand",
                                GameBox {
                                    game: game.clone(),
                                    height,
                                    spot: Spot { index: 0, front: true, flip: false },
                                    kind: SpineHours::Mine,
                                    margin: 0.0,
                                    drag: false,
                                    sample: true,
                                }
                            }
                            div { class: "add-name", "{game.title}" }
                            div { class: "imp-under",
                                div { class: "soft add-note",
                                    match (game.rating, game.status) {
                                        (Some(rating), _) => rsx! { "Stays at {format_rating(rating, display)}" },
                                        (None, Status::Wishlist) => rsx! { "On your wishlist" },
                                        _ => rsx! { "On your shelves" },
                                    }
                                }
                            }
                        }
                    }
                }
            }
            div { class: "slab add-slab",
                span { "{count_text(shown.len())}" }
                if !here.is_empty() {
                    button { class: "btn plain", "aria-pressed": "{show_here}", onclick: move |_| import.show_here.toggle(),
                        if show_here { "Hide the {here.len()} already here" } else { "Show the {here.len()} already here" }
                    }
                }
            }
        }
    }
}

/// On its own and never redrawn, because a redraw while typing puts the old
/// text back.
#[component]
fn FindField() -> Element {
    let mut import = use_context::<Import>();
    rsx! {
        input {
            "aria-label": "Search these games",
            placeholder: "Search these games",
            autocomplete: "off",
            initial_value: "{import.find.peek()}",
            oninput: move |e| import.find.set(e.value()),
        }
    }
}

#[component]
fn CheckAll() -> Element {
    let mut import = use_context::<Import>();
    let shown = import.shown();
    let n = shown.len();
    let all = n > 0 && shown.iter().all(|i| import.picks.read().contains_key(i));
    rsx! {
        button {
            class: "btn plain",
            disabled: n == 0,
            onclick: move |_| {
                let read = import.read.peek().clone();
                let mut picks = import.picks.write();
                for i in &shown {
                    if all {
                        picks.remove(i);
                    } else {
                        picks.entry(*i).or_insert_with(|| read[*i].first_place());
                    }
                }
            },
            if all { "Uncheck all {n}" } else if n > 0 { "Check all {n}" } else { "Check all" }
        }
    }
}

/// One game to pick. Only redrawn when something about it changes.
#[component]
fn Tile(index: usize) -> Element {
    let state = use_context::<AppState>();
    let mut import = use_context::<Import>();
    let place = use_memo(move || import.picks.read().get(&index).copied());
    // The list is emptied after saving, while this is still on screen.
    let game = use_memo(move || import.read().get(index).map(|f| (drawn(import, f), f.rating)));
    let Some((game, rating)) = game() else { return rsx! {} };
    let title = game.title.clone();
    rsx! {
        div { class: "add-item imp-item",
            div { class: "add-stand",
                GameBox {
                    game,
                    height: if import.frame == Frame::Guide { 160.0 } else { 176.0 },
                    spot: Spot { index: 0, front: true, flip: false },
                    kind: SpineHours::Mine,
                    margin: 0.0,
                    drag: false,
                    checked: place().is_some(),
                    on_pick: move |_| import.toggle(index),
                }
            }
            div { class: "add-name", "{title}" }
            div { class: "imp-under",
                match (rating, place()) {
                    (Some(rating), Some(_)) => rsx! { div { class: "add-note rated", "Goes on {format_rating(rating, state.rating_display())}" } },
                    (Some(rating), None) => rsx! { div { class: "soft add-note", "Rated {format_rating(rating, state.rating_display())}" } },
                    (None, None) => rsx! { div { class: "soft add-note", "Not rated" } },
                    (None, Some(place)) => rsx! {
                        select {
                            "aria-label": "Where {title} goes",
                            onchange: move |e| {
                                if let Some(st) = Status::parse(&e.value()) {
                                    import.picks.write().insert(index, st);
                                }
                            },
                            for st in PLACES {
                                option { key: "{st}", value: "{st}", selected: st == place, "{st.label()}" }
                            }
                        }
                    },
                }
            }
        }
    }
}
