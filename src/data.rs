//! Deck's data folder (`~/.local/share/deck`, [`config::data_dir`]): the files that are
//! the same on every computer you use Deck on, and nothing else, so the folder can be
//! synced whole (Nightdrive's Hub does, with `deck merge` for an edit made on two
//! computers). Deck works the same without any sync: these are plain local files.
//!
//! Older Decks kept these files in `~/.config/deck` (beside the settings and keys) and
//! `~/.local/state/deck`. [`move_old`] copies each one here, once, when the new place has
//! none yet; a file already here is never replaced. The old file is never removed: the
//! old folder may itself be synced by something else (a cloud folder linked to
//! `~/.config/deck`), and there removing it would delete it on every other computer,
//! emptying the shelf of one still on an older Deck. A stale old copy does no harm: the
//! data folder already has the file, so it is not copied again.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};

use crate::{config, store::write_atomic};

pub const SHELF: &str = "shelf.json";
pub const CURATED: &str = "curated.json";
pub const CURATED_HISTORY: &str = "curated-history.json";
pub const FAVORITES: &str = "genres.json";
pub const MY_GENRES: &str = "my-genres.json";
pub const HISTORY: &str = "history.json";
pub const LISTENED: &str = "listened.json";

/// The files that were in `~/.config/deck`.
const FROM_CONFIG: &[&str] = &[SHELF, CURATED, CURATED_HISTORY, FAVORITES, MY_GENRES];
/// The files that were in `~/.local/state/deck`.
const FROM_STATE: &[&str] = &[HISTORY, LISTENED];

/// Every file of the data folder: what a sync carries.
pub const FILES: &[&str] = &[
    SHELF,
    CURATED,
    CURATED_HISTORY,
    FAVORITES,
    MY_GENRES,
    HISTORY,
    LISTENED,
];

/// The data file `name`'s path.
pub fn path(name: &str) -> Result<PathBuf> {
    Ok(config::data_dir()?.join(name))
}

/// Makes the data folder and copies the data files into it from where older Decks kept
/// them, leaving the old files where they are. Cheap when there is nothing to copy (a few `stat`s), so every command that reads
/// the data calls it first. The folder is made even when empty: a sync takes its being
/// there to mean this Deck reads it, so the data of an older Deck is never left behind.
pub fn move_old() -> Result<()> {
    let data = config::data_dir()?;
    fs::create_dir_all(&data).with_context(|| format!("cannot create {}", data.display()))?;
    move_from(&config::config_dir()?, &data, FROM_CONFIG)?;
    move_from(&config::state_dir()?, &data, FROM_STATE)
}

fn move_from(old_dir: &Path, data: &Path, names: &[&str]) -> Result<()> {
    for name in names {
        let (old, new) = (old_dir.join(name), data.join(name));
        if new.exists() || !old.is_file() {
            continue;
        }
        copy_file(&old, &new)
            .with_context(|| format!("cannot copy {} to {}", old.display(), new.display()))?;
        log::info!("copied {} to {}", old.display(), new.display());
    }
    Ok(())
}

/// Copies `old` to `new` atomically and leaves `old` alone: never a rename, which in a
/// folder another sync carries would be a deletion on every other computer.
fn copy_file(old: &Path, new: &Path) -> std::io::Result<()> {
    if let Some(dir) = new.parent() {
        fs::create_dir_all(dir)?;
    }
    write_atomic(new, &fs::read(old)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_files_are_copied_and_left_in_place() {
        let tmp = tempfile::tempdir().unwrap();
        let (old, data) = (tmp.path().join("config"), tmp.path().join("share/deck"));
        fs::create_dir(&old).unwrap();
        fs::write(old.join(SHELF), "[1]").unwrap();
        fs::write(old.join("config.toml"), "bitrate = 320").unwrap();
        move_from(&old, &data, FROM_CONFIG).unwrap();
        assert_eq!(fs::read_to_string(data.join(SHELF)).unwrap(), "[1]");
        assert_eq!(fs::read_to_string(old.join(SHELF)).unwrap(), "[1]");
        assert!(old.join("config.toml").exists());
        assert!(!data.join(CURATED).exists());
    }

    #[test]
    fn a_file_already_in_the_data_folder_is_kept_and_the_old_one_left() {
        let tmp = tempfile::tempdir().unwrap();
        let (old, data) = (tmp.path().join("state"), tmp.path().join("data"));
        fs::create_dir(&old).unwrap();
        fs::create_dir(&data).unwrap();
        fs::write(old.join(HISTORY), "old").unwrap();
        fs::write(data.join(HISTORY), "new").unwrap();
        move_from(&old, &data, FROM_STATE).unwrap();
        assert_eq!(fs::read_to_string(data.join(HISTORY)).unwrap(), "new");
        assert_eq!(fs::read_to_string(old.join(HISTORY)).unwrap(), "old");
    }

    /// Two computers share the old folder (a cloud folder linked to `~/.config/deck`):
    /// the first to start the new Deck must leave the full shelf there for the second,
    /// and the second, whose data folder may be empty, takes nothing away from it.
    #[test]
    fn a_shared_old_folder_keeps_its_files_for_the_other_computer() {
        let tmp = tempfile::tempdir().unwrap();
        let shared = tmp.path().join("cloud");
        let (first, second) = (tmp.path().join("first"), tmp.path().join("second"));
        fs::create_dir(&shared).unwrap();
        fs::write(shared.join(SHELF), "[1,2,3]").unwrap();
        fs::write(shared.join(CURATED), "{}").unwrap();
        move_from(&shared, &first, FROM_CONFIG).unwrap();
        fs::create_dir(&second).unwrap();
        move_from(&shared, &second, FROM_CONFIG).unwrap();
        for dir in [&shared, &first, &second] {
            assert_eq!(fs::read_to_string(dir.join(SHELF)).unwrap(), "[1,2,3]");
            assert_eq!(fs::read_to_string(dir.join(CURATED)).unwrap(), "{}");
        }
    }

    #[test]
    fn a_missing_old_folder_moves_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        move_from(&tmp.path().join("none"), &data, FROM_CONFIG).unwrap();
        assert!(!data.exists());
    }

    #[test]
    fn the_data_files_are_the_old_ones() {
        let mut old: Vec<_> = FROM_CONFIG.iter().chain(FROM_STATE).collect();
        let mut all: Vec<_> = FILES.iter().collect();
        old.sort();
        all.sort();
        assert_eq!(old, all);
    }
}
