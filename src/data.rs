//! Deck's data folder (`~/.local/share/deck`, [`config::data_dir`]): the files that are
//! the same on every computer you use Deck on, and nothing else, so the folder can be
//! synced whole (Nightdrive's Hub does, with `deck merge` for an edit made on two
//! computers). Deck works the same without any sync: these are plain local files.
//!
//! Older Decks kept these files in `~/.config/deck` (beside the settings and keys) and
//! `~/.local/state/deck`. [`move_old`] moves each one here, once, when the new place has
//! none yet; a file already here is never replaced, and its old copy is left alone.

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

/// Makes the data folder and moves the data files into it from where older Decks kept
/// them. Cheap when there is nothing to move (a few `stat`s), so every command that reads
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
        move_file(&old, &new)
            .with_context(|| format!("cannot move {} to {}", old.display(), new.display()))?;
        log::info!("moved {} to {}", old.display(), new.display());
    }
    Ok(())
}

/// A rename, or across file systems a copy (written atomically) and the old one removed.
fn move_file(old: &Path, new: &Path) -> std::io::Result<()> {
    if let Some(dir) = new.parent() {
        fs::create_dir_all(dir)?;
    }
    match fs::rename(old, new) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            write_atomic(new, &fs::read(old)?)?;
            fs::remove_file(old)
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_files_move_and_others_stay() {
        let tmp = tempfile::tempdir().unwrap();
        let (old, data) = (tmp.path().join("config"), tmp.path().join("share/deck"));
        fs::create_dir(&old).unwrap();
        fs::write(old.join(SHELF), "[1]").unwrap();
        fs::write(old.join("config.toml"), "bitrate = 320").unwrap();
        move_from(&old, &data, FROM_CONFIG).unwrap();
        assert_eq!(fs::read_to_string(data.join(SHELF)).unwrap(), "[1]");
        assert!(!old.join(SHELF).exists());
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
