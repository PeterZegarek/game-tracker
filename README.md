# Game Tracker

A personal desktop app for ranking the games I finish and keeping a backlog.
Everything is stored on this computer. Built with [Dioxus](https://dioxuslabs.com) (Rust) and SQLite.

## Install (Windows)

Download `GameTracker_x.y.z_x64-setup.exe` from the repo's **Releases** page and run it.
It installs for your user only (no admin prompt) and adds a Start menu shortcut.
Uninstall from Windows Settings › Apps.

## Set up the game catalog (optional, free)

Search, covers and typical time to beat come from IGDB.

1. At <https://dev.twitch.tv/console/apps>, register an app (redirect URL `https://localhost`, which is never used, client type Confidential).
2. Paste its Client ID and a new Client Secret into **Settings › Game catalog**, then press **Save and test connection**.

The keys are saved only in your local config file (`%APPDATA%\GameTracker\config\config.json`), never in this repo.

## Your data

Default folder: `Documents\GameTracker\` (change it in Settings).

- `games.sqlite`: the database
- `backups\`: dated copies from **Back up** and from closing the app
- `exports\`: CSV and JSON exports, and rankings images (**Share image** on the Rankings page)
- `covers\`: cover art saved for the rankings image

## Development

- Run from source: install Rust (<https://rustup.rs>), then `cargo run`.
  On Linux, first install `libwebkit2gtk-4.1-dev libgtk-3-dev libxdo-dev libssl-dev`.
- Test: `cargo test`
- Make a new installer: bump `version` in `Cargo.toml`, push, then run the **Windows installer**
  GitHub Action (Actions tab › Run workflow). It publishes a release with the installer.
  To build it locally instead, install the Dioxus CLI (`cargo install dioxus-cli --version 0.7.10`)
  and run `dx bundle --windows --package-types nsis --release`.

Code: `src/db.rs` (schema and queries), `src/igdb.rs` (catalog), `src/platforms.rs` (consoles),
`src/export.rs` (backups, CSV, JSON), `src/ui/` (one file per screen), `assets/` (CSS and icons).
