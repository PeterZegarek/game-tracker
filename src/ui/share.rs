//! "Share image": the rankings as a picture, ready to copy or save.

use base64::Engine;
use dioxus::prelude::*;
use image::RgbaImage;

use super::AppState;
use crate::share::{self, DEFAULT_TITLE, Picture};

struct Rendered {
    picture: Picture,
    /// The Hours and Light strip switches it was drawn with.
    look: (bool, bool),
    /// The picture without its title, which the page shows as text on top.
    preview: String,
}

#[component]
pub fn ShareImage() -> Element {
    let mut state = use_context::<AppState>();
    let mut rendered = use_signal(|| None::<std::sync::Arc<Rendered>>);
    let mut failed = use_signal(|| None::<String>);
    // Starts from the app's Hours setting; changing it here only redraws the picture.
    let mut hours_on = use_signal(|| !state.config.peek().hide_hours);
    let mut title = use_signal(|| state.config.peek().share_title.clone());
    // Memos, so saving a new title doesn't draw the whole picture again.
    let strip_on = use_memo(move || state.config.read().share_light_strip);
    let display = use_memo(move || state.rating_display());
    let mut covers = use_signal(|| None::<std::sync::Arc<std::collections::HashMap<i64, RgbaImage>>>);

    // Covers once when the dialog opens (cached on disk after the first time).
    use_hook(move || {
        let ranked = state.check(state.db().ranked()).unwrap_or_default();
        let cache = crate::covers::cache_dir(&state.config.read().data_folder());
        spawn(async move {
            covers.set(Some(std::sync::Arc::new(share::load_covers(&ranked, &cache).await)));
        });
    });

    // The drawing, off the UI thread, again whenever a switch changes.
    use_effect(move || {
        let hours = hours_on();
        let strip = strip_on();
        let display = display();
        let Some(loaded) = covers() else { return };
        let ranked = state.check(state.db().ranked()).unwrap_or_default();
        spawn(async move {
            let date = chrono::Local::now().format("%b %-d, %Y").to_string();
            let result = tokio::task::spawn_blocking(move || {
                let picture = share::render(&ranked, &loaded, display, &date, hours, strip);
                let png = share::to_png(&picture.image)?;
                let preview = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&png));
                Ok::<_, String>(Rendered { picture, look: (hours, strip), preview })
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
            // A switch changed while this was drawing: the newer picture wins.
            if *hours_on.peek() != hours || *strip_on.peek() != strip {
                return;
            }
            match result {
                Ok(r) => rendered.set(Some(std::sync::Arc::new(r))),
                Err(e) => failed.set(Some(e)),
            }
        });
    });

    let keep_title = move || {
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

    let copy = move |_| {
        if let Some(r) = rendered()
            && state.check(share::copy_to_clipboard(&r.picture.titled(&title.peek()))).is_some()
        {
            state.notify("Copied. Paste it anywhere.");
        }
    };

    let save = move |_| {
        let Some(r) = rendered() else { return };
        let words = title.peek().clone();
        let folder = state.config.read().data_folder().join("exports");
        spawn(async move {
            let _ = std::fs::create_dir_all(&folder);
            let name = format!("game-rankings-{}.png", chrono::Local::now().format("%Y-%m-%d"));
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
            let written = tokio::task::spawn_blocking(move || {
                std::fs::write(path, share::to_png(&r.picture.titled(&words))?).map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
            if state.check(written).is_some() {
                state.notify(format!("Saved to {}", file.path().display()));
            }
        });
    };

    // Off while a switch is being redrawn, so Copy never takes the old look.
    let ready = rendered().is_some_and(|r| r.look == (hours_on(), strip_on()));
    let strip_on = strip_on();
    // Two soft patches of light behind the page, in the colors of the best games.
    let glow = use_hook(move || {
        let ranked = state.check(state.db().ranked()).unwrap_or_default();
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
                    class: "share-card",
                    // Its own width, so the title on it can be sized against it.
                    style: rendered().map(|r| {
                        let (w, h) = r.picture.image.dimensions();
                        format!("width: min(760px, calc((100vh - 96px) * {:.5}))", w as f64 / h as f64)
                    }),
                    if let Some(r) = rendered() {
                        img { src: "{r.preview}", alt: "Preview of the picture: your rankings as a cabinet" }
                        {title_button(&r.picture, title)}
                    } else if let Some(e) = failed() {
                        p { class: "soft", "Couldn't make the image: {e}" }
                    } else {
                        p { class: "soft", "Making the image… covers download the first time." }
                    }
                }
                div { class: "share-side",
                    h2 { "Show off the cabinet" }
                    p { class: "soft", "Every rated game, best first, on one tall picture." }
                    label { class: "share-label", r#for: "share-title", "Title on the picture" }
                    div { class: "share-field",
                        input {
                            id: "share-title",
                            maxlength: "40",
                            placeholder: DEFAULT_TITLE,
                            autocomplete: "off",
                            "aria-describedby": "share-hint",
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
                                "aria-label": "Go back to {DEFAULT_TITLE}",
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
                    div { id: "share-hint", class: "soft", "Leave it empty for “{DEFAULT_TITLE}”." }
                    div { class: "row",
                        button {
                            class: "btn pri lg",
                            disabled: !ready,
                            onmounted: move |e| async move {
                                let _ = e.set_focus(true).await;
                            },
                            onclick: copy,
                            "Copy image"
                        }
                        button { class: "btn lg", disabled: !ready, onclick: save, "Save as" }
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
fn title_button(picture: &Picture, mut title: Signal<String>) -> Element {
    let (line, size) = picture.title_css(&title.read());
    rsx! {
        button {
            class: "share-title",
            title: "Change the title",
            "aria-label": "Change the title",
            style: "font-size: {size}cqw",
            onclick: move |_| {
                if title.peek().is_empty() {
                    title.set(DEFAULT_TITLE.to_string());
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
