//! The first launch guide: a few choices, bringing in games from Backloggd and
//! Steam, and a summary. Every choice is saved as it's made, so closing it
//! midway loses nothing, and everything can be changed in Settings later.

use std::sync::LazyLock;

use base64::Engine;
use dioxus::prelude::*;

use super::backloggd::{CheckStep, CopyStep, use_import};
use super::cabinet::count_text;
use super::import::{Frame, FinishedStep, GamesStep, GuideChecked, GuideFinished, HoursStep, Import, Outcome};
use super::{AppState, icon_out, Modal, Rank, Rating, View, settings};
use crate::config::RatingDisplay;
use crate::cover_color;
use crate::db::MyPlatform;
use crate::platforms::{COMMON, badge_color, everyday_name};
use crate::shelf;
use crate::steam;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Welcome,
    Ratings,
    Platforms,
    /// Whether they use it at all.
    BackloggdAsk,
    /// Copying the pages.
    Backloggd,
    BackloggdCheck,
    /// Linking the account.
    Steam,
    SteamGames,
    SteamFinished,
    SteamHours,
    Done,
}

impl Step {
    fn is_backloggd(self) -> bool {
        matches!(self, Step::BackloggdAsk | Step::Backloggd | Step::BackloggdCheck)
    }

    fn is_steam(self) -> bool {
        matches!(self, Step::Steam | Step::SteamGames | Step::SteamFinished | Step::SteamHours)
    }
}

/// The guide while it's open.
#[derive(Clone, Copy)]
struct Guide {
    step: Signal<Step>,
    /// Steps that were left, so their boxes are filled in.
    seen: Signal<Vec<Step>>,
    /// How many games came in from Backloggd so far.
    backloggd: Signal<usize>,
    /// What came in from Steam so far.
    steam: Signal<Outcome>,
}

impl Guide {
    fn go(mut self, step: Step) {
        let now = *self.step.peek();
        if !self.seen.peek().contains(&now) {
            self.seen.write().push(now);
        }
        self.step.set(step);
        document::eval("document.querySelector('.g-ov')?.scrollTo(0, 0)");
    }

    /// The Steam step, past linking once that's done.
    fn go_steam(self, import: Import) {
        self.go(if import.is_open() { Step::SteamGames } else { Step::Steam });
    }

    /// The Backloggd step, past the question once games were copied.
    fn go_backloggd(self, ratings: super::backloggd::Import) {
        let copied = ratings.count() + (self.backloggd)() > 0;
        self.go(if copied { Step::Backloggd } else { Step::BackloggdAsk });
    }

    /// Adds what was checked, before going on to Steam.
    fn add_ratings(mut self, state: AppState, ratings: super::backloggd::Import, import: Import) {
        spawn(async move {
            let Some(added) = ratings.save(state).await else { return };
            *self.backloggd.write() += added.count;
            import.recheck(state);
            self.after_ratings(state, import);
        });
    }

    fn after_ratings(self, state: AppState, import: Import) {
        if plays_on_pc(state) { self.go_steam(import) } else { self.go(Step::Done) }
    }

    /// Adds the picked games, then goes to the summary.
    fn add_games(mut self, state: AppState, import: Import) {
        spawn(async move {
            let Some(done) = import.save(state).await else { return };
            import.recheck(state);
            let before = *self.steam.peek();
            self.steam.set(before.and(done));
            self.go(Step::Done);
        });
    }
}

/// Whether this is someone new: no keys were ever typed in and nothing is on
/// the shelves. Platforms don't count, as they could be from a guide that was
/// closed midway.
pub fn is_wanted(state: AppState) -> bool {
    let config = state.config.peek();
    !config.platforms_asked && !config.has_igdb_credentials() && state.db().all().is_ok_and(|g| g.is_empty())
}

fn plays_on_pc(state: AppState) -> bool {
    state.platforms().list.iter().any(|t| t.platform.igdb_id == steam::PC)
}

/// Closes the guide for good.
fn end(mut state: AppState, next: Option<Modal>) {
    state.change_config(|c| c.platforms_asked = true);
    state.view.set(View::Rankings);
    state.modal.set(next);
    state.refresh();
}

#[component]
pub fn FirstLaunch() -> Element {
    let state = use_context::<AppState>();
    let guide = use_context_provider(|| Guide {
        step: Signal::new(Step::Welcome),
        seen: Signal::new(Vec::new()),
        backloggd: Signal::new(0),
        steam: Signal::new(Outcome::default()),
    });
    let import = use_context_provider(Import::in_guide);
    let ratings = use_import(Frame::Guide);
    let step = (guide.step)();

    rsx! {
        div {
            class: "ov g-ov",
            tabindex: "-1",
            role: "dialog",
            "aria-modal": "true",
            "aria-label": "Set up Game Tracker",
            div { class: "g",
                header { class: "g-top",
                    strong { class: "brand", "Game Tracker" }
                    if step != Step::Done {
                        button { class: "btn plain", disabled: (import.saving)() || (ratings.saving)(), onclick: move |_| end(state, None), "Skip setup" }
                    }
                }
                div { class: "g-main",
                    match step {
                        Step::Welcome => rsx! { Welcome {} },
                        Step::Ratings => rsx! { Ratings {} },
                        Step::Platforms => rsx! { PickPlatforms {} },
                        Step::BackloggdAsk => rsx! { AskBackloggd {} },
                        Step::Backloggd => rsx! { CopyRatings {} },
                        Step::BackloggdCheck => rsx! { div { key: "{step:?}", class: "g-step wide", CheckStep {} } },
                        Step::Steam => rsx! { LinkSteam {} },
                        Step::SteamGames | Step::SteamFinished | Step::SteamHours => rsx! { PickSteam {} },
                        Step::Done => rsx! { Done {} },
                    }
                }
                if step != Step::Welcome {
                    Foot {}
                }
            }
        }
    }
}

/// A step's heading. Takes the focus, so the next Tab starts from here and
/// screen readers say where you are.
#[component]
pub fn Heading(text: String) -> Element {
    rsx! {
        h1 { tabindex: "-1", onmounted: |e| async move { let _ = e.set_focus(true).await; }, "{text}" }
    }
}

// ---- The steps ----

#[component]
fn Welcome() -> Element {
    let state = use_context::<AppState>();
    let guide = use_context::<Guide>();
    let restore = move |_| {
        spawn(async move {
            if settings::restore_backup(state).await.is_some() {
                end(state, None);
                state.notify("Your games are back");
            }
        });
    };
    rsx! {
        div { class: "g-step g-hello",
            div { class: "g-hero", "aria-hidden": "true",
                div { class: "line",
                    for (i, drawn) in DRAWN.iter().enumerate() {
                        DrawnBox { key: "{i}", drawn: *drawn, height: 160.0, hours: true, delay: i * 70 }
                    }
                }
                div { class: "strip" }
            }
            Heading { text: "Let’s set up your shelves" }
            p { class: "soft g-lead", "Pick how your games look and what you play on, then bring in games you’ve already played. You can skip any of it, and change it all later in Settings." }
            div { class: "row", style: "margin-top: 30px; justify-content: center",
                button { class: "btn pri lg", onclick: move |_| guide.go(Step::Ratings), "Get started" }
                button { class: "btn plain lg", onclick: restore, "I have a backup" }
            }
        }
    }
}

const RATINGS: [(RatingDisplay, &str); 3] = [(RatingDisplay::OutOfTen, "1 to 10"), (RatingDisplay::Stars, "Stars"), (RatingDisplay::Ranks, "Ranks")];

fn rating_name(display: RatingDisplay) -> &'static str {
    RATINGS.iter().find(|(d, _)| *d == display).map_or("", |(_, name)| name)
}

#[component]
fn Ratings() -> Element {
    let state = use_context::<AppState>();
    let display = state.rating_display();
    let hours = !state.config.read().hide_hours;
    let label_size = if display == RatingDisplay::OutOfTen { "font-size: 32px" } else { "" };
    rsx! {
        div { class: "g-step",
            Heading { text: "How do you like to rate games?" }
            p { class: "soft g-lead", "Every score is saved as 1 to 10, so you can switch any time and lose nothing." }
            div { class: "g-two",
                div {
                    div { role: "group", "aria-label": "Show ratings as",
                        for (choice, name) in RATINGS {
                            button {
                                key: "{name}",
                                class: if display == choice { "g-choice on" } else { "g-choice" },
                                "aria-pressed": if display == choice { "true" } else { "false" },
                                onclick: move |_| state.change_config(|c| c.rating_display = choice),
                                "{name}"
                                span { class: "g-eg",
                                    match choice {
                                        RatingDisplay::Ranks => rsx! { Rank { score: 8, big: false } },
                                        _ => rsx! { Rating { rating: 8, display: choice, star: 24 } },
                                    }
                                }
                            }
                        }
                    }
                    div { class: "g-opt",
                        button {
                            class: "opt",
                            role: "switch",
                            "aria-checked": if hours { "true" } else { "false" },
                            onclick: move |_| state.change_config(|c| c.hide_hours = !c.hide_hours),
                            span {
                                b { "Hours" }
                                span { class: "soft", "Show how long each game took." }
                            }
                            span { class: if hours { "track on" } else { "track" }, "aria-hidden": "true", span { class: "knob" } }
                        }
                    }
                }
                div {
                    div { class: "sample",
                        div { class: "line", "aria-hidden": "true",
                            for (i, drawn) in DRAWN.iter().take(4).enumerate() {
                                DrawnBox { key: "{i}", drawn: *drawn, height: 110.0, hours, delay: 0 }
                            }
                        }
                        div { class: "slab", style: "background: linear-gradient(#5c63d638, #5c63d614), #ffffff17; --lip: #ffffff80",
                            b { style: "{label_size}", Rating { rating: 8, display, star: 24 } }
                            span { if hours { "4 games, 135 hours" } else { "4 games" } }
                        }
                    }
                    if display == RatingDisplay::Ranks {
                        ol { class: "g-ranks",
                            for score in 1..=10 {
                                li { key: "{score}",
                                    Rank { score, big: false }
                                    "{crate::ranks::name(score)}"
                                    span { class: "soft", "{score}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn PickPlatforms() -> Element {
    let state = use_context::<AppState>();
    let mut chosen = use_signal(|| state.check(state.db().my_platforms()).unwrap_or_default());
    let tiles: Vec<(MyPlatform, &str)> = COMMON
        .iter()
        .map(|b| {
            let platform = MyPlatform { igdb_id: b.igdb_id, name: b.name.into(), abbreviation: b.abbreviation.into(), used_to_own: false };
            (platform, b.note)
        })
        .collect();
    let mut toggle = move |platform: MyPlatform| {
        let mut list = chosen();
        match list.iter().position(|p| p.igdb_id == platform.igdb_id) {
            Some(i) => {
                list.remove(i);
            }
            None => list.push(platform),
        }
        if state.check(state.db().save_my_platforms(&list)).is_some() {
            chosen.set(list);
            state.refresh();
        }
    };
    rsx! {
        div { class: "g-step",
            Heading { text: "What do you play on?" }
            p { class: "soft g-lead", "Pick everything you own. You’ll choose from these when you add a game." }
            div { class: "tiles", role: "group", "aria-label": "Your platforms",
                for (platform, note) in tiles {
                    {
                        let on = chosen.read().iter().any(|p| p.igdb_id == platform.igdb_id);
                        let name = everyday_name(&platform);
                        let note = if note == name { "" } else { note };
                        rsx! {
                            button {
                                key: "{platform.igdb_id}",
                                class: if on { "tile on" } else { "tile" },
                                "aria-pressed": if on { "true" } else { "false" },
                                onclick: move |_| toggle(platform.clone()),
                                b { "{name}" }
                                span { "{note}" }
                            }
                        }
                    }
                }
            }
            p { class: "soft", "Looking for something older, or a console you’ve sold? You can add those later in Settings." }
        }
    }
}

#[component]
fn AskBackloggd() -> Element {
    let state = use_context::<AppState>();
    let guide = use_context::<Guide>();
    let import = use_context::<Import>();
    rsx! {
        div { class: "g-step",
            Heading { text: "Do you use Backloggd?" }
            p { class: "soft g-lead", "It’s a website for rating games. If you’ve never used it, skip this step." }
            div { class: "g-ask",
                button { class: "btn pri lg", onclick: move |_| guide.after_ratings(state, import), "No, skip this step" }
                button { class: "btn lg", onclick: move |_| guide.go(Step::Backloggd), "Yes, bring my ratings" }
            }
        }
    }
}

#[component]
fn CopyRatings() -> Element {
    rsx! { div { class: "g-step", CopyStep {} } }
}

#[component]
fn LinkSteam() -> Element {
    rsx! {
        div { class: "g-step",
            Heading { text: "Do you play on Steam?" }
            p { class: "soft g-lead", "Link your account to pick games for your shelves and fill in their hours. The key stays on this computer, and your profile can stay private." }
            div { class: "g-two how",
                div {
                    h2 { class: "g-helptitle", "First, get your key and link" }
                    super::steam::KeySteps {}
                }
                div {
                    h2 { class: "g-helptitle", "Then paste them here" }
                    SteamKeys {}
                }
            }
        }
    }
}

/// What went wrong, moved into view: in a small window it would be under the
/// bar along the bottom.
#[component]
fn Problem(problem: String) -> Element {
    rsx! {
        span {
            class: "bad-text",
            onmounted: |_| { document::eval("document.querySelector('.g .bad-text')?.scrollIntoView({ block: 'nearest' })"); },
            "{problem}"
        }
    }
}

/// The fields are never redrawn, because a redraw while typing puts the old
/// text back. What depends on them is in `SaveAndLink`.
#[component]
fn SteamKeys() -> Element {
    let mut key = use_signal(String::new);
    let mut profile = use_signal(String::new);
    rsx! {
        div { style: "display: grid; gap: 18px",
            label { class: "f", "Steam Web API key"
                input { r#type: "password", autocomplete: "off", oninput: move |e| key.set(e.value()) }
            }
            label { class: "f", "Your Steam profile link"
                input { autocomplete: "off", spellcheck: "false", placeholder: "steamcommunity.com/id/you", oninput: move |e| profile.set(e.value()) }
            }
            SaveAndLink { steam_key: key, profile }
        }
    }
}

#[component]
fn SaveAndLink(steam_key: Signal<String>, profile: Signal<String>) -> Element {
    let state = use_context::<AppState>();
    let guide = use_context::<Guide>();
    let import = use_context::<Import>();
    let mut busy = use_signal(|| false);
    let mut problem = use_signal(|| None::<String>);
    let missing = steam_key.read().trim().is_empty() || profile.read().trim().is_empty();
    let link = move |_| {
        if busy() {
            return;
        }
        busy.set(true);
        problem.set(None);
        // Tied to this page, so leaving it while Steam answers calls it off.
        spawn(async move {
            let found = steam::link(steam_key.peek().clone(), profile.peek().clone(), state.credentials(), state.db()).await;
            busy.set(false);
            match found {
                Ok(link) => {
                    import.open(state, link);
                    guide.go(Step::SteamGames);
                }
                Err(e) if e.starts_with(steam::NO_MATCHES) => problem.set(Some(format!("{e} You can link Steam later in Settings."))),
                Err(e) => problem.set(Some(e)),
            }
        });
    };
    rsx! {
        div { class: "row",
            button { class: "btn pri", disabled: missing || busy(), onclick: link, if busy() { "Linking…" } else { "Save and link" } }
            span { role: "status",
                if let Some(problem) = problem() {
                    Problem { problem }
                }
            }
        }
    }
}

/// The import's three steps, with the guide's own bar below.
#[component]
fn PickSteam() -> Element {
    let guide = use_context::<Guide>();
    let import = use_context::<Import>();
    let step = (guide.step)();
    rsx! {
        div { key: "{step:?}", class: "g-step wide",
            nav { class: "g-tabs", "aria-label": "Steam steps",
                button {
                    class: "step",
                    "aria-current": if step == Step::SteamGames { Some("step") } else { None },
                    onclick: move |_| if step != Step::SteamGames { guide.go(Step::SteamGames) },
                    "1. Games"
                }
                button {
                    class: "step",
                    "aria-current": if step == Step::SteamFinished { Some("step") } else { None },
                    disabled: !import.has_played(),
                    onclick: move |_| if step != Step::SteamFinished { guide.go(Step::SteamFinished) },
                    "2. Finished"
                }
                button {
                    class: "step",
                    "aria-current": if step == Step::SteamHours { Some("step") } else { None },
                    disabled: !import.has_hours(),
                    onclick: move |_| if step != Step::SteamHours { guide.go(Step::SteamHours) },
                    "3. Hours"
                }
            }
            match step {
                Step::SteamGames => rsx! { GamesStep {} },
                Step::SteamFinished => rsx! { FinishedStep {} },
                _ => rsx! { HoursStep {} },
            }
        }
    }
}

#[component]
fn Done() -> Element {
    let state = use_context::<AppState>();
    let guide = use_context::<Guide>();
    let import = use_context::<Import>();
    let display = state.rating_display();
    let platforms: Vec<MyPlatform> = state.platforms().list.into_iter().map(|t| t.platform).collect();
    let none = platforms.is_empty();
    let linked = import.is_open();
    let outcome = (guide.steam)();
    let Outcome { added, filled, .. } = outcome;
    let rated = (guide.backloggd)();
    let steam = match (added, filled) {
        (0, m) if m > 0 => format!("Hours filled in for {}", count_text(m)),
        (0, _) if linked => "Linked, no games added".to_string(),
        (0, _) => "Not linked".to_string(),
        _ => outcome.added_text(),
    };
    rsx! {
        div { class: "g-step", style: "max-width: 900px",
            Heading { text: "Your shelves are ready" }
            p { class: "soft g-lead", "You can change any of this in Settings, the gear at the top right." }
            dl { class: "g-list",
                div { class: "g-row",
                    dt { "Ratings" }
                    dd {
                        if display == RatingDisplay::Ranks {
                            Rank { score: 8, big: false }
                        }
                        "{rating_name(display)}"
                    }
                    button { class: "btn plain", "aria-label": "Change ratings", onclick: move |_| guide.go(Step::Ratings), "Change" }
                }
                div { class: "g-row",
                    dt { "Platforms" }
                    dd {
                        if none {
                            span { class: "soft", "None picked yet" }
                        } else {
                            ul { class: "plats",
                                for p in platforms {
                                    li { key: "{p.igdb_id}", class: "plat", style: "--c: {badge_color(&p)}", "{everyday_name(&p)}" }
                                }
                            }
                        }
                    }
                    button { class: "btn plain", "aria-label": "Change platforms", onclick: move |_| guide.go(Step::Platforms),
                        if none { "Pick some" } else { "Change" }
                    }
                }
                div { class: "g-row",
                    dt { "Backloggd" }
                    dd {
                        if rated > 0 {
                            "{count_text(rated)} added"
                        } else {
                            span { class: "soft", "No games brought over" }
                        }
                    }
                    if rated == 0 {
                        button { class: "btn", "aria-label": "Set up Backloggd", onclick: move |_| guide.go(Step::Backloggd), "Set up" }
                    }
                }
                if plays_on_pc(state) {
                    div { class: "g-row",
                        dt { "Steam" }
                        dd { "{steam}" }
                        if added == 0 {
                            button { class: "btn", "aria-label": if linked { "Pick Steam games" } else { "Set up Steam" }, onclick: move |_| guide.go_steam(import),
                                if linked { "Pick games" } else { "Set up" }
                            }
                        }
                    }
                }
            }
        }
    }
}

// ---- The shelf along the bottom ----

/// One box per step. It fills up as you go.
#[component]
fn Foot() -> Element {
    let state = use_context::<AppState>();
    let guide = use_context::<Guide>();
    let import = use_context::<Import>();
    let ratings = use_context::<super::backloggd::Import>();
    let step = (guide.step)();
    let linked = import.is_open();
    let pc = plays_on_pc(state);
    let picked = state.platforms().list.len();
    let checked = import.picks.read().len();
    let saving = (import.saving)() || (ratings.saving)();
    let steam = (guide.steam)();
    let (copied, rated, reading) = (ratings.count(), (guide.backloggd)(), (ratings.busy)());
    let to_add = ratings.picks.read().len();
    // The pages for one place share a box.
    let here = move |to: Step| to == step || (to == Step::Steam && step.is_steam()) || (to == Step::Backloggd && step.is_backloggd());
    let optional = |s: Step| matches!(s, Step::Backloggd | Step::Steam);
    let left = |s: Step| s != step && guide.seen.read().contains(&s);

    let mut boxes = vec![
        (Step::Ratings, "Ratings", 0, "#c98a12", left(Step::Ratings), rating_name(state.rating_display()).to_string()),
        (Step::Platforms, "Platforms", 1, "#c8474f", picked > 0 && left(Step::Platforms), format!("{picked} picked")),
        (Step::Backloggd, "Backloggd", 3, "#8a4fc0", copied + rated > 0, if copied > 0 { format!("{} read", count_text(copied)) } else { count_text(rated) }),
    ];
    if pc {
        let note = if steam.added > 0 { count_text(steam.added) } else { "Linked".to_string() };
        boxes.push((Step::Steam, "Steam", 2, "#2b8f86", linked, note));
    }
    // Going on would leave this one for later.
    let later = match step {
        Step::Platforms => picked == 0,
        Step::Steam => true,
        Step::SteamGames => checked == 0 && !import.has_hours(),
        Step::Backloggd => copied == 0,
        Step::BackloggdCheck => to_add == 0,
        _ => false,
    };
    let next = match step {
        Step::Done if steam.added + rated > 0 => "See your shelves".to_string(),
        Step::Done => "Add your first game".to_string(),
        Step::Steam => "Not now".to_string(),
        Step::Backloggd if copied > 0 => "Next: check them".to_string(),
        Step::BackloggdCheck => ratings.last_button(),
        Step::SteamGames if import.has_played() => "Next: which you finished".to_string(),
        Step::SteamFinished => "Next: hours".to_string(),
        Step::SteamGames if import.has_hours() => if checked > 0 { "Next: hours" } else { "Skip to hours" }.to_string(),
        Step::SteamGames if checked > 0 => import.last_button(),
        Step::SteamHours => import.last_button(),
        _ if later => "Skip for now".to_string(),
        _ => "Next".to_string(),
    };
    let go_next = move |_| match step {
        Step::Welcome => guide.go(Step::Ratings),
        Step::Ratings => guide.go(Step::Platforms),
        Step::Platforms => guide.go_backloggd(ratings),
        // It has its own two buttons, and no Next.
        Step::BackloggdAsk => {}
        Step::Steam => guide.go(Step::Done),
        Step::Backloggd if copied > 0 => guide.go(Step::BackloggdCheck),
        Step::BackloggdCheck if to_add > 0 => guide.add_ratings(state, ratings, import),
        Step::Backloggd | Step::BackloggdCheck => guide.after_ratings(state, import),
        Step::SteamGames if import.has_played() => guide.go(Step::SteamFinished),
        Step::SteamFinished => guide.go(Step::SteamHours),
        Step::SteamGames if import.has_hours() => guide.go(Step::SteamHours),
        Step::SteamGames if checked == 0 => guide.go(Step::Done),
        Step::SteamGames | Step::SteamHours => guide.add_games(state, import),
        Step::Done if rated > 0 => end(state, None),
        Step::Done if steam.added > 0 => {
            end(state, None);
            steam.show(state);
        }
        Step::Done => end(state, Some(Modal::Add)),
    };
    let go_back = move |_| match step {
        Step::Welcome | Step::Ratings => guide.go(Step::Welcome),
        Step::Platforms => guide.go(Step::Ratings),
        Step::Done if pc => guide.go_steam(import),
        Step::BackloggdAsk => guide.go(Step::Platforms),
        Step::Backloggd => guide.go(Step::BackloggdAsk),
        Step::BackloggdCheck => guide.go(Step::Backloggd),
        Step::Steam | Step::SteamGames | Step::Done => guide.go_backloggd(ratings),
        Step::SteamHours if import.has_played() => guide.go(Step::SteamFinished),
        Step::SteamFinished | Step::SteamHours => guide.go(Step::SteamGames),
    };
    let hint = match step {
        Step::Done => "",
        Step::BackloggdAsk | Step::Backloggd => "You can also do this later in Settings.",
        Step::BackloggdCheck | Step::SteamHours => "Nothing is added until you press the last button.",
        _ => "You can change this later in Settings.",
    };

    rsx! {
        footer { class: "g-foot",
            nav { class: "g-boxes", "aria-label": "Setup steps",
                for (to, name, icon, color, done, note) in boxes {
                    button {
                        key: "{name}",
                        class: match (done, here(to)) {
                            (true, true) => "g-box done now-on",
                            (true, false) => "g-box done",
                            (false, true) => "g-box now-on",
                            (false, false) => "g-box todo",
                        },
                        "aria-label": if done { "{name}, {note}" } else if optional(to) { "{name}, optional" } else { "{name}" },
                        "aria-current": if here(to) { Some("step") } else { None },
                        disabled: saving,
                        onclick: move |_| match to {
                            _ if here(to) => {}
                            Step::Steam => guide.go_steam(import),
                            Step::Backloggd => guide.go_backloggd(ratings),
                            _ => guide.go(to),
                        },
                        span { class: "g-face", "aria-hidden": "true",
                            span { class: "sp", style: "background-color: {color}" }
                            span { class: "cv", img { src: "{ICONS[icon]}", alt: "" } }
                        }
                        span { "{name}"
                            if done {
                                small { "{note}" }
                            } else if optional(to) {
                                small { "Optional" }
                            }
                        }
                    }
                }
            }
            div { class: "slab g-slab",
                match step {
                    Step::SteamGames => rsx! { GuideChecked {} },
                    Step::SteamFinished => rsx! { GuideFinished {} },
                    _ => rsx! { span { class: "soft", "{hint}" } },
                }
                button { class: "btn plain lg", disabled: saving, onclick: go_back, "Back" }
                if step != Step::BackloggdAsk {
                    button { class: if later { "btn lg" } else { "btn pri lg" }, disabled: saving || (reading && step == Step::Backloggd), onclick: go_next, "{next}" }
                }
            }
        }
    }
}

// ---- Getting keys from Twitch ----

const TWITCH_SECURITY: &str = "https://www.twitch.tv/settings/security";
const TWITCH_FORM: &str = "https://dev.twitch.tv/console/apps/create";
const REDIRECT: &str = "https://localhost";

/// Twitch wants a name nobody else has used.
fn made_up_name() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut n = std::collections::hash_map::RandomState::new().build_hasher().finish();
    let mut name = String::from("game-shelf-");
    for _ in 0..4 {
        name.push(b"abcdefghjkmnpqrstuvwxyz23456789"[(n % 31) as usize] as char);
        n /= 31;
    }
    name
}

/// The way to a pair of keys, in three parts with one open at a time. The
/// fields for them are above it, in Settings.
#[component]
pub fn TwitchSteps() -> Element {
    let mut part = use_signal(|| 1);
    let name = use_signal(made_up_name);
    let head = move |n: i32, text: &'static str| {
        let class = match part() {
            now if now == n => "g-num on",
            now if now > n => "g-num ok",
            _ => "g-num",
        };
        rsx! {
            button { class: "g-parthead", "aria-expanded": if part() == n { "true" } else { "false" }, onclick: move |_| part.set(n),
                span { class,
                    if part() > n { {icon_check()} } else { "{n}" }
                }
                "{text}"
            }
        }
    };
    rsx! {
        div { class: "g-parts",
            section { class: "g-part",
                {head(1, "Get your Twitch account ready")}
                if part() == 1 {
                    div { class: "g-body",
                        p { "Sign in to Twitch, or make a free account. Then turn on two-factor authentication, because Twitch won’t give you a key without it. Have your phone nearby." }
                        div { class: "row",
                            button { class: "btn", onclick: move |_| super::open_in_browser(TWITCH_SECURITY), "Open Twitch security settings" {icon_out()} }
                            button { class: "btn pri", onclick: move |_| part.set(2), "That’s done" }
                        }
                    }
                }
            }
            section { class: "g-part",
                {head(2, "Fill in Twitch’s form")}
                if part() == 2 {
                    div { class: "g-body",
                        p { "Twitch calls this registering an application. Open the form, copy these in, then press Create." }
                        dl { class: "g-form",
                            Field { name: "Name", value: name(), note: "Made up for you, since it has to be unique", copy: true }
                            Field { name: "OAuth Redirect URL", value: REDIRECT, note: "Press Add after pasting it", copy: true }
                            Field { name: "Category", value: "Application Integration", note: "", copy: false }
                            Field { name: "Client Type", value: "Confidential", note: "", copy: false }
                        }
                        div { class: "row",
                            button { class: "btn", onclick: move |_| super::open_in_browser(TWITCH_FORM), "Open Twitch’s form" {icon_out()} }
                            button { class: "btn pri", onclick: move |_| part.set(3), "That’s done" }
                        }
                    }
                }
            }
            section { class: "g-part",
                {head(3, "Paste your keys above")}
                if part() == 3 {
                    div { class: "g-body",
                        p { "Back on Twitch, press Manage next to your new application. Copy the Client ID, then press New Secret and copy that too." }
                    }
                }
            }
        }
    }
}

/// One line of Twitch's form.
#[component]
fn Field(name: String, value: String, note: String, copy: bool) -> Element {
    let state = use_context::<AppState>();
    let mut copied = use_signal(|| false);
    let text = value.clone();
    rsx! {
        div {
            div {
                dt { "{name}" }
                dd { "{value}"
                    if !note.is_empty() {
                        small { "{note}" }
                    }
                }
            }
            if copy {
                button {
                    class: "btn",
                    "aria-label": if copied() { "Copied {name}" } else { "Copy {name}" },
                    onclick: move |_| {
                        let result = arboard::Clipboard::new().and_then(|mut c| c.set_text(text.clone()));
                        if state.check(result.map_err(|e| format!("Couldn't copy that: {e}"))).is_some() {
                            copied.set(true);
                            spawn(async move {
                                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                                copied.set(false);
                            });
                        }
                    },
                    if copied() { "Copied" } else { "Copy" }
                }
            }
        }
    }
}

// ---- Pictures ----

fn picture(svg: &[u8]) -> String {
    format!("data:image/svg+xml;base64,{}", base64::engine::general_purpose::STANDARD.encode(svg))
}

/// What's on the boxes along the bottom, one per step.
static ICONS: LazyLock<[String; 4]> = LazyLock::new(|| {
    [
        picture(include_bytes!("../../assets/guide/step1.svg")),
        picture(include_bytes!("../../assets/guide/step2.svg")),
        picture(include_bytes!("../../assets/guide/step4.svg")),
        picture(include_bytes!("../../assets/guide/step5.svg")),
    ]
});

static ART: LazyLock<[String; 5]> = LazyLock::new(|| {
    [
        picture(include_bytes!("../../assets/guide/art1.svg")),
        picture(include_bytes!("../../assets/guide/art2.svg")),
        picture(include_bytes!("../../assets/guide/art3.svg")),
        picture(include_bytes!("../../assets/guide/art4.svg")),
        picture(include_bytes!("../../assets/guide/art6.svg")),
    ]
});

/// A made-up game, for a shelf that has none yet.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Drawn {
    art: usize,
    color: &'static str,
    hours: f64,
}

/// The first four add up to the 135 hours on the sample shelf.
const DRAWN: [Drawn; 5] = [
    Drawn { art: 0, color: "#5c63d6", hours: 24.0 },
    Drawn { art: 1, color: "#b3263e", hours: 61.0 },
    Drawn { art: 2, color: "#19b3a6", hours: 12.0 },
    Drawn { art: 3, color: "#f08a24", hours: 38.0 },
    Drawn { art: 4, color: "#7d45ba", hours: 9.0 },
];

#[component]
fn DrawnBox(drawn: Drawn, height: f64, hours: bool, delay: usize) -> Element {
    let (background, ink) = cover_color::spine(drawn.color);
    let spine = shelf::spine_width(hours.then_some(drawn.hours));
    rsx! {
        span { class: "k", style: "height: {height}px; animation-delay: {delay}ms",
            span { class: "sp", style: "width: {spine}px; background-color: {background}; color: {ink}",
                b { style: "font-size: 16px", if hours { "{drawn.hours} h" } }
            }
            span { class: "cv", style: "width: {shelf::cover_width(height)}px; height: 100%", img { src: "{ART[drawn.art]}", alt: "" } }
        }
    }
}

fn icon_check() -> Element {
    rsx! {
        svg { width: "17", height: "17", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "3.2", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true",
            path { d: "m5 13 5 5 9-11" }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fit_twitch() {
        let (a, b) = (made_up_name(), made_up_name());
        assert_ne!(a, b);
        assert_eq!(a.len(), "game-shelf-".len() + 4);
        assert!(a.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'));
    }

    #[test]
    fn the_sample_shelf_adds_up() {
        assert_eq!(DRAWN.iter().take(4).map(|d| d.hours).sum::<f64>(), 135.0);
    }
}
