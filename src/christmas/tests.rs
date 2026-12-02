use super::*;

fn day(month: i8, day: i8) -> Date {
    Date::new(2026, month, day).unwrap()
}

#[test]
fn the_list_parses() {
    assert!(tracks().len() >= 150);
    assert_eq!(genre().seeds.len(), tracks().len());
}

#[test]
fn season_runs_from_mid_november_to_epiphany() {
    assert!(!in_season(day(11, 14)));
    assert!(in_season(day(11, 15)));
    assert!(in_season(day(12, 24)));
    assert!(in_season(day(1, 1)));
    assert!(in_season(day(1, 6)));
    assert!(!in_season(day(1, 7)));
    assert!(!in_season(day(7, 1)));
}

#[test]
fn page_starts_from_the_seed_and_holds_every_song_once() {
    let seed = tracks()[10].uri.clone();
    let page = page(&seed, &[], 42);
    assert_eq!(page[0].uri, seed);
    assert_eq!(page.len(), tracks().len());
    let uris: HashSet<&str> = page.iter().map(|t| t.uri.as_str()).collect();
    assert_eq!(uris.len(), tracks().len());
}

#[test]
fn page_leaves_out_what_came_before() {
    let previous: Vec<String> = tracks()[..20].iter().map(|t| t.uri.clone()).collect();
    let page = page(&previous[0], &previous, 7);
    assert_eq!(page.len(), tracks().len() - 20);
    assert!(page.iter().all(|t| !previous.contains(&t.uri)));
}

#[test]
fn shuffle_depends_on_the_random_number() {
    let seed = tracks()[0].uri.clone();
    let a: Vec<String> = page(&seed, &[], 1).into_iter().map(|t| t.uri).collect();
    let b: Vec<String> = page(&seed, &[], 2).into_iter().map(|t| t.uri).collect();
    assert_ne!(a, b);
}

#[test]
fn parse_refuses_a_song_twice_and_a_wrong_uri() {
    let song = r#"{"uri":"spotify:track:2FRnf9qhLbvw8fu4IBXx78","name":"Last Christmas","artist":"Wham!","artist_uri":"","album":{"uri":"spotify:album:6egzU9NKfora01qaNbvwfZ","name":"LAST CHRISTMAS"}}"#;
    assert!(parse(&format!("[{song}]")).is_ok());
    assert!(parse(&format!("[{song},{song}]")).is_err());
    assert!(
        parse(&format!(
            "[{}]",
            song.replace("spotify:track:", "spotify:album:")
        ))
        .is_err()
    );
    assert!(parse("[]").is_err());
}
