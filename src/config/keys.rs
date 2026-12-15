//! API keys (`~/.config/deck/keys.toml`): your own Spotify app's Client ID, kept apart from the settings in `config.toml` so that the settings can be
//! shared between computers and the keys never are. The file is the owner's only (0600).
//!
//! Older Decks kept the key in `config.toml`, and older setup steps still add them there.
//! They are read from there, and moved at every start: written to `keys.toml` and their
//! lines taken out of `config.toml`, the rest of it (its comments too) as it was. A key
//! found in `config.toml` was put there after the last move, so it is the newer one and
//! replaces `keys.toml`'s. A move that can't be done is logged, and the keys work from
//! `config.toml` as before.

use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize, de::IgnoredAny};

use super::Config;
use crate::store::{write_atomic, write_private};

pub const FILE: &str = "keys.toml";

const HEADER: &str = "# Deck's API keys. Keep this file to yourself: don't share or sync it.\n";

/// An unknown key is an error, as in `config.toml`.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keys {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// The Last.fm key Deck no longer uses: ignored, and left out when the file is
    /// written again.
    #[serde(default, rename = "lastfm_api_key", skip_serializing)]
    _old_key: IgnoredAny,
}

/// Puts the keys into the settings read from `config.toml` in `dir`, moving those still in
/// `config.toml` to `keys.toml` first.
pub fn apply(config: &mut Config, dir: &Path) -> Result<()> {
    let path = dir.join(FILE);
    let mut keys = load(&path)?;
    if let Some(old) = &config.client_id {
        match move_key(dir, &keys, old) {
            Ok(moved) => keys = moved,
            Err(e) => log::warn!("could not move the key out of config.toml: {e:#}"),
        }
    }
    config.client_id = config.client_id.take().or(keys.client_id);
    Ok(())
}

/// Reads `keys.toml`. A missing file means no keys; a broken one is an error and is left
/// alone. A file others can read is made the owner's only.
fn load(path: &Path) -> Result<Keys> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Keys::default()),
        Err(e) => return Err(e).with_context(|| format!("cannot open {}", path.display())),
    };
    restrict(path);
    toml::from_str(&text).with_context(|| format!("keys file {} is invalid", path.display()))
}

fn restrict(path: &Path) {
    let open = std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o077 != 0);
    if open && let Err(e) = std::fs::set_permissions(path, PermissionsExt::from_mode(0o600)) {
        log::warn!("cannot make {} the owner's only: {e}", path.display());
    }
}

/// Moves the Client ID found in `config.toml` (`old`) to `keys.toml`, over what it had.
/// It leaves `config.toml` only once `keys.toml` is saved. Returns the keys in `keys.toml`.
fn move_key(dir: &Path, keys: &Keys, old: &str) -> Result<Keys> {
    let merged = Keys {
        client_id: Some(old.to_owned()),
        ..Keys::default()
    };
    let path = dir.join(FILE);
    if merged.client_id != keys.client_id {
        let text = format!("{HEADER}{}", toml::to_string(&merged)?);
        write_private(&path, text.as_bytes())
            .with_context(|| format!("cannot save {}", path.display()))?;
    }
    strip_config(&config_path(dir))?;
    log::info!("moved client_id from config.toml to {FILE}");
    Ok(merged)
}

fn config_path(dir: &Path) -> PathBuf {
    dir.join("config.toml")
}

/// Takes the `client_id` line out of `config.toml`. The result must read as the same
/// settings without it, or the file is left as it is (a key written over several lines,
/// say).
fn strip_config(path: &Path) -> Result<()> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("cannot open {}", path.display()))?;
    let kept: String = text
        .split_inclusive('\n')
        .filter(|line| !sets(line, "client_id"))
        .collect();
    let before: Config = toml::from_str(&text)?;
    let after: Config = toml::from_str(&kept)
        .with_context(|| format!("{} would not read without the keys", path.display()))?;
    let same = after.bitrate == before.bitrate && after.client_id.is_none();
    anyhow::ensure!(
        same,
        "{} has its keys in a form Deck can't take out",
        path.display()
    );
    write_atomic(path, kept.as_bytes()).with_context(|| format!("cannot save {}", path.display()))
}

/// Whether the line sets the key `name` (`name = …`, spaces allowed around it).
fn sets(line: &str, name: &str) -> bool {
    line.trim_start()
        .strip_prefix(name)
        .is_some_and(|rest| rest.trim_start().starts_with('='))
}

#[cfg(test)]
mod tests;
