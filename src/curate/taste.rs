//! `deck taste`: the taste profile the curator reads, from what Deck itself knows (the
//! shelf, the albums played in Deck, earlier lists) and your own words in `taste.md`.

use std::{
    io,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use serde::Serialize;

use super::SearchCache;
use crate::{
    catalog::Album,
    config,
    history::{HistoryFile, Played},
    listened::Listened,
    lists::{CuratedFiles, HistoryEntry, same_album},
    shelf::Shelf,
    store::unix_now,
};

/// `deck taste`: prints the taste profile as JSON.
pub async fn taste() -> Result<()> {
    let not_on_spotify = SearchCache::load(&SearchCache::default_path()?, unix_now())
        .not_found
        .iter()
        .map(|n| format!("{} – {}", n.artist, n.album))
        .collect();
    let profile = profile(
        taste_notes(&taste_notes_path()?)?,
        &HistoryFile::default_path()?.load(),
        not_on_spotify,
        &load_shelf()?,
        &CuratedFiles::default_paths()?.history()?,
    )?;
    println!("{}", serde_json::to_string_pretty(&profile)?);
    Ok(())
}

/// The profile from its parts, or an error when there is nothing to go on.
pub(super) fn profile(
    notes: Option<String>,
    played: &[Played],
    not_on_spotify: Vec<String>,
    shelf: &[Album],
    history: &[HistoryEntry],
) -> Result<Taste> {
    if notes.is_none() && shelf.is_empty() && played.is_empty() {
        bail!(
            "Curated has nothing to go on yet. Write a few lines about the music you like in \
             ~/.config/deck/taste.md, or put some albums on your shelf, or play some in Deck"
        );
    }
    Ok(Taste {
        notes,
        played_in_deck: played
            .iter()
            .map(|p| format!("{} – {}", p.artist, p.name))
            .collect(),
        not_on_spotify,
        shelf: shelf
            .iter()
            .map(|a| ShelfAlbum {
                artist: a.artist.clone(),
                album: a.name.clone(),
                year: a.year,
            })
            .collect(),
        history: history
            .iter()
            .map(|h| PastSuggestion {
                artist: h.artist.clone(),
                album: h.name.clone(),
                round: h.round.clone(),
                rejected: h.rejected,
                on_shelf: shelf
                    .iter()
                    .any(|a| a.uri == h.uri || same_album(&a.artist, &a.name, &h.artist, &h.name)),
            })
            .collect(),
    })
}

/// The albums `listened.json` says you have listened to in Deck, for the check. That
/// file knows only their URIs, so they match the album found on Spotify, not names.
pub(super) fn listened_in_deck(listened: &Listened) -> Vec<Played> {
    listened
        .iter()
        .filter(|(_, plays)| plays.listened)
        .map(|(uri, _)| Played {
            uri: uri.clone(),
            name: String::new(),
            artist: String::new(),
            at: 0,
        })
        .collect()
}

/// Your own words about your taste, for the curator: Deck's setup writes them with you,
/// and you can edit them any time.
fn taste_notes_path() -> Result<PathBuf> {
    Ok(config::config_dir()?.join("taste.md"))
}

/// The notes, or `None` if there are none (no file, or an empty one).
pub(super) fn taste_notes(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text.trim().to_owned()).filter(|t| !t.is_empty())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

/// The shelf, read-only. A broken shelf is an error: the check does not work without it.
pub(super) fn load_shelf() -> Result<Vec<Album>> {
    Ok(Shelf::load(&Shelf::default_path()?)?.albums().to_vec())
}

#[derive(Debug, Serialize)]
pub(super) struct Taste {
    /// Your own words about your taste (`taste.md`), if you have written any.
    #[serde(skip_serializing_if = "Option::is_none")]
    notes: Option<String>,
    /// The albums played in Deck in the last 30 days, newest first ("Artist – Album").
    played_in_deck: Vec<String>,
    /// Candidates of earlier runs that were not found on Spotify ("Artist – Album").
    not_on_spotify: Vec<String>,
    shelf: Vec<ShelfAlbum>,
    history: Vec<PastSuggestion>,
}

#[derive(Debug, Serialize)]
struct ShelfAlbum {
    artist: String,
    album: String,
    year: Option<u16>,
}

#[derive(Debug, Serialize)]
struct PastSuggestion {
    artist: String,
    album: String,
    round: String,
    rejected: bool,
    on_shelf: bool,
}
