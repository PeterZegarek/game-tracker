//! "Share image": the rankings as a picture, ready to copy or save.

use std::sync::Arc;

use base64::Engine;
use dioxus::prelude::*;

use super::AppState;
use super::years::Year;
use crate::share::{self, DEFAULT_TITLE, Packed};

/// Which switches a picture was drawn with: (Hours, Light strip).
type Look = (bool, bool);

struct Drawn {
    look: Look,
    picture: Packed,
    /// The preview as a data URL. Its title is shown as text on top.
    src: String,
}

#[component]
pub fn ShareImage() -> Element {
    let mut state = use_context::<AppState>();
    let mut drawn = use_signal(Vec::<Arc<Drawn>>::new);
    let mut failed = use_signal(|| None::<String>);
    // Starts from the app's Hours setting; changing it here only changes the picture.
    let mut hours_on = use_signal(|| !state.config.peek().hide_hours);
    // With a year picked on Rankings, it's that year's picture. Its title isn't kept.
    let year = use_hook(|| match *state.year.peek() {
        Year::In(year) => Some(year),
        _ => None,
    });
    let usual = use_hook(|| year.map_or(DEFAULT_TITLE.to_string(), |y| format!("My {y}")));
    let mut title = use_signal(|| if year.is_some() { String::new() } else { state.config.peek().share_title.clone() });
    let strip_on = state.config.read().share_light_strip;
    let look = (hours_on(), strip_on);

    // Off the UI thread and one at a time: the picture you see first, then the
    // other switch settings, so flipping a switch shows one that's ready.
    let ranked = use_hook(|| {
        let mut games = state.check(state.db().ranked()).unwrap_or_default();
        games.retain(|g| year.is_none() || g.year() == year);
        Arc::new(games)
    });
    // The first picture is on the page, so the spinner can go.
    let mut showing = use_signal(|| false);
    let for_drawing = ranked.clone();
    use_hook(move || {
        let ranked = for_drawing;
        let cache = crate::covers::cache_dir(&state.config.peek().data_folder());
        let display = state.config.peek().rating_display;
        spawn(async move {
            let covers = Arc::new(share::load_covers(&ranked, &cache).await);
            let date = chrono::Local::now().format("%b %-d, %Y").to_string();
            loop {
                let missing = |look: &Look| !drawn.peek().iter().any(|d| d.look == *look);
                let now = (*hours_on.peek(), state.config.peek().share_light_strip);
                let Some(look) = [now, (now.0, !now.1), (!now.0, now.1), (!now.0, !now.1)].into_iter().find(missing) else { break };
                let (ranked, covers, date) = (ranked.clone(), covers.clone(), date.clone());
                let result = tokio::task::spawn_blocking(move || {
                    let picture = share::render(&ranked, &covers, display, &date, look.0, look.1).pack()?;
                    let src = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&picture.preview));
                    Ok::<_, String>(Drawn { look, picture, src })
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);
                match result {
                    Ok(d) => drawn.write().push(Arc::new(d)),
                    Err(e) => {
                        failed.set(Some(e));
                        break;
                    }
                }
            }
        });
    });

    let keep_title = move || {
        if year.is_some() {
            return;
        }
        let text = title.peek().trim().to_string();
        let text = if text == DEFAULT_TITLE { String::new() } else { text };
        if text != state.config.peek().share_title {
            state.change_config(|c| c.share_title = text);
        }
    };
    let mut close = move || {
        keep_title();
        state.modal.set(None);
    };

    // The picture for the switches as they are now. Until it's drawn the
    // first one stays up.
    let shown = drawn.read().iter().find(|d| d.look == look).or(drawn.read().first()).cloned();
    let ratio = shown.as_ref().map_or_else(|| share::ratio(&ranked, state.config.peek().rating_display, look.0, look.1), |d| d.picture.ratio);

    // Copy and Save can be pressed early: they finish once their picture is drawn.
    let picture = move || async move {
        loop {
            if let Some(d) = drawn.peek().iter().find(|d| d.look == look) {
                return Ok(d.clone());
            }
            if let Some(e) = failed.peek().clone() {
                return Err(format!("Couldn't make the image: {e}"));
            }
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        }
    };

    // What's written on the picture.
    let words_now = {
        let usual = usual.clone();
        move || Some(title.peek().trim().to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| usual.clone())
    };

    let mut copying = use_signal(|| false);
    let words = words_now.clone();
    let copy = move |_| {
        if copying() {
            return;
        }
        copying.set(true);
        let words = words();
        spawn(async move {
            let image = match picture().await {
                Ok(d) => tokio::task::spawn_blocking(move || d.picture.titled(&words)).await.map_err(|e| e.to_string()).and_then(|r| r),
                Err(e) => Err(e),
            };
            if state.check(image.and_then(|image| share::copy_to_clipboard(&image))).is_some() {
                state.notify("Copied. Paste it anywhere.");
            }
            copying.set(false);
        });
    };

    let save = move |_| {
        let words = words_now();
        let folder = state.config.read().data_folder().join("exports");
        spawn(async move {
            let _ = std::fs::create_dir_all(&folder);
            let name = match year {
                Some(year) => format!("games-of-{year}.png"),
                None => format!("game-rankings-{}.png", chrono::Local::now().format("%Y-%m-%d")),
            };
            let Some(file) = rfd::AsyncFileDialog::new()
                .set_title("Save rankings image")
                .set_directory(&folder)
                .set_file_name(&name)
                .add_filter("PNG image", &["png"])
                .save_file()
                .await
            else {
                return;
            };
            let path = file.path().to_path_buf();
            let Some(d) = state.check(picture().await) else { return };
            let written = tokio::task::spawn_blocking(move || {
                std::fs::write(path, share::to_png(&d.picture.titled(&words)?)?).map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
            if state.check(written).is_some() {
                state.notify(format!("Saved to {}", file.path().display()));
            }
        });
    };

    // Two soft patches of light behind the page, in the colors of the best games.
    let glow = use_hook(|| {
        let color = |i: usize| {
            ranked.get(i.min(ranked.len().saturating_sub(1))).and_then(|g| g.cover_color.clone()).unwrap_or_else(|| crate::cover_color::NEUTRAL.to_string())
        };
        format!(
            "background: radial-gradient(ellipse 46% 62% at 22% 36%, {}a0, transparent), radial-gradient(ellipse 44% 62% at 52% 66%, {}90, transparent), #0f0e11",
            color(0),
            color(2)
        )
    });

    rsx! {
        dialog {
            class: "ov share-ov",
            style: "{glow}",
            tabindex: "-1",
            open: true,
            "aria-label": "Share your rankings",
            onkeydown: move |e| {
                if e.key() == Key::Escape {
                    close();
                }
            },
            div { class: "sheet share-sheet",
                div {
                    class: if showing() { "share-card ready" } else { "share-card" },
                    // Opens at its final size. The title on it is sized against its width.
                    style: "width: min(760px, calc((100vh - 96px) * {ratio:.5})); aspect-ratio: {ratio:.5}",
                    "aria-busy": if showing() || failed.read().is_some() { "false" } else { "true" },
                    if !showing() && failed.read().is_none() {
                        div { class: "spin", role: "img", "aria-label": "Making the image" }
                    }
                    if let Some(shown) = &shown {
                        // All of them are on the page, so a switch shows its picture at once.
                        for (i, d) in drawn().into_iter().enumerate() {
                            img {
                                key: "{d.look:?}",
                                class: match (i == 0, d.look == shown.look) {
                                    (true, true) => "first",
                                    (true, false) => "first off",
                                    (false, true) => "",
                                    (false, false) => "off",
                                },
                                onload: move |_| showing.set(true),
                                src: "{d.src}",
                                alt: "Preview of the picture: your rankings as a cabinet",
                                "aria-hidden": if d.look == shown.look { "false" } else { "true" },
                            }
                        }
                        {title_button(&shown.picture, title, usual.clone())}
                    } else if let Some(e) = failed() {
                        p { class: "soft", "Couldn't make the image: {e}" }
                    }
                }
                div { class: "share-side",
                    h2 { "Show off the cabinet" }
                    p { class: "soft", if let Some(year) = year { "Your {year}, best first, on one tall picture." } else { "Every rated game, best first, on one tall picture." } }
                    label { class: "share-label", r#for: "share-title", "Title on the picture" }
                    div { class: "share-field",
                        input {
                            id: "share-title",
                            maxlength: "40",
                            placeholder: "{usual}",
                            autocomplete: "off",
                            value: "{title}",
                            oninput: move |e| title.set(e.value()),
                            onchange: move |_| keep_title(),
                            onkeydown: move |e| {
                                if e.key() == Key::Enter {
                                    document::eval("document.activeElement.blur()");
                                }
                            },
                        }
                        if !title().is_empty() {
                            button {
                                "aria-label": "Go back to {usual}",
                                onclick: move |_| {
                                    title.set(String::new());
                                    keep_title();
                                    document::eval("document.getElementById('share-title').focus()");
                                },
                                svg { view_box: "0 0 24 24", width: "18", height: "18", "aria-hidden": "true",
                                    path { d: "M5 5l14 14M19 5 5 19", fill: "none", stroke: "currentColor", stroke_width: "2.6", stroke_linecap: "round" }
                                }
                            }
                        }
                    }
                    div { class: "row",
                        button {
                            class: "btn pri lg",
                            onmounted: move |e| async move {
                                let _ = e.set_focus(true).await;
                            },
                            onclick: copy,
                            "Copy image"
                        }
                        button { class: "btn lg", onclick: save, "Save as" }
                    }
                    div { class: "row share-more",
                        button {
                            class: "btn",
                            "aria-pressed": if hours_on() { "true" } else { "false" },
                            onclick: move |_| hours_on.toggle(),
                            span { class: if hours_on() { "track on" } else { "track" }, "aria-hidden": "true", span { class: "knob" } }
                            "Hours"
                        }
                        button {
                            class: "btn",
                            "aria-pressed": if strip_on { "true" } else { "false" },
                            onclick: move |_| state.change_config(|c| c.share_light_strip = !strip_on),
                            span { class: if strip_on { "track on" } else { "track" }, "aria-hidden": "true", span { class: "knob" } }
                            "Light strip"
                        }
                        button { class: "btn plain", onclick: move |_| close(), "Close" }
                    }
                }
            }
        }
    }
}

/// The title on the preview: a button that jumps to the field. Its pencil and
/// underline are only on the page, never on the picture itself.
fn title_button(picture: &Packed, mut title: Signal<String>, usual: String) -> Element {
    let words = title.read().clone();
    let (line, size) = picture.title_css(if words.trim().is_empty() { &usual } else { &words });
    rsx! {
        button {
            class: "share-title",
            title: "Change the title",
            "aria-label": "Change the title",
            style: "font-size: {size}cqw",
            onclick: move |_| {
                if title.peek().is_empty() {
                    title.set(usual.clone());
                }
                // After the words above are in the field.
                document::eval(
                    "(function go(n) { const f = document.getElementById('share-title'); \
                     if (!f.value && n > 0) return setTimeout(() => go(n - 1), 10); f.focus(); f.select(); })(50)",
                );
            },
            span { "{line}" }
            svg { view_box: "0 0 24 24", "aria-hidden": "true",
                g { fill: "none", stroke: "currentColor", stroke_width: "2.4", stroke_linecap: "round", stroke_linejoin: "round",
                    path { d: "M4 20l1-5L16.5 3.5a2.1 2.1 0 0 1 3 0l1 1a2.1 2.1 0 0 1 0 3L9 19z" }
                    path { d: "M14 6l4 4" }
                }
            }
        }
    }
}
