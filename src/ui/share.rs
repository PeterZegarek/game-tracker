//! "Share image": the rankings as a picture, ready to copy or save.

use base64::Engine;
use dioxus::prelude::*;
use image::RgbaImage;

use super::AppState;
use crate::share;

struct Rendered {
    image: RgbaImage,
    png: Vec<u8>,
    preview: String,
}

#[component]
pub fn ShareImage() -> Element {
    let mut state = use_context::<AppState>();
    let mut rendered = use_signal(|| None::<std::rc::Rc<Rendered>>);
    let mut failed = use_signal(|| None::<String>);
    // Starts from the app's Hours setting; changing it here only redraws the picture.
    let mut hours_on = use_signal(|| !state.config.peek().hide_hours);
    let mut covers = use_signal(|| None::<std::sync::Arc<std::collections::HashMap<i64, RgbaImage>>>);

    // Covers once when the dialog opens (cached on disk after the first time).
    use_hook(move || {
        let ranked = state.check(state.db().ranked()).unwrap_or_default();
        let cache = crate::covers::cache_dir(&state.config.read().data_folder());
        spawn(async move {
            covers.set(Some(std::sync::Arc::new(share::load_covers(&ranked, &cache).await)));
        });
    });

    // The drawing, off the UI thread, again whenever the Hours switch changes.
    use_effect(move || {
        let hours = hours_on();
        let Some(loaded) = covers() else { return };
        let ranked = state.check(state.db().ranked()).unwrap_or_default();
        let display = state.rating_display();
        spawn(async move {
            let date = chrono::Local::now().format("%b %-d, %Y").to_string();
            let result = tokio::task::spawn_blocking(move || {
                let image = share::render(&ranked, &loaded, display, &date, hours);
                let png = share::to_png(&image)?;
                let preview = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&png));
                Ok::<_, String>(Rendered { image, png, preview })
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
            match result {
                Ok(r) => rendered.set(Some(std::rc::Rc::new(r))),
                Err(e) => failed.set(Some(e)),
            }
        });
    });

    let mut close = move || state.modal.set(None);

    let copy = move |_| {
        if let Some(r) = rendered()
            && state.check(share::copy_to_clipboard(&r.image)).is_some()
        {
            state.notify("Copied. Paste it anywhere.");
        }
    };

    let save = move |_| {
        let Some(r) = rendered() else { return };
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
            if state.check(std::fs::write(file.path(), &r.png).map_err(|e| e.to_string())).is_some() {
                state.notify(format!("Saved to {}", file.path().display()));
            }
        });
    };

    let ready = rendered().is_some();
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
                div { class: "share-card", role: "img", "aria-label": "Preview of the image: your rankings as a cabinet",
                    if let Some(r) = rendered() {
                        img { src: "{r.preview}", alt: "" }
                    } else if let Some(e) = failed() {
                        p { class: "soft", "Couldn't make the image: {e}" }
                    } else {
                        p { class: "soft", "Making the image… covers download the first time." }
                    }
                }
                div { class: "share-side",
                    h2 { "Show off the cabinet" }
                    p { class: "soft", "Every rated game, best first, on one tall picture." }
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
                        button { class: "btn plain", onclick: move |_| close(), "Close" }
                    }
                }
            }
        }
    }
}
