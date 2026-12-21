mod config;
mod db;
mod export;
mod igdb;
mod platforms;
mod ui;

use dioxus::desktop::{Config, LogicalSize, WindowBuilder};

fn main() {
    let window = WindowBuilder::new()
        .with_title("Game Tracker")
        .with_inner_size(LogicalSize::new(1240.0, 820.0))
        .with_min_inner_size(LogicalSize::new(900.0, 600.0));

    let config = Config::new()
        .with_window(window)
        .with_menu(None)
        // Lets the page use HTML drag-and-drop (for reordering lists)
        // instead of the window treating every drag as a file drop.
        .with_disable_drag_drop_handler(true);

    dioxus::LaunchBuilder::desktop()
        .with_cfg(config)
        .launch(ui::App);
}
