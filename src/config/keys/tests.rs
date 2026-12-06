use std::{fs, os::unix::fs::PermissionsExt, path::Path};

use super::*;

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn write(dir: &Path, name: &str, text: &str) {
    fs::write(dir.join(name), text).unwrap();
}

fn read(dir: &Path, name: &str) -> String {
    fs::read_to_string(dir.join(name)).unwrap()
}

#[test]
fn keys_come_from_keys_toml_and_settings_from_config_toml() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "config.toml",
        "bitrate = 320\nlastfm_user = \"me\"\n",
    );
    write(
        dir.path(),
        FILE,
        "client_id = \"abc\"\nlastfm_api_key = \"key\"\n",
    );
    let config = Config::load_from(dir.path()).unwrap();
    assert_eq!(config.client_id.as_deref(), Some("abc"));
    assert_eq!(config.lastfm_api_key.as_deref(), Some("key"));
    assert_eq!(config.lastfm_user.as_deref(), Some("me"));
    assert_eq!(config.bitrate, super::super::Bitrate::Kbps320);
    assert_eq!(
        read(dir.path(), "config.toml"),
        "bitrate = 320\nlastfm_user = \"me\"\n"
    );
}

#[test]
fn keys_in_config_toml_move_to_keys_toml_and_the_rest_stays_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let old = "# my settings\nclient_id = \"abc\"\nbitrate = 320 # loud\n  lastfm_api_key=\"key\"\nlastfm_user = \"me\"\n";
    write(dir.path(), "config.toml", old);
    let config = Config::load_from(dir.path()).unwrap();
    assert_eq!(config.client_id.as_deref(), Some("abc"));
    assert_eq!(config.lastfm_api_key.as_deref(), Some("key"));

    assert_eq!(
        read(dir.path(), "config.toml"),
        "# my settings\nbitrate = 320 # loud\nlastfm_user = \"me\"\n"
    );
    let keys: Keys = toml::from_str(&read(dir.path(), FILE)).unwrap();
    assert_eq!(keys.client_id.as_deref(), Some("abc"));
    assert_eq!(keys.lastfm_api_key.as_deref(), Some("key"));
    assert_eq!(mode(&dir.path().join(FILE)), 0o600);

    // A second start finds nothing to move and reads the same.
    let again = Config::load_from(dir.path()).unwrap();
    assert_eq!(again.client_id.as_deref(), Some("abc"));
}

#[test]
fn a_key_added_to_config_toml_later_replaces_keys_tomls() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "config.toml",
        "bitrate = 96\nclient_id = \"new\"\n",
    );
    write(
        dir.path(),
        FILE,
        "client_id = \"old\"\nlastfm_api_key = \"key\"\n",
    );
    let config = Config::load_from(dir.path()).unwrap();
    assert_eq!(config.client_id.as_deref(), Some("new"));
    assert_eq!(config.lastfm_api_key.as_deref(), Some("key"));
    assert_eq!(read(dir.path(), "config.toml"), "bitrate = 96\n");
    let keys: Keys = toml::from_str(&read(dir.path(), FILE)).unwrap();
    assert_eq!(keys.client_id.as_deref(), Some("new"));
    assert_eq!(keys.lastfm_api_key.as_deref(), Some("key"));
}

#[test]
fn keys_written_in_a_form_deck_cant_take_out_stay_and_still_work() {
    let dir = tempfile::tempdir().unwrap();
    let old = "\"client_id\" = \"abc\"\n";
    write(dir.path(), "config.toml", old);
    let config = Config::load_from(dir.path()).unwrap();
    assert_eq!(config.client_id.as_deref(), Some("abc"));
    assert_eq!(read(dir.path(), "config.toml"), old);
}

#[test]
fn a_broken_keys_file_is_an_error_and_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "config.toml", "client_id = \"abc\"\n");
    write(dir.path(), FILE, "client_id = \n");
    let error = Config::load_from(dir.path()).unwrap_err();
    assert!(format!("{error:#}").contains("keys file"), "{error:#}");
    assert_eq!(read(dir.path(), FILE), "client_id = \n");
    assert_eq!(read(dir.path(), "config.toml"), "client_id = \"abc\"\n");
}

#[test]
fn an_unknown_key_in_keys_toml_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), FILE, "bitrate = 320\n");
    let error = Config::load_from(dir.path()).unwrap_err();
    assert!(format!("{error:#}").contains("unknown field"), "{error:#}");
}

#[test]
fn a_keys_file_others_can_read_is_made_the_owners_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    write(dir.path(), FILE, "client_id = \"abc\"\n");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    Config::load_from(dir.path()).unwrap();
    assert_eq!(mode(&path), 0o600);
}

#[test]
fn no_files_mean_no_keys_and_nothing_written() {
    let dir = tempfile::tempdir().unwrap();
    let config = Config::load_from(dir.path()).unwrap();
    assert!(config.client_id.is_none());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}
