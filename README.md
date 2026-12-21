# Game Tracker

A local-first desktop app for tracking the games I own, play and rate.
Built with [Dioxus](https://dioxuslabs.com) 0.7 (Rust) and SQLite. Everything is stored on this computer.

## What it does (so far)

- **Add games** by searching the IGDB catalog, or by hand.
- **Statuses:** Playing (home screen), Backlog (owned), Wishlist, Paused, Finished, Dropped.
- **Backlog priority:** drag rows, or use the arrow buttons.
- **Per game:** rating 1–10, hours played with a run type (main / main + extras / completionist),
  optional start and finish dates, thoughts, a 100% badge, and DLC linked to its base game.
- **Rankings:** every rated game grouped by score; drag within a score to break ties.
- **Rating display:** 1–10 or ½–5 stars (stored the same way either way).
- **Typical time to beat** from IGDB, when IGDB has data.
- **Back up now** (sidebar) writes a dated copy of the database. Settings also exports CSV and JSON.

## Running it

1. Install Rust: <https://rustup.rs>
2. Linux only: install the WebView libraries, e.g. on Ubuntu
   `sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libxdo-dev libssl-dev`.
   Windows and macOS need nothing extra (Windows 10/11 ships WebView2).
3. `cargo run` (the first build takes a few minutes; later ones are quick).

For a release build: `cargo build --release`, then run `target/release/game-tracker`.
`cargo install dioxus-cli` and `dx bundle --release` make an installer, but aren't needed day to day.

## IGDB setup (free)

1. Sign in at <https://dev.twitch.tv/console/apps> (turn on two-factor auth if asked).
2. Register an application: any name, OAuth redirect `http://localhost`, category "Application Integration", client type "Confidential".
3. Copy the Client ID, generate a Client Secret, and paste both into **Settings → IGDB catalog**.

The credentials are saved only in the app's local config file, never in this repo:

| OS      | Config file |
|---------|-------------|
| Windows | `%APPDATA%\GameTracker\config\config.json` |
| macOS   | `~/Library/Application Support/GameTracker/config.json` |
| Linux   | `~/.config/gametracker/config.json` |

## Where data lives

By default `Documents/GameTracker/`:

```
games.sqlite          the database
backups/              dated copies from "Back up now"
exports/              CSV and JSON exports
```

Change the folder in Settings; the current database is copied to the new folder if it has none.

## Code map

| File | What it does |
|------|--------------|
| `src/main.rs` | Opens the window |
| `src/config.rs` | Settings file (data folder, IGDB keys, rating display) |
| `src/db.rs` | SQLite schema, migrations and queries |
| `src/igdb.rs` | IGDB search and time-to-beat lookups |
| `src/export.rs` | Backups, CSV and JSON |
| `src/ui/mod.rs` | App shell, sidebar, shared state |
| `src/ui/library.rs` | Card grid for a status |
| `src/ui/backlog.rs`, `ranking.rs`, `sortable.rs` | Reorderable lists |
| `src/ui/add_game.rs` | Search and add |
| `src/ui/game_detail.rs` | Edit panel for one game |
| `src/ui/settings.rs` | Settings screen |
| `assets/main.css` | All styling |

`cargo test` runs the database and formatting tests.
