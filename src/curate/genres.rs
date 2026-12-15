//! The rough genre of each Curated album ("jazz", "soul"), in coarse words
//! ([`crate::coarse_genre`]). The curator gives each candidate a genre (`genre` in
//! `deck curate submit`'s input), since Spotify no longer gives its own apps the
//! artists' genres. They are kept in `curated.json`; a list written before the curator
//! gave genres shows none.

use crate::coarse_genre::coarse;

/// The curator's genre as coarse words: "soft rock, jazz" is read as two genres.
pub(super) fn from_curator(genre: &str) -> Vec<String> {
    let genres: Vec<String> = genre
        .split([',', '/', ';'])
        .map(str::trim)
        .filter(|g| !g.is_empty())
        .map(str::to_owned)
        .collect();
    words(&genres)
}

fn words(genres: &[String]) -> Vec<String> {
    coarse(genres).into_iter().map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curators_genre_is_split_and_made_coarse() {
        assert_eq!(from_curator("vocal jazz"), ["jazz"]);
        assert_eq!(from_curator("soft rock, jazz"), ["rock", "jazz"]);
        assert_eq!(from_curator(" neo soul / r&b "), ["soul"]);
        assert_eq!(from_curator("indie / dream pop"), ["indie", "dream pop"]);
        assert!(from_curator("").is_empty());
    }
}
