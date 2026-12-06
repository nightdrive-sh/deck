//! An open Deck notices the data files another program changed: a sync bringing another
//! computer's shelf or Curated (Nightdrive's Hub), `deck curate submit`, an edit by hand.
//! It looks at their times and sizes every few seconds ([`CHECK_EVERY`]), which costs a
//! few `stat`s and never waits for anything, and reads a changed one again.
//!
//! Deck's own writes are noticed too; reading them again changes nothing in the view.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use anyhow::Result;

use super::{Deck, curated_list, favorite_ids};
use crate::{app, data};

/// How often the files are looked at.
pub(crate) const CHECK_EVERY: Duration = Duration::from_secs(2);

/// The files an open Deck shows (the history and the curated history are read when used).
const WATCHED: &[&str] = &[data::SHELF, data::CURATED, data::FAVORITES, data::LISTENED];

/// A file as last seen: its modification time and size, `None` while it is missing.
type Stamp = Option<(SystemTime, u64)>;

/// The watched files' stamps.
#[derive(Debug, Default)]
pub(crate) struct DataWatch {
    files: Vec<(&'static str, PathBuf)>,
    seen: HashMap<&'static str, Stamp>,
}

impl DataWatch {
    /// Watches the data files from now: as they are now counts as seen.
    pub(crate) fn new() -> Result<Self> {
        let files = WATCHED
            .iter()
            .map(|name| Ok((*name, data::path(name)?)))
            .collect::<Result<_>>()?;
        Ok(Self::of(files))
    }

    fn of(files: Vec<(&'static str, PathBuf)>) -> Self {
        let seen = files
            .iter()
            .map(|(name, path)| (*name, stamp(path)))
            .collect();
        Self { files, seen }
    }

    /// The files that changed since the last look.
    pub(crate) fn changed(&mut self) -> Vec<&'static str> {
        let mut changed = Vec::new();
        for (name, path) in &self.files {
            let now = stamp(path);
            if self.seen.insert(name, now) != Some(now) {
                changed.push(*name);
            }
        }
        changed
    }
}

fn stamp(path: &Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

impl Deck {
    /// Reads the changed data files again and tells the state what is new in them.
    pub(crate) fn check_data(&mut self) {
        for name in self.watch.changed() {
            if let Some(event) = self.reread(name) {
                let _ = self.results.send(event);
            }
        }
    }

    fn reread(&mut self, name: &str) -> Option<app::Event> {
        match name {
            data::SHELF => {
                let before = self.shelf.albums().to_vec();
                match self.shelf.reload() {
                    Ok(()) if self.shelf.albums() == before => None,
                    Ok(()) => Some(app::Event::ShelfReloaded(self.shelf.albums().to_vec())),
                    Err(e) => Some(app::Event::Error(format!("{e:#}"))),
                }
            }
            data::FAVORITES => {
                let before = favorite_ids(&self.favorites);
                match self.favorites.reload() {
                    Ok(()) if favorite_ids(&self.favorites) == before => None,
                    Ok(()) => Some(app::Event::FavoritesReloaded(favorite_ids(&self.favorites))),
                    Err(e) => Some(app::Event::Error(format!("{e:#}"))),
                }
            }
            data::CURATED => Some(app::Event::ListsLoaded(curated_list(&self.lists))),
            _ => Some(app::Event::ListenedReloaded(self.listened.load())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_written_made_or_removed_is_changed_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shelf.json");
        let mut watch = DataWatch::of(vec![(data::SHELF, path.clone())]);
        assert!(watch.changed().is_empty());

        std::fs::write(&path, "[]").unwrap();
        assert_eq!(watch.changed(), [data::SHELF]);
        assert!(watch.changed().is_empty());

        // Another size: changed even within the file system's time resolution.
        std::fs::write(&path, "[ ]").unwrap();
        assert_eq!(watch.changed(), [data::SHELF]);

        std::fs::remove_file(&path).unwrap();
        assert_eq!(watch.changed(), [data::SHELF]);
        assert!(watch.changed().is_empty());
    }
}
