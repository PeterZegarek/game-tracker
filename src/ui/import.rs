//! Bringing in games from Steam, in two steps: pick the games, then the hours
//! to fill in. Nothing is saved before the last button. Both steps are used in
//! two frames: `SteamImport`, a page of its own, and the first launch guide.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use dioxus::prelude::*;

use super::add::stand_in;
use super::cabinet::{GameBox, SpineHours, color_of, count_text, hours_text};
use super::steam::{SteamStatus, hours_words, time_now};
use super::{AppState, View};
use crate::covers;
use crate::db::{Game, HoursFrom, Status, SteamImport as NewImport};
use crate::shelf::Spot;
use crate::steam::{self, Found, Link};

/// Where a picked game can go.
pub const PLACES: [Status; 5] = [Status::Backlog, Status::Playing, Status::Finished, Status::Paused, Status::Dropped];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Games,
    Hours,
}

/// Where the steps are shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Frame {
    Page,
    Guide,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Show {
    All,
    Played,
    NeverPlayed,
}

/// What Steam's hours mean for the games already here. In the guide those are
/// the ones that just came from Backloggd.
#[derive(Default)]
struct Library {
    /// On the account as well.
    here: Vec<Game>,
    /// Without hours, with Steam's.
    blanks: Vec<(Game, f64)>,
    /// With hours of their own, and Steam's.
    typed: Vec<(Game, f64)>,
    /// PC games with no match on Steam.
    unsure: Vec<Game>,
}

impl Library {
    fn new(all: Vec<Game>, link: &Link) -> Library {
        let mut library = Library {
            here: all.iter().filter(|g| link.here.contains(&g.id)).cloned().collect(),
            blanks: Vec::new(),
            typed: Vec::new(),
            unsure: Vec::new(),
        };
        for game in all.into_iter().filter(steam::could_follow) {
            match link.totals.iter().find(|t| t.id == game.id) {
                Some(total) => {
                    // Matched but never played on Steam: nothing to show yet.
                    let Some(hours) = steam::hours(total.minutes) else { continue };
                    if steam::is_blank(&game) {
                        library.blanks.push((game, hours));
                    } else if game.hours_from != HoursFrom::Steam {
                        library.typed.push((game, hours));
                    }
                }
                None if game.status != Status::Backlog && steam::can_follow(&game) => library.unsure.push(game),
                None => {}
            }
        }
        // The ones being played first, then the most played.
        library.blanks.sort_by(|a, b| (b.0.status == Status::Playing).cmp(&(a.0.status == Status::Playing)).then(b.1.total_cmp(&a.1)));
        library
    }
}

/// The import while it's open. Games are known by their place in `Link::new`.
#[derive(Clone, Copy)]
pub struct Import {
    frame: Frame,
    link: Signal<Rc<Link>>,
    library: Signal<Rc<Library>>,
    step: Signal<Step>,
    pub picks: Signal<HashMap<usize, Status>>,
    show: Signal<Show>,
    find: Signal<String>,
    show_here: Signal<bool>,
    /// Hours switched off, for games just picked and for games already here.
    off_new: Signal<HashSet<usize>>,
    off_here: Signal<HashSet<i64>>,
    pub saving: Signal<bool>,
}

/// What an import did.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Outcome {
    pub added: usize,
    pub filled: usize,
    /// Some went to Finished.
    pub finished: bool,
}

impl Outcome {
    /// Goes to where the games went.
    pub fn show(self, mut state: AppState) {
        state.view.set(if self.added > 0 && !self.finished { View::Lists } else { View::Rankings });
        if self.finished {
            // They're on Not rated, the last shelf.
            document::eval("setTimeout(() => window.scrollTo(0, document.documentElement.scrollHeight), 100)");
        }
    }
}

impl Import {
    fn new(state: AppState, link: Link) -> Import {
        let library = Library::new(state.check(state.db().all()).unwrap_or_default(), &link);
        // Switched off, or cleared, before.
        let off = library.blanks.iter().filter(|(g, _)| g.hours_from == HoursFrom::Typed).map(|(g, _)| g.id).collect();
        Import::with(Frame::Page, link, library, off)
    }

    /// For the guide, before an account is linked. See `open`.
    pub fn in_guide() -> Import {
        Import::with(Frame::Guide, Link::default(), Library::default(), HashSet::new())
    }

    fn with(frame: Frame, link: Link, library: Library, off: HashSet<i64>) -> Import {
        Import {
            frame,
            link: Signal::new(Rc::new(link)),
            library: Signal::new(Rc::new(library)),
            step: Signal::new(Step::Games),
            picks: Signal::new(HashMap::new()),
            show: Signal::new(Show::All),
            find: Signal::new(String::new()),
            show_here: Signal::new(false),
            off_new: Signal::new(HashSet::new()),
            off_here: Signal::new(off),
            saving: Signal::new(false),
        }
    }

    /// Hands the guide's import an account, which is linked from here on.
    pub fn open(mut self, state: AppState, link: Link) {
        self.library.set(Rc::new(Library::new(state.check(state.db().all()).unwrap_or_default(), &link)));
        self.link.set(Rc::new(link));
        self.keep_link(state, true);
    }

    pub fn is_open(&self) -> bool {
        !self.link.read().steam_id.is_empty()
    }

    /// Takes games that were added since off the list, so going back in the
    /// guide offers the rest.
    pub fn recheck(mut self, state: AppState) {
        if !self.is_open() {
            return;
        }
        let all = state.check(state.db().all()).unwrap_or_default();
        let mut link = (*self.link()).clone();
        link.recheck(&all);
        self.picks.set(HashMap::new());
        self.off_new.set(HashSet::new());
        self.library.set(Rc::new(Library::new(all, &link)));
        self.link.set(Rc::new(link));
    }

    /// Whether there are hours to fill in.
    pub fn has_hours(&self) -> bool {
        let link = self.link();
        !self.library.read().blanks.is_empty() || self.picks.read().keys().any(|i| steam::hours(link.new[*i].minutes).is_some())
    }

    fn link(&self) -> Rc<Link> {
        self.link.read().clone()
    }

    fn library(&self) -> Rc<Library> {
        self.library.read().clone()
    }

    /// The games that pass the search and the filter.
    fn shown(&self) -> Vec<usize> {
        let find = self.find.read().trim().to_lowercase();
        let show = (self.show)();
        let matches = |f: &Found| {
            let played = steam::hours(f.minutes).is_some();
            (show == Show::All || (show == Show::Played) == played) && f.game.title.to_lowercase().contains(&find)
        };
        self.link().new.iter().enumerate().filter(|(_, f)| matches(f)).map(|(i, _)| i).collect()
    }

    fn toggle(mut self, index: usize) {
        let mut picks = self.picks.write();
        if picks.remove(&index).is_none() {
            picks.insert(index, steam::first_place(self.link.peek().new[index].minutes));
        }
    }

    /// The picked games in the order they're shown, with where each one goes.
    fn picked(&self) -> Vec<(usize, Status)> {
        let mut picked: Vec<(usize, Status)> = self.picks.read().iter().map(|(i, st)| (*i, *st)).collect();
        picked.sort_by_key(|(i, _)| *i);
        picked
    }

    /// How many games get hours.
    pub fn filling(&self) -> usize {
        let link = self.link();
        let new = self.picked().into_iter().filter(|(i, _)| steam::hours(link.new[*i].minutes).is_some() && !self.off_new.read().contains(i));
        new.count() + self.library().blanks.iter().filter(|(g, _)| !self.off_here.read().contains(&g.id)).count()
    }

    /// What the button that saves everything says.
    pub fn last_button(&self) -> String {
        match (self.picks.read().len(), self.filling()) {
            _ if (self.saving)() => "Saving…".to_string(),
            (0, 0) => "Done".to_string(),
            (0, m) => format!("Fill in {}", count_text(m)),
            (n, 0) => format!("Add {}", count_text(n)),
            (n, m) => format!("Add {}, fill in {m}", count_text(n)),
        }
    }

    fn go(mut self, step: Step) {
        self.step.set(step);
        document::eval("document.querySelector('.imp-ov')?.scrollTo(0, 0)");
    }

    /// Saves everything at once, off the window's thread. None when it failed,
    /// and then nothing is saved.
    pub async fn save(mut self, state: AppState) -> Option<Outcome> {
        if *self.saving.peek() {
            return None;
        }
        self.saving.set(true);
        let (link, library, filled, picked) = (self.link(), self.library(), self.filling(), self.picked());
        let games: Vec<NewImport> = picked
            .iter()
            .map(|(i, status)| {
                let found = &link.new[*i];
                NewImport {
                    game: found.game.clone(),
                    status: *status,
                    appid: found.appid,
                    minutes: found.minutes,
                    hours: !self.off_new.peek().contains(i),
                    wished: found.wished,
                }
            })
            .collect();
        let (leave, fill): (Vec<i64>, Vec<i64>) = library.blanks.iter().map(|(g, _)| g.id).partition(|id| self.off_here.peek().contains(id));
        let (db, totals) = (state.db(), link.totals.clone());
        let saved = tokio::task::spawn_blocking(move || db.import_steam(&games, &totals, &fill, &leave)).await;
        self.saving.set(false);
        state.check(saved.map_err(|e| e.to_string()).and_then(|r| r))?;
        self.keep_link(state, false);
        state.refresh();
        state.fill_colors();
        state.fill_reports();
        Some(Outcome { added: picked.len(), filled, finished: picked.iter().any(|(_, st)| *st == Status::Finished) })
    }

    /// Leaves without adding anything. An account that was just linked stays
    /// linked, since its key works.
    fn leave(self, state: AppState) {
        if self.link.peek().first {
            self.keep_link(state, true);
        }
    }

    fn keep_link(self, mut state: AppState, hours_later: bool) {
        let link = self.link();
        state.change_config(|c| {
            c.steam_key = link.key.clone();
            c.steam_id = link.steam_id.clone();
            c.steam_name = link.name.clone();
            c.steam_hours_later = hours_later;
        });
        state.steam.set(SteamStatus { games: link.games.clone(), checked_at: Some(time_now()), ..Default::default() });
    }
}

/// The import as a page of its own.
#[component]
pub fn SteamImport() -> Element {
    let state = use_context::<AppState>();
    let link = use_hook(|| state.linking.peek().clone());
    match link {
        Some(link) => rsx! { ImportPage { link } },
        None => rsx! {},
    }
}

#[component]
fn ImportPage(link: Link) -> Element {
    let mut state = use_context::<AppState>();
    let import = use_context_provider(|| Import::new(state, link));
    let step = (import.step)();

    let mut close = move || {
        state.linking.set(None);
        state.modal.set(None);
    };
    let mut leave = move || {
        if *import.saving.peek() {
            return;
        }
        import.leave(state);
        state.notify(if import.link.peek().first { "Steam is linked. Nothing was added." } else { "Nothing was added" });
        close();
    };
    let finish = move |_| {
        spawn(async move {
            let Some(done) = import.save(state).await else { return };
            let text = match (done.added, done.filled) {
                (0, 0) if import.link.peek().first => "Steam is linked".to_string(),
                (0, 0) => "Nothing changed".to_string(),
                (0, n) => format!("Filled in hours for {}", count_text(n)),
                (n, 0) => format!("Added {}", count_text(n)),
                (n, m) => format!("Added {} and filled in hours for {m}", count_text(n)),
            };
            state.notify(text);
            if done.added > 0 || done.filled > 0 {
                done.show(state);
            }
            close();
        });
    };

    rsx! {
        div {
            class: "ov imp-ov",
            tabindex: "-1",
            role: "dialog",
            "aria-modal": "true",
            "aria-label": if step == Step::Games { "Pick Steam games" } else { "Fill in hours" },
            onmounted: |e| async move { let _ = e.set_focus(true).await; },
            style: "background: radial-gradient(60% 70% at 32% 50%, #2b50c740, transparent), #0f0e11",
            onkeydown: move |e: KeyboardEvent| {
                if e.key() == Key::Escape {
                    leave();
                }
            },
            div { class: if step == Step::Games { "sheet add-sheet" } else { "sheet fill-sheet" },
                div { class: "steps",
                    nav { class: "row", style: "gap: 4px", "aria-label": "Steps",
                        for (to, name) in [(Step::Games, "1. Games"), (Step::Hours, "2. Hours")] {
                            button {
                                key: "{name}",
                                class: "step",
                                "aria-current": if step == to { Some("step") } else { None },
                                onclick: move |_| if step != to { import.go(to) },
                                "{name}"
                            }
                        }
                    }
                    span { class: "fill" }
                    button { class: "btn", onclick: move |_| leave(), "Not now" }
                }
                match step {
                    Step::Games => rsx! { GamesStep {} },
                    Step::Hours => rsx! { HoursStep {} },
                }
            }
            section { class: "pickbar", "aria-label": if step == Step::Games { "Checked games" } else { "Finish" },
                div { class: "imp-bar",
                    match step {
                        Step::Games => rsx! { GamesBar {} },
                        Step::Hours => rsx! { HoursBar { finish } },
                    }
                }
            }
        }
    }
}

// ---- 1. Games ----

pub fn title(frame: Frame, text: &str) -> Element {
    match frame {
        Frame::Page => rsx! { h2 { class: "imp-title", "{text}" } },
        Frame::Guide => rsx! { super::guide::Heading { text } },
    }
}

#[component]
pub fn GamesStep() -> Element {
    let mut import = use_context::<Import>();
    let (link, library) = (import.link(), import.library());
    let shown = import.shown();
    let show_here = (import.show_here)();
    let here = library.here.len();
    let empty = if link.new.is_empty() { "Every game on your Steam account is already here." } else { "Nothing here with that name." };
    let count = if link.new.is_empty() { "All here".to_string() } else { format!("{} not here yet", count_text(shown.len())) };

    rsx! {
        {title(import.frame, "Which Steam games do you want here?")}
        p { class: "soft g-lead", "Check the ones for your shelves and leave the rest. Nothing is added until the end." }
        div { class: "imp-tools",
            label { class: "add-field",
                span { class: "add-icon", {super::icon_search()} }
                FindField {}
            }
            div { class: "row", role: "group", "aria-label": "Show",
                for (choice, name) in [(Show::All, "All"), (Show::Played, "Played"), (Show::NeverPlayed, "Never played")] {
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
                for index in shown {
                    Tile { key: "{index}", index }
                }
                if show_here {
                    for game in library.here.iter().cloned() {
                        div { key: "here-{game.id}", class: "add-item imp-item here",
                            div { class: "add-stand",
                                GameBox {
                                    game: game.clone(),
                                    height: 176.0,
                                    spot: Spot { index: 0, front: true, flip: false },
                                    kind: SpineHours::Mine,
                                    margin: 0.0,
                                    drag: false,
                                    sample: true,
                                }
                            }
                            div { class: "add-name", "{game.title}" }
                            div { class: "imp-under", div { class: "soft add-note", "On your shelves" } }
                        }
                    }
                }
            }
            if import.frame == Frame::Page || here > 0 {
                div { class: "slab add-slab",
                    span { "{count}" }
                    if here > 0 {
                        button { class: "btn plain", "aria-pressed": "{show_here}", onclick: move |_| import.show_here.toggle(),
                            if show_here { "Hide the {here} already here" } else { "Show the {here} already here" }
                        }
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
            "aria-label": "Search your Steam games",
            placeholder: "Search your Steam games",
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
                let link = import.link();
                let mut picks = import.picks.write();
                for i in &shown {
                    if all {
                        picks.remove(i);
                    } else {
                        picks.entry(*i).or_insert_with(|| steam::first_place(link.new[*i].minutes));
                    }
                }
            },
            if all { "Uncheck all {n}" } else if n > 0 { "Check all {n}" } else { "Check all" }
        }
    }
}

/// One game to pick. Only redrawn when its own check changes, so a library of
/// hundreds stays quick.
#[component]
fn Tile(index: usize) -> Element {
    let state = use_context::<AppState>();
    let mut import = use_context::<Import>();
    let place = use_memo(move || import.picks.read().get(&index).copied());
    let link = import.link();
    let found = &link.new[index];
    let hours = steam::hours(found.minutes);
    let title = found.game.title.clone();
    let mut note = hours.map_or("Never played".to_string(), hours_words);
    if found.wished.is_some() {
        note = format!("{note}, on your wishlist");
    } else if found.game.igdb_id.is_none() {
        note = "Not a game in IGDB".to_string();
    }
    // Its own number, away from the ids of real games. The color is only for
    // here: once added, it gets one the way every game does.
    let mut color = use_signal(|| None::<String>);
    let game = Game { id: -found.appid, cover_color: color(), ..stand_in(&found.game) };
    let url = found.game.cover_url.clone();
    let find_color = move |()| {
        let Some(url) = url.clone().filter(|_| color.peek().is_none()) else { return };
        let cache = covers::cache_dir(&state.config.peek().data_folder());
        spawn(async move {
            let choices = tokio::task::spawn_blocking(move || covers::color_choices(&url, &cache)).await;
            color.set(choices.ok().and_then(|list| list.into_iter().next()));
        });
    };

    rsx! {
        div { class: "add-item imp-item",
            div { class: "add-stand",
                GameBox {
                    game,
                    height: if import.frame == Frame::Guide { 160.0 } else { 176.0 },
                    spot: Spot { index: 0, front: true, flip: false },
                    hours: hours.filter(|_| !state.config.read().hide_hours),
                    kind: SpineHours::Mine,
                    margin: 0.0,
                    drag: false,
                    checked: place().is_some(),
                    on_pick: move |_| import.toggle(index),
                    on_cover: find_color,
                }
            }
            div { class: "add-name", "{title}" }
            div { class: "imp-under",
                if let Some(place) = place() {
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
                } else {
                    div { class: "soft add-note", "{note}" }
                }
            }
        }
    }
}

#[component]
fn GamesBar() -> Element {
    let import = use_context::<Import>();
    let n = import.picks.read().len();
    rsx! {
        h2 { role: "status", "{checked_text(n)}" }
        if n > 0 {
            div { class: "f",
                if n == 1 { "Put it in" } else { "Put all of them in" }
                PutAll {}
            }
        } else {
            span { class: "fill" }
        }
        button { class: "btn pri lg", onclick: move |_| import.go(Step::Hours), if n > 0 { "Next: hours" } else { "Skip to hours" } }
    }
}

/// The same in the guide's own bar.
#[component]
pub fn GuidePut() -> Element {
    let n = use_context::<Import>().picks.read().len();
    rsx! {
        div { class: "g-put",
            b { role: "status", "{checked_text(n)}" }
            if n > 0 {
                span { class: "soft", if n == 1 { "Put it in" } else { "Put all in" } }
                PutAll {}
            }
        }
    }
}

fn checked_text(n: usize) -> String {
    if n > 0 { format!("{} checked", count_text(n)) } else { "No games checked".to_string() }
}

/// Sends every checked game to one place.
#[component]
fn PutAll() -> Element {
    let mut import = use_context::<Import>();
    // Where all of them go, if that's one place.
    let same = {
        let picks = import.picks.read();
        picks.values().next().copied().filter(|st| picks.values().all(|x| x == st))
    };
    rsx! {
        div { class: "row", role: "group", "aria-label": "Put all in",
            for st in PLACES {
                button {
                    key: "{st}",
                    class: if same == Some(st) { "btn on" } else { "btn" },
                    "aria-pressed": if same == Some(st) { "true" } else { "false" },
                    onclick: move |_| import.picks.write().values_mut().for_each(|x| *x = st),
                    "{st.label()}"
                }
            }
        }
    }
}

// ---- 2. Hours ----

#[component]
pub fn HoursStep() -> Element {
    let mut import = use_context::<Import>();
    let (link, library) = (import.link(), import.library());
    let fresh: Vec<(usize, Status, f64)> =
        import.picked().into_iter().filter_map(|(i, st)| Some((i, st, steam::hours(link.new[i].minutes)?))).collect();
    let total = fresh.len() + library.blanks.len();
    let heading = if total > 0 { format!("Steam has hours for {}", count_text(total)) } else { "No hours to fill in".to_string() };
    let about = if total > 0 {
        "Steam counts all the time a game was open, so switch off any that look wrong. The rest keep up with Steam as you play."
    } else {
        "Nothing is missing hours that Steam has."
    };

    rsx! {
        {title(import.frame, &heading)}
        p { class: "soft g-lead", "{about}" }
        if !fresh.is_empty() {
            if import.frame == Frame::Page || !library.blanks.is_empty() {
                h3 { "Games you just picked" }
            }
            ul { class: "fill-list",
                for (index, status, hours) in fresh.iter().copied() {
                    HoursRow {
                        key: "{index}",
                        game: stand_in(&link.new[index].game),
                        note: "Goes to {status.label()}",
                        hours,
                        on: !import.off_new.read().contains(&index),
                        onclick: move |_| {
                            let mut off = import.off_new.write();
                            if !off.remove(&index) {
                                off.insert(index);
                            }
                        },
                    }
                }
            }
        }
        if !library.blanks.is_empty() {
            h3 { if fresh.is_empty() { "Fill these in" } else { "Already here, with no hours yet" } }
            ul { class: "fill-list",
                for (game, hours) in library.blanks.iter().cloned() {
                    {
                        let id = game.id;
                        rsx! {
                            HoursRow {
                                key: "{id}",
                                note: if game.status == Status::Playing { "Playing now" } else { "" },
                                game,
                                hours,
                                on: !import.off_here.read().contains(&id),
                                onclick: move |_| {
                                    let mut off = import.off_here.write();
                                    if !off.remove(&id) {
                                        off.insert(id);
                                    }
                                },
                            }
                        }
                    }
                }
            }
        }
        if !library.typed.is_empty() {
            h3 { "You typed these, so they stay" }
            ul { class: "fill-list",
                for (game, hours) in library.typed.iter() {
                    li { key: "{game.id}", class: "fill-row",
                        {art(game)}
                        span { "{game.title}" small { class: "soft", "Steam says {hours_words(*hours)}" } }
                        strong { "{hours_text(game.hours.unwrap_or_default())}" }
                    }
                }
            }
        }
        if !library.unsure.is_empty() {
            h3 { "No sure match" }
            ul { class: "fill-list",
                for game in library.unsure.iter() {
                    li { key: "{game.id}", class: "fill-row",
                        {art(game)}
                        span { "{game.title}" small { class: "soft", "Left alone. You can pick its Steam game under Edit." } }
                    }
                }
            }
        }
    }
}

#[component]
fn HoursRow(game: Game, note: String, hours: f64, on: bool, onclick: EventHandler<MouseEvent>) -> Element {
    rsx! {
        li {
            button {
                class: "fill-row",
                role: "switch",
                "aria-checked": if on { "true" } else { "false" },
                onclick: move |e| onclick.call(e),
                {art(&game)}
                span { "{game.title}"
                    if !note.is_empty() {
                        small { class: "soft", "{note}" }
                    }
                }
                strong { "{hours_text(hours)}" }
                span { class: if on { "track on" } else { "track" }, "aria-hidden": "true", span { class: "knob" } }
            }
        }
    }
}

fn art(game: &Game) -> Element {
    match &game.cover_url {
        Some(url) => rsx! { img { src: covers::screen_src(url), alt: "", loading: "lazy" } },
        None => rsx! { span { class: "fill-art", style: "background: {color_of(game)}" } },
    }
}

#[component]
fn HoursBar(finish: EventHandler<()>) -> Element {
    let import = use_context::<Import>();
    let n = import.picks.read().len();
    let saving = (import.saving)();
    let text = import.last_button();
    rsx! {
        h2 { if n > 0 { "{count_text(n)} to add" } else { "No games to add" } }
        span { class: "fill" }
        button { class: "btn plain lg", disabled: saving, onclick: move |_| import.go(Step::Games), "Back" }
        button { class: "btn pri lg", disabled: saving, onclick: move |_| finish.call(()), "{text}" }
    }
}
