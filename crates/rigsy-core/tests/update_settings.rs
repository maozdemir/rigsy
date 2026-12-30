use rigsy_core::profile::Store;
use std::fs;

#[test]
fn old_settings_default_to_asking_with_no_startup_choice() {
    use rigsy_core::profile::{OnClose, Settings};
    let default = Settings::default();
    let old: Settings = toml::from_str("active = 'Work'").unwrap();
    for settings in [default, old] {
        assert_eq!(settings.on_close, OnClose::Ask);
        assert_eq!(settings.launch_at_startup, None);
        assert_eq!(settings.installer_choice_seen, None);
    }
}

#[test]
fn chosen_close_behaviour_survives_reopening_settings() {
    use rigsy_core::profile::{OnClose, Settings};
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let store = Store::open(dir.path().to_owned());
    for on_close in [OnClose::Tray, OnClose::Quit] {
        store.save_settings(&Settings { on_close, ..Settings::default() }).unwrap();
        assert_eq!(store.settings().on_close, on_close);
    }
}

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

#[test]
fn unreadable_settings_keep_defaults_and_are_never_replaced() {
    use rigsy_core::profile::Settings;

    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let store = Store::open(dir.path());
    let path = dir.path().join("settings.toml");
    assert_eq!(store.load_settings().unwrap(), Settings::default());
    for contents in [&b"active = ["[..], &[0xff]] {
        fs::write(&path, contents).unwrap();
        assert!(store.load_settings().is_err());
        assert_eq!(store.settings(), Settings::default());
        assert!(store.save_settings(&Settings::default()).is_err());
        assert_eq!(fs::read(&path).unwrap(), contents);
    }
}
