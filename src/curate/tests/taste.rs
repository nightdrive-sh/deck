//! The taste profile and the taste notes.

use serde_json::Value;

use super::*;
use crate::curate::taste::{profile, taste_notes};

#[test]
fn profile_is_deck_s_own_data_and_the_notes() {
    let shelf = [album("avalon", "Roxy Music", "Avalon", Some(1982))];
    let past = [history("spotify:album:avalon", "Roxy Music", "Avalon")];
    let taste = profile(
        Some("Sophisti-pop".to_owned()),
        &[played("Ultra Bra", "Kroketti")],
        vec!["Gene Clark – No Other".to_owned()],
        &shelf,
        &past,
    )
    .unwrap();
    let json: Value = serde_json::to_value(&taste).unwrap();
    let keys: Vec<&str> = json
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "history",
            "not_on_spotify",
            "notes",
            "played_in_deck",
            "shelf"
        ]
    );
    assert_eq!(json["played_in_deck"][0], "Ultra Bra – Kroketti");
    assert_eq!(json["shelf"][0]["album"], "Avalon");
    assert_eq!(json["history"][0]["on_shelf"], true);
}

#[test]
fn profile_needs_something_to_go_on() {
    let error = profile(None, &[], vec![], &[], &[]).unwrap_err();
    assert!(
        format!("{error:#}").contains("~/.config/deck/taste.md"),
        "{error:#}"
    );
    // The notes alone are enough.
    let json =
        serde_json::to_value(profile(Some("Folk".to_owned()), &[], vec![], &[], &[]).unwrap())
            .unwrap();
    assert_eq!(json["notes"], "Folk");
}

#[test]
fn taste_notes_are_optional() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("taste.md");
    assert_eq!(taste_notes(&path).unwrap(), None);
    std::fs::write(&path, " \n").unwrap();
    assert_eq!(taste_notes(&path).unwrap(), None);
    std::fs::write(&path, "Late-60s folk rock\n").unwrap();
    assert_eq!(
        taste_notes(&path).unwrap().as_deref(),
        Some("Late-60s folk rock")
    );
}
