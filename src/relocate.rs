//! Moving the data folder: the database plus backups, exports and covers.
//!
//! Safe by construction: everything is copied and checked first, the app
//! switches to the new folder, and only then are the old files removed.
//! An existing database in the new folder is never overwritten.

use std::path::{Path, PathBuf};

use crate::config::DB_FILE_NAME;
use crate::db::Db;

/// Folders inside the data folder that move along with the database.
const SUBFOLDERS: &[&str] = &["backups", "exports", "covers"];

/// What `copy_to` did, and what to remove once the app has switched over.
#[derive(Debug, Default)]
pub struct Copied {
    /// Old files whose copies were checked; safe to delete after switching.
    pub to_remove: Vec<PathBuf>,
    /// Old files left in place because a different file of the same name
    /// was already in the new folder.
    pub kept: Vec<PathBuf>,
}

/// Copies the data from `old` to `new` and checks the copies. Changes
/// nothing in `old`. Fails if `new` already holds a database.
pub fn copy_to(old: &Path, new: &Path) -> Result<Copied, String> {
    let (old_real, new_real) = (real(old), real(new));
    if old_real == new_real {
        return Err("That's already your data folder".into());
    }
    if new_real.starts_with(&old_real) || old_real.starts_with(&new_real) {
        return Err("Pick a folder that isn't inside the current one (or around it)".into());
    }
    let new_db = new.join(DB_FILE_NAME);
    if new_db.exists() {
        return Err("That folder already has a games.sqlite".into());
    }
    std::fs::create_dir_all(new).map_err(|e| e.to_string())?;

    let mut copied = Copied::default();
    let old_db = old.join(DB_FILE_NAME);
    if old_db.exists() {
        let result = Db::new(&old_db).backup_to(&new_db).and_then(|_| same_games(&old_db, &new_db));
        if let Err(e) = result {
            let _ = std::fs::remove_file(&new_db); // only ever our own partial copy
            return Err(format!("Couldn't copy the database: {e}"));
        }
        copied.to_remove.push(old_db.clone());
        for extra in ["-journal", "-wal", "-shm"] {
            let side = PathBuf::from(format!("{}{extra}", old_db.display()));
            if side.exists() {
                copied.to_remove.push(side);
            }
        }
    }

    for sub in SUBFOLDERS {
        copy_tree(&old.join(sub), &new.join(sub), &mut copied)?;
    }
    Ok(copied)
}

/// Deletes the old files after the switch, then any folders left empty.
/// Returns how many files could not be removed.
pub fn remove_old(old: &Path, copied: &Copied) -> usize {
    Db::new(old.join(DB_FILE_NAME)).release();
    let failed = copied.to_remove.iter().filter(|f| f.exists() && std::fs::remove_file(f).is_err()).count();
    for sub in SUBFOLDERS {
        remove_empty_dirs(&old.join(sub));
    }
    let _ = std::fs::remove_dir(old); // only succeeds if nothing else is in it
    failed
}

/// The full path, also for a folder that isn't there yet. Windows writes full
/// paths differently, so two can only be compared when both are full.
fn real(path: &Path) -> PathBuf {
    if let Ok(real) = std::fs::canonicalize(path) {
        return real;
    }
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) if !parent.as_os_str().is_empty() => real(parent).join(name),
        _ => path.to_path_buf(),
    }
}

/// Checks the copy opens and holds the same number of games.
fn same_games(a: &Path, b: &Path) -> Result<(), String> {
    let (before, after) = (Db::new(a).all()?.len(), Db::new(b).all()?.len());
    if before != after {
        return Err(format!("the copy has {after} games instead of {before}"));
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path, copied: &mut Copied) -> Result<(), String> {
    let Ok(entries) = std::fs::read_dir(from) else { return Ok(()) };
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for entry in entries.flatten() {
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        if src.is_dir() {
            copy_tree(&src, &dst, copied)?;
            continue;
        }
        let src_len = std::fs::metadata(&src).map_err(|e| e.to_string())?.len();
        if dst.exists() {
            // Same name already there: keep both unless it's clearly the same file.
            if std::fs::metadata(&dst).map(|m| m.len()).ok() == Some(src_len) {
                copied.to_remove.push(src);
            } else {
                copied.kept.push(src);
            }
            continue;
        }
        std::fs::copy(&src, &dst).map_err(|e| format!("Couldn't copy {}: {e}", src.display()))?;
        if std::fs::metadata(&dst).map(|m| m.len()).ok() != Some(src_len) {
            return Err(format!("The copy of {} doesn't match", src.display()));
        }
        copied.to_remove.push(src);
    }
    Ok(())
}

fn remove_empty_dirs(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                remove_empty_dirs(&entry.path());
            }
        }
    }
    let _ = std::fs::remove_dir(dir);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{NewGame, Status};

    fn temp(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        std::env::temp_dir().join(format!("gt-move-{}-{nanos}-{name}", std::process::id()))
    }

    fn data_folder() -> PathBuf {
        let old = temp("old");
        let db = Db::new(old.join(DB_FILE_NAME));
        db.init().unwrap();
        db.insert(&NewGame { title: "Celeste".into(), ..Default::default() }, Status::Backlog).unwrap();
        std::fs::create_dir_all(old.join("backups")).unwrap();
        std::fs::write(old.join("backups/games-1.sqlite"), b"backup").unwrap();
        std::fs::create_dir_all(old.join("covers")).unwrap();
        std::fs::write(old.join("covers/abc.jpg"), b"jpeg").unwrap();
        old
    }

    #[test]
    fn moves_everything_and_cleans_up() {
        let (old, new) = (data_folder(), temp("new"));
        let copied = copy_to(&old, &new).unwrap();
        assert!(old.join(DB_FILE_NAME).exists(), "nothing removed before the switch");
        assert_eq!(remove_old(&old, &copied), 0);
        assert_eq!(Db::new(new.join(DB_FILE_NAME)).all().unwrap()[0].title, "Celeste");
        assert_eq!(std::fs::read(new.join("backups/games-1.sqlite")).unwrap(), b"backup");
        assert!(new.join("covers/abc.jpg").exists());
        assert!(!old.exists(), "old folder removed once empty");
    }

    #[test]
    fn never_overwrites_an_existing_database() {
        let (old, new) = (data_folder(), temp("new"));
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join(DB_FILE_NAME), b"theirs").unwrap();
        assert!(copy_to(&old, &new).is_err());
        assert_eq!(std::fs::read(new.join(DB_FILE_NAME)).unwrap(), b"theirs");
        assert!(old.join(DB_FILE_NAME).exists());
    }

    #[test]
    fn keeps_old_files_that_clash_with_different_ones() {
        let (old, new) = (data_folder(), temp("new"));
        std::fs::create_dir_all(new.join("backups")).unwrap();
        std::fs::write(new.join("backups/games-1.sqlite"), b"different").unwrap();
        let copied = copy_to(&old, &new).unwrap();
        remove_old(&old, &copied);
        assert_eq!(std::fs::read(old.join("backups/games-1.sqlite")).unwrap(), b"backup");
        assert_eq!(std::fs::read(new.join("backups/games-1.sqlite")).unwrap(), b"different");
    }

    #[test]
    fn refuses_a_folder_inside_the_current_one() {
        let old = data_folder();
        assert!(copy_to(&old, &old.join("inner")).is_err());
    }
}
