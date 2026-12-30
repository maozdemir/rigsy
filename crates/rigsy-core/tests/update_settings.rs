use rigsy_core::profile::Store;
use std::fs;

#[test]
fn checks_are_enabled_by_default_and_in_old_settings() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let store = Store::open(dir.path().to_owned());
    let default = toml::Value::try_from(store.settings()).unwrap();
    assert_eq!(default.get("check_updates").and_then(toml::Value::as_bool), Some(true));

    fs::write(dir.path().join("settings.toml"), "active = 'Work'\nfollow_apps = true").unwrap();
    let old = toml::Value::try_from(store.settings()).unwrap();
    assert_eq!(old.get("active").and_then(toml::Value::as_str), Some("Work"));
    assert_eq!(old.get("follow_apps").and_then(toml::Value::as_bool), Some(true));
    assert_eq!(old.get("check_updates").and_then(toml::Value::as_bool), Some(true));

    fs::write(dir.path().join("settings.toml"), "active = 'Work'\ncheck_updates = false").unwrap();
    let opted_out = toml::Value::try_from(store.settings()).unwrap();
    assert_eq!(opted_out.get("check_updates").and_then(toml::Value::as_bool), Some(false));
}
