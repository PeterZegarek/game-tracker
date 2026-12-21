# Game Tracker

A local-first desktop app for tracking the games I own, play and rate.
Built with [Dioxus](https://dioxuslabs.com) 0.7 (Rust) and SQLite. Everything is stored on this computer.

## What it does

- **Home is the rankings wall.** A "Now playing" strip on top (Finished / Pause buttons), then one row
  per score from 10 down to 1, then a "Finished, not rated" tray. Drag sideways within a row to break
  ties, or onto another row to change the score. A platform filter sits above the wall.
- **Finishing a game:** pick a score; the game starts last among that score's games and Up/Down moves it.
  Hours + run type (main / main + extras / completionist), thoughts, dates and 100% are optional extras.
  The app never asks you to log hours.
- **Backlog & lists:** shelves for Backlog (owned, ranked), Wishlist, Paused and Dropped. Drag between
  shelves to change status.
- **Find or add a game** from the IGDB catalog or by hand. Results your platforms can play come first;
  the rest are wishlist-only. "I own it on" only offers your platforms that can run the game.
- **My platforms:** pick what you own (or used to own) on first launch or in Settings. Switch 2 also
  plays Switch games, PS5 plays PS4, Xbox Series plays Xbox One.
- **Detail drawer:** every field for one game, Up/Down within its score, DLC linked to a base game.
- **Rating display:** 1–10 or ½–5 stars, in Settings (stored as 1–10 either way).
- **Typical time to beat** from IGDB, when IGDB has data.
- **Back up** (top bar) writes a dated copy of the database; it also backs up on close (can be turned off).
  Settings can restore a backup (a safety copy is made first) and export CSV and JSON.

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
3. Copy the Client ID, generate a Client Secret, and paste both into **Settings → Game catalog (IGDB)**, then press **Save and test connection**.
   That also downloads IGDB's platform list so the platform picker can search every console.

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
| `src/config.rs` | Settings file (data folder, IGDB keys, rating display, backup on close) |
| `src/db.rs` | SQLite schema, migrations and queries |
| `src/platforms.rs` | Built-in console list and "also plays" table (Switch 2 → Switch, ...) |
| `src/igdb.rs` | IGDB search, platforms and time-to-beat lookups |
| `src/export.rs` | Backups, CSV and JSON |
| `src/ui/mod.rs` | App shell, top bar, shared state |
| `src/ui/home.rs` | Now playing strip, rankings wall, unrated tray |
| `src/ui/finish.rs` | Finish dialog (score, placement, optional extras) |
| `src/ui/lists.rs` | Backlog & lists shelves |
| `src/ui/detail.rs` | Detail drawer for one game |
| `src/ui/add.rs` | Find or add a game |
| `src/ui/picker.rs` | My platforms picker |
| `src/ui/cover.rs` | Cover tile with badges, drag and drop |
| `src/ui/settings.rs` | Settings screen |
| `assets/main.css` | All styling |

`cargo test` runs the database and formatting tests.
