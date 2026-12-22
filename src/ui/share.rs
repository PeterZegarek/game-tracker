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

    // Build the image once when the dialog opens: covers first (cached on
    // disk after the first time), then the drawing off the UI thread.
    use_hook(move || {
        let ranked = state.check(state.db().ranked()).unwrap_or_default();
        let display = state.rating_display();
        let cache = crate::covers::cache_dir(&state.config.read().data_folder());
        spawn(async move {
            let covers = share::load_covers(&ranked, &cache).await;
            let date = chrono::Local::now().format("%b %-d, %Y").to_string();
            let result = tokio::task::spawn_blocking(move || {
                let image = share::render(&ranked, &covers, display, &date);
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

    rsx! {
        div { class: "backdrop", onclick: move |_| close(),
            section { class: "dialog share", role: "dialog", "aria-label": "Share image", onclick: move |e| e.stop_propagation(),
                div { class: "dialog-head",
                    div { class: "grow",
                        h1 { "Share your rankings" }
                        span { class: "hint", "Every rated game, best first, with covers and 100% badges." }
                    }
                    button { class: "close", "aria-label": "Close", onclick: move |_| close(), "×" }
                }
                div { class: "share-preview",
                    if let Some(r) = rendered() {
                        img { src: "{r.preview}", alt: "Rankings image" }
                    } else if let Some(e) = failed() {
                        span { class: "hint", "Couldn't make the image: {e}" }
                    } else {
                        span { class: "hint", "Making the image… (covers download the first time)" }
                    }
                }
                div { class: "dialog-actions",
                    div { class: "spacer" }
                    button { disabled: !ready, onclick: save, "Save as…" }
                    button { class: "primary", disabled: !ready, onclick: copy, "Copy image" }
                }
            }
        }
    }
}
