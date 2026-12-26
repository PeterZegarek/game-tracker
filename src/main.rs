// Release builds on Windows open without a console window behind the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backloggd;
mod config;
mod cover_color;
mod covers;
mod db;
mod duel;
mod export;
mod igdb;
mod platforms;
mod ranks;
mod relocate;
mod report;
mod share;
mod shelf;
mod steam;
mod ui;
mod update;

use dioxus::desktop::tao::window::Icon;
use dioxus::desktop::{Config, LogicalSize, WindowBuilder, icon_from_memory};

fn main() {
    let window = WindowBuilder::new()
        .with_title("Game Tracker")
        .with_inner_size(LogicalSize::new(1240.0, 820.0))
        .with_min_inner_size(LogicalSize::new(900.0, 600.0))
        // Opens maximized (title bar and taskbar stay visible).
        .with_maximized(true);

    let mut config = Config::new()
        .with_window(window)
        .with_menu(None)
        // Lets the page use HTML drag-and-drop (for reordering lists)
        // instead of the window treating every drag as a file drop.
        .with_disable_drag_drop_handler(true);
    // Title bar and taskbar icon. The installer also embeds icon.ico in the .exe.
    if let Ok(icon) = icon_from_memory::<Icon>(include_bytes!("../assets/icons/256x256.png")) {
        config = config.with_icon(icon);
    }

    dioxus::LaunchBuilder::desktop()
        .with_cfg(config)
        .launch(ui::App);
}
