//! Christmas: songs picked by Claude (`christmas/christmas.json`, compiled in), played as
//! a radio of their own in the Christmas season. Deck is about albums, but Christmas is
//! the exception: Christmas albums are mostly a few good songs among filler, so this is a
//! list of songs instead.
//!
//! The list is a genre that is not in the catalog ([`genre`], found by `genres::find`
//! under [`ID`]), so the radio's playback, view, history and refill all work as for any
//! genre. Only its pages come from here instead of a Spotify station ([`page`]).

use std::{collections::HashSet, sync::OnceLock};

use anyhow::{Context, Result, bail};
use jiff::civil::Date;
use serde_json::json;

use crate::{
    genres::{Genre, Seed},
    radio::Track,
};

/// The genre id of the Christmas radio (`deck ctl radio christmas`).
pub const ID: &str = "christmas";

const LIST: &str = include_str!("../christmas/christmas.json");

/// The season, as (month, day): from mid-November, when Christmas music starts to be
/// wanted, to Epiphany. Outside it the list still plays when asked; the window only
/// shows it in the season.
const SEASON_START: (i8, i8) = (11, 15);
const SEASON_END: (i8, i8) = (1, 6);

/// The list, in Claude's order.
pub fn tracks() -> &'static [Track] {
    static TRACKS: OnceLock<Vec<Track>> = OnceLock::new();
    TRACKS.get_or_init(|| parse(LIST).expect("christmas/christmas.json is invalid"))
}

/// The list as a genre whose seeds are its songs, so a radio started without a song
/// starts from a random one.
pub fn genre() -> &'static Genre {
    static GENRE: OnceLock<Genre> = OnceLock::new();
    GENRE.get_or_init(|| Genre {
        id: ID.to_owned(),
        name: "christmas".to_owned(),
        seeds: tracks()
            .iter()
            .map(|t| Seed {
                uri: t.uri.clone(),
                name: format!("{} – {}", t.artist, t.name),
            })
            .collect(),
    })
}

pub fn in_season(date: Date) -> bool {
    let day = (date.month(), date.day());
    day >= SEASON_START || day <= SEASON_END
}

/// A page of the Christmas radio: the seed first, then the songs not in `previous` in a
/// random order (`random`, as `genres::random` gives it). A seed already in `previous`
/// is left out like the others.
pub fn page(seed: &str, previous: &[String], random: u64) -> Vec<Track> {
    let previous: HashSet<&str> = previous.iter().map(String::as_str).collect();
    let fresh = |t: &&Track| !previous.contains(t.uri.as_str());
    let first = tracks().iter().filter(fresh).find(|t| t.uri == seed);
    let mut rest: Vec<Track> = tracks()
        .iter()
        .filter(fresh)
        .filter(|t| t.uri != seed)
        .cloned()
        .collect();
    shuffle(&mut rest, random);
    first.cloned().into_iter().chain(rest).collect()
}

/// Fisher–Yates with xorshift, seeded by `random`.
fn shuffle<T>(items: &mut [T], random: u64) {
    let mut x = random | 1;
    for i in (1..items.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        items.swap(i, (x % (i as u64 + 1)) as usize);
    }
}

/// `deck christmas --json`: whether it is the season today, and the list.
pub fn print_json() -> Result<()> {
    let today = jiff::Zoned::now().date();
    let out = json!({ "season": in_season(today), "tracks": tracks() });
    println!("{out}");
    Ok(())
}

/// Parses and checks the list: track URIs, each song once.
fn parse(text: &str) -> Result<Vec<Track>> {
    let tracks: Vec<Track> = serde_json::from_str(text).context("invalid Christmas list")?;
    if tracks.is_empty() {
        bail!("the Christmas list is empty");
    }
    let mut uris = HashSet::new();
    for track in &tracks {
        let id = track.uri.strip_prefix("spotify:track:").unwrap_or_default();
        if id.len() != 22 || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
            bail!("{} is not a track URI", track.uri);
        }
        if !uris.insert(track.uri.as_str()) {
            bail!("{} is in the list twice", track.uri);
        }
    }
    Ok(tracks)
}

#[cfg(test)]
mod tests;
