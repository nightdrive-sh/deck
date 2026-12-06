//! `deck merge NAME BASE MINE THEIRS`: one of Deck's data files ([`crate::data`]) edited
//! on two computers, merged into one. A sync calls it (Nightdrive's Hub does) when both
//! computers changed the file since the version they last agreed on (BASE, `""` when there
//! is none); Deck itself never needs it. Deck knows its files, so the merge is here rather
//! than in the sync:
//!
//! - the shelf, favourite genres and your own genres: what either side added or removed
//!   ([`three_way`]);
//! - the Curated list: the newer round whole; within the same round, the albums rejected on
//!   either side stay out;
//! - the Curated history: every suggestion, rejected if either side rejected it;
//! - what you played (`history.json`): every listen on either side, newest first;
//! - what you listened to (`listened.json`): every track that played, on either side.
//!
//! The merged file goes to stdout in the form Deck writes it. A file Deck doesn't know or
//! can't read is an error, and then the sync keeps both sides.

mod three_way;

use std::{collections::BTreeMap, path::Path};

use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use self::three_way::Items;
use crate::{data, genres, history, listened, lists, shelf};

/// Reads the three files and prints the merge. A missing base is no base.
pub fn print(name: &str, base: Option<&Path>, mine: &Path, theirs: &Path) -> Result<()> {
    let read = |path: &Path| -> Result<String> {
        std::fs::read_to_string(path).with_context(|| format!("cannot open {}", path.display()))
    };
    let base = match base {
        Some(path) if path.exists() => Some(read(path)?),
        _ => None,
    };
    let merged = merge(name, base.as_deref(), &read(mine)?, &read(theirs)?)?;
    print!("{merged}");
    Ok(())
}

/// Merges the data file `name`'s three versions into Deck's own form of it.
pub fn merge(name: &str, base: Option<&str>, mine: &str, theirs: &str) -> Result<String> {
    if !data::FILES.contains(&name) {
        bail!(
            "deck merge doesn't know {name:?}: it merges {}",
            data::FILES.join(", ")
        );
    }
    let parse = |text: &str, side: &str| -> Result<Value> {
        serde_json::from_str(text).with_context(|| format!("{side}'s {name} is broken"))
    };
    let base = base
        .map(|text| parse(text, "the base"))
        .transpose()?
        .unwrap_or(Value::Null);
    let (mine, theirs) = (parse(mine, "this side")?, parse(theirs, "the other side")?);
    let (b, m, t) = (&base, &mine, &theirs);
    match name {
        data::SHELF => finish::<Vec<shelf::Entry>>(list(b, m, t, &by("uri"))?),
        data::FAVORITES => {
            let merged = field("favorites", b, m, t, &by_itself())?;
            finish::<genres::FavoritesFile>(merged)
        }
        data::MY_GENRES => finish::<genres::MyGenresFile>(field("genres", b, m, t, &by("id"))?),
        data::CURATED => finish::<lists::CuratedFile>(curated(b, m, t)?),
        data::CURATED_HISTORY => {
            let items = Items {
                key: Box::new(|v| Some(format!("{}\n{}", text(v, "uri")?, text(v, "round")?))),
                both: rejected_on_either,
            };
            finish::<Vec<lists::HistoryEntry>>(list(b, m, t, &items)?)
        }
        data::HISTORY => {
            // A listen is an album at a time; one played again soon after moves (a new time).
            let items = Items {
                key: Box::new(|v| Some(format!("{}\n{}", text(v, "uri")?, v["at"].as_u64()?))),
                both: keep_mine,
            };
            let played: Vec<history::Played> =
                serde_json::from_value(list(b, m, t, &items)?).context(NOT_DECKS)?;
            finish::<Vec<history::Played>>(serde_json::to_value(history::settle(played))?)
        }
        _ => finish::<BTreeMap<String, listened::AlbumPlays>>(three_way::map(b, m, t, plays)),
    }
}

const NOT_DECKS: &str = "the merge is not a file Deck reads";

/// Deck's own form of the merged file: read as Deck reads it, so a merge never makes a
/// file Deck can't, and written as Deck writes it.
fn finish<T: DeserializeOwned + Serialize>(merged: Value) -> Result<String> {
    let file: T = serde_json::from_value(merged).context(NOT_DECKS)?;
    let mut json = serde_json::to_string_pretty(&file)?;
    json.push('\n');
    Ok(json)
}

fn text(value: &Value, field: &str) -> Option<String> {
    value.get(field)?.as_str().map(str::to_owned)
}

/// Items matched by a string field. One edited on both sides is this side's.
fn by(field: &'static str) -> Items {
    Items {
        key: Box::new(move |v| text(v, field)),
        both: keep_mine,
    }
}

/// A list of strings, each its own key (genre ids).
fn by_itself() -> Items {
    Items {
        key: Box::new(|v| v.as_str().map(str::to_owned)),
        both: keep_mine,
    }
}

fn keep_mine(mine: &Value, _theirs: &Value) -> Value {
    mine.clone()
}

fn items_of(value: &Value) -> Result<&[Value]> {
    match value {
        Value::Null => Ok(&[]),
        Value::Array(items) => Ok(items),
        _ => bail!("not a list: {value}"),
    }
}

fn list(base: &Value, mine: &Value, theirs: &Value, items: &Items) -> Result<Value> {
    let merged = three_way::list(items_of(base)?, items_of(mine)?, items_of(theirs)?, items)?;
    Ok(Value::Array(merged))
}

/// An object whose one field is a list (`{"favorites": [...]}`).
fn field(name: &str, base: &Value, mine: &Value, theirs: &Value, items: &Items) -> Result<Value> {
    let of = |value: &Value| value.get(name).cloned().unwrap_or(Value::Null);
    let merged = list(&of(base), &of(mine), &of(theirs), items)?;
    Ok(serde_json::json!({ name: merged }))
}

/// The Curated list: a new round replaces the list whole, so the newer one wins; the same
/// round on both sides is merged album by album (a rejection removes one, the rough genres
/// change one).
fn curated(base: &Value, mine: &Value, theirs: &Value) -> Result<Value> {
    let created = |v: &Value| v.get("created").and_then(Value::as_str).map(str::to_owned);
    let (mine_created, theirs_created) = (created(mine), created(theirs));
    if mine_created != theirs_created {
        let time = |c: &Option<String>| c.as_deref().and_then(|c| c.parse::<Timestamp>().ok());
        let mine_newer = match (time(&mine_created), time(&theirs_created)) {
            (Some(m), Some(t)) => m > t,
            _ => mine_created > theirs_created,
        };
        return Ok(if mine_newer { mine } else { theirs }.clone());
    }
    // A base of another round knows nothing of this one's albums.
    let base = if created(base) == mine_created {
        base
    } else {
        &Value::Null
    };
    let albums = |v: &Value| v.get("albums").cloned().unwrap_or(Value::Null);
    let merged = list(&albums(base), &albums(mine), &albums(theirs), &by("uri"))?;
    let mut out = theirs.clone();
    out["albums"] = merged;
    Ok(out)
}

fn rejected_on_either(mine: &Value, theirs: &Value) -> Value {
    let mut out = mine.clone();
    let rejected = [mine, theirs]
        .iter()
        .any(|v| v["rejected"].as_bool() == Some(true));
    out["rejected"] = Value::Bool(rejected);
    out
}

/// One album's plays from both sides: every track that played, the track count once
/// either side knows it, listened once either side says so.
fn plays(mine: &Value, theirs: &Value) -> Value {
    let mut played: Vec<Value> = mine["played"].as_array().cloned().unwrap_or_default();
    for track in theirs["played"].as_array().into_iter().flatten() {
        if !played.contains(track) {
            played.push(track.clone());
        }
    }
    let tracks = |v: &Value| v["tracks"].as_u64().unwrap_or_default();
    let listened = |v: &Value| v["listened"].as_bool().unwrap_or_default();
    serde_json::json!({
        "tracks": tracks(mine).max(tracks(theirs)),
        "played": played,
        "listened": listened(mine) || listened(theirs),
    })
}

#[cfg(test)]
mod tests;
