# Game Tracker

A hobby project: a desktop app for ranking the games I finish and keeping a backlog,
shown as boxes on lit shelves. **Windows only.** You're welcome to download and use it.

![Rankings: finished games as boxes on lit shelves, one shelf per rank](docs/screenshots/rankings.jpg)

Scores can show as **1 to 10**, **stars** or **ranks**. You can switch any time in Settings:

![The same shelf scored as 9, as four and a half stars, and as Legendary](docs/screenshots/scores.jpg)

| | |
| --- | --- |
| ![The backlog page, with Now playing on top](docs/screenshots/backlog.jpg) | ![A game's page, with its box, rank, dates and thoughts](docs/screenshots/game.jpg) |
| **Backlog & lists:** what you're playing, what's next, and your wishlist. | **A game's page:** its rank, and your hours, dates and thoughts if you add them. |
| ![Finishing a game and picking its rank](docs/screenshots/finish.jpg) | ![A picture of the whole cabinet, ready to share](docs/screenshots/share.jpg) |
| **Finishing a game:** pick a rank and place it on the shelf. | **Share image:** all your rated games in one picture. |

The games, scores and hours in these pictures are examples.

## Searching for games needs your own free Twitch keys

Game search and covers come from IGDB, which uses Twitch accounts.
Without keys you can still add games by hand. The app walks you through this the first
time it opens, and again under **How to get keys** in Settings.

1. Sign in at <https://dev.twitch.tv/console/apps> with a Twitch account (it's free).
   Twitch only lets you register an app once two-factor sign-in is turned on for your
   account, in Twitch › Settings › Security and Privacy.
2. Choose **Register Your Application**. Any name works. For the OAuth Redirect URL enter
   `https://localhost` (it's never used), pick any category, and choose **Confidential**.
3. Open the app you made, copy its **Client ID**, then press **New Secret** and copy the secret.
4. In Game Tracker, open **Settings › Games and accounts**, paste both and press **Save and test**.

The keys stay in a settings file on your PC (`%APPDATA%\GameTracker\config\config.json`).

## Installing

Download `GameTracker_x.y.z_x64-setup.exe` from **Releases** and run it. Pick the folder
you want it in, and updates will stay there. It installs for your user only and replaces any
older version, but never touches your games.

Windows will warn that it doesn't recognize the app, because the installer isn't signed.
Choose **More info**, then **Run anyway**. All the code is here if you'd like to check it first.

## Your games stay on your PC

Everything is saved in one file on your computer (`Documents\GameTracker\games.sqlite`
unless you move it in Settings), with dated copies from the **Back up** button.
Only game searches and covers go online, plus Steam hours if you link Steam. Each time it
opens, the app also asks GitHub whether there's a newer version.

### Updates

When there is one, an **Update** button shows up at the top. Press it and the app backs up
your games, installs the new version and reopens. It never updates by itself. The app only
accepts updates signed by the author's key. New versions are tried out first, and
**Get test versions** in Settings offers those too.

### Coming from Backloggd (optional)

**Backloggd ratings**, in **Settings › Games and accounts**, brings in the games you rated there. Backloggd has no export,
so you open your games page in your browser and copy it (Ctrl+A, Ctrl+C), and the app reads the
ratings from the copy. It only looks at the clipboard while that page of the app is open, never
opens Backloggd itself, and leaves games that are already here as they are.

### Linking Steam (optional)

**Steam**, in **Settings › Games and accounts**, shows the games on your Steam account, adds the ones
you check, and keeps their hours up to date. It needs your own Steam Web API key and your
profile link. The key, your Steam id and your profile name are kept in the settings file on
your PC. Each time the app opens it asks Steam for your games and playtime, and saves the
totals with your games. Your games are matched through IGDB, by their Steam ids. Nothing is sent anywhere else, and **Unlink** removes the key,
the id and the name. Game Tracker isn't made or endorsed by Valve.

Game info and covers come from [IGDB](https://www.igdb.com).

## Development

- Run from source: install Rust (<https://rustup.rs>), then `cargo run`.
  On Linux, first install `libwebkit2gtk-4.1-dev libgtk-3-dev libxdo-dev libssl-dev`.
- Test: `cargo test`
- New installer: bump `version` in `Cargo.toml`, push, then run the **Windows installer**
  GitHub Action. It signs the installer with the `UPDATE_KEY` secret and publishes a release,
  which every installed copy then offers as an update.
