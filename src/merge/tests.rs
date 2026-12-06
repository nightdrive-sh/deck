use serde_json::{Value, json};

use super::merge;
use crate::data;

fn run(name: &str, base: Option<Value>, mine: Value, theirs: Value) -> Value {
    let base = base.map(|b| b.to_string());
    let merged = merge(
        name,
        base.as_deref(),
        &mine.to_string(),
        &theirs.to_string(),
    )
    .unwrap();
    assert!(
        merged.ends_with("}\n") || merged.ends_with("]\n"),
        "{merged}"
    );
    serde_json::from_str(&merged).unwrap()
}

fn album(id: &str) -> Value {
    json!({"uri": format!("spotify:album:{id}"), "name": id, "artist": "A", "artist_id": "a", "year": 1975})
}

fn uris(list: &Value) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|a| {
            a["uri"]
                .as_str()
                .unwrap()
                .rsplit(':')
                .next()
                .unwrap()
                .to_owned()
        })
        .collect()
}

#[test]
fn shelf_keeps_what_either_side_added_and_drops_what_either_removed() {
    let base = json!([album("a"), album("b"), album("c")]);
    // Here: b removed, d added. There: c removed, e added.
    let mine = json!([album("a"), album("c"), album("d")]);
    let theirs = json!([album("a"), album("b"), album("e")]);
    let merged = run(data::SHELF, Some(base), mine, theirs);
    assert_eq!(uris(&merged), ["a", "e", "d"]);
}

#[test]
fn shelf_without_a_base_is_everything_on_either_side() {
    let mine = json!([album("a"), album("b")]);
    let theirs = json!([album("c"), album("a")]);
    let merged = run(data::SHELF, None, mine, theirs);
    assert_eq!(uris(&merged), ["c", "a", "b"]);
}

#[test]
fn an_edit_beats_a_removal() {
    let base = json!([album("a")]);
    let mut edited = album("a");
    edited["year"] = json!(1976);
    let merged = run(data::SHELF, Some(base), json!([]), json!([edited]));
    assert_eq!(merged[0]["year"], 1976);
}

#[test]
fn the_merge_is_written_as_deck_writes_the_file() {
    let base = json!([album("a")]).to_string();
    let mine = json!([album("a"), album("b")]).to_string();
    let merged = merge(data::SHELF, Some(&base), &mine, &base).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shelf.json");
    std::fs::write(&path, &merged).unwrap();
    let shelf = crate::shelf::Shelf::load(&path).unwrap();
    assert_eq!(shelf.albums().len(), 2);
    // Pretty JSON in the fields' own order, as `Shelf` saves it.
    assert!(
        merged.starts_with("[\n  {\n    \"uri\": \"spotify:album:a\",\n    \"name\""),
        "{merged}"
    );
}

#[test]
fn favourite_genres_merge_as_a_set() {
    let base = json!({"favorites": ["lofi", "synthwave"]});
    let mine = json!({"favorites": ["lofi", "jazz"]});
    let theirs = json!({"favorites": ["lofi", "synthwave", "soul"]});
    let merged = run(data::FAVORITES, Some(base), mine, theirs);
    assert_eq!(merged, json!({"favorites": ["lofi", "soul", "jazz"]}));
}

#[test]
fn own_genres_merge_by_id() {
    let genre = |id: &str| json!({"id": id, "name": id, "seeds": [{"uri": "spotify:track:x", "name": "x"}]});
    let merged = run(
        data::MY_GENRES,
        Some(json!({"genres": [genre("a")]})),
        json!({"genres": [genre("a"), genre("b")]}),
        json!({"genres": []}),
    );
    assert_eq!(merged["genres"].as_array().unwrap().len(), 1);
    assert_eq!(merged["genres"][0]["id"], "b");
}

fn curated(created: &str, albums: &[&str]) -> Value {
    let albums: Vec<Value> = albums.iter().map(|id| album(id)).collect();
    json!({"round": "2026-W49", "created": created, "albums": albums})
}

#[test]
fn the_newer_curated_round_wins_whole() {
    let old = "2026-11-23T09:00:00+02:00";
    let new = "2026-11-30T09:00:00+02:00";
    let merged = run(
        data::CURATED,
        Some(curated(old, &["a", "b"])),
        curated(old, &["a"]),
        curated(new, &["x", "y"]),
    );
    assert_eq!(merged["created"], new);
    assert_eq!(uris(&merged["albums"]), ["x", "y"]);
}

#[test]
fn rejections_on_both_sides_of_one_round_all_stay_out() {
    let at = "2026-11-30T09:00:00+02:00";
    let merged = run(
        data::CURATED,
        Some(curated(at, &["a", "b", "c"])),
        curated(at, &["a", "c"]),
        curated(at, &["a", "b"]),
    );
    assert_eq!(uris(&merged["albums"]), ["a"]);
}

#[test]
fn a_suggestion_rejected_on_either_side_is_rejected() {
    let entry = |rejected: bool, name: &str| json!({"uri": "spotify:album:a", "name": name, "artist": "A", "round": "2026-W49", "rejected": rejected});
    let base = json!([entry(false, "a")]);
    // Both changed it: here rejected, there renamed.
    let merged = run(
        data::CURATED_HISTORY,
        Some(base),
        json!([entry(true, "a")]),
        json!([entry(false, "a2")]),
    );
    assert_eq!(merged.as_array().unwrap().len(), 1);
    assert_eq!(merged[0]["rejected"], true);
}

#[test]
fn history_keeps_every_listen_on_either_side_newest_first() {
    let play = |id: &str, at: u64| json!({"uri": id, "name": id, "artist": "A", "at": at});
    let day = 24 * 60 * 60;
    // A listen a day before is its own; here b was played, there a again a day later and c.
    let base = json!([play("a", day)]);
    let mine = json!([play("b", 3 * day), play("a", day)]);
    let theirs = json!([play("a", 2 * day), play("c", 2 * day - 10), play("a", day)]);
    let merged = run(data::HISTORY, Some(base), mine, theirs);
    let order: Vec<_> = merged
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["uri"].as_str().unwrap().to_owned(),
                p["at"].as_u64().unwrap(),
            )
        })
        .collect();
    let at = |id: &str, at: u64| (id.to_owned(), at);
    assert_eq!(
        order,
        [
            at("b", 3 * day),
            at("a", 2 * day),
            at("c", 2 * day - 10),
            at("a", day)
        ]
    );
}

#[test]
fn an_album_played_again_soon_after_on_both_sides_is_one_listen_at_the_latest() {
    let play = |at: u64| json!({"uri": "a", "name": "a", "artist": "A", "at": at});
    // Both moved the listen at 100 up: here to 500, there to 400.
    let merged = run(
        data::HISTORY,
        Some(json!([play(100)])),
        json!([play(500)]),
        json!([play(400)]),
    );
    assert_eq!(merged, json!([play(500)]));
}

#[test]
fn listened_keeps_every_track_played_on_either_side() {
    let plays = |tracks: u64, played: &[&str], listened: bool| json!({"tracks": tracks, "played": played, "listened": listened});
    let merged = run(
        data::LISTENED,
        Some(json!({"x": plays(0, &["1"], false)})),
        json!({"x": plays(4, &["1", "2"], false), "y": plays(1, &["9"], true)}),
        json!({"x": plays(0, &["1", "3"], true)}),
    );
    assert_eq!(merged["x"], plays(4, &["1", "2", "3"], true));
    assert_eq!(merged["y"], plays(1, &["9"], true));
}

#[test]
fn an_unknown_file_or_a_broken_side_is_an_error() {
    let error = merge("config.toml", None, "[]", "[]").unwrap_err();
    assert!(format!("{error:#}").contains("doesn't know"), "{error:#}");
    let error = merge(data::SHELF, None, "[", "[]").unwrap_err();
    assert!(
        format!("{error:#}").contains("this side's shelf.json is broken"),
        "{error:#}"
    );
    // Parses as JSON, but not as a shelf.
    assert!(merge(data::SHELF, None, "[{\"uri\": 1}]", "[]").is_err());
    assert!(merge(data::SHELF, None, "{}", "[]").is_err());
}
