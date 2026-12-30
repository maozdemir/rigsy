use super::*;
use crate::{
    effects::{Effect, Layer},
    profile::LivePointer,
    protocol::dart::{Repeat, Step},
};

fn full() -> Profile {
    let mut p = Profile::new("Late night: raids");
    p.apps = vec!["game.exe".into()];
    p.macros = vec![Macro {
        name: "Rally".into(),
        repeat: Repeat::Toggle,
        steps: vec![
            Step::Keys { modifiers: 1, keys: vec![4], hold_ms: 30, wait_ms: 50 },
            Step::Scroll { notches: -2, wait_ms: 10 },
        ],
    }];
    let mut lighting = Lighting::default();
    for name in Effect::NAMES {
        lighting.layers.push(Layer::new(Effect::preset(name, &[]).unwrap()));
    }
    lighting.layers[7].effect = Effect::Paint { leds: [("Num.".into(), Rgb(1, 2, 3))].into() };
    lighting.layers[0].only = Some(["W".into(), "A".into()].into());
    let buttons = Buttons {
        back: Binding::Macro("Rally".into()),
        middle: Binding::Key(0x3a),
        forward: Binding::Disabled,
        ..Default::default()
    };
    p.devices.insert(
        "pulsefire-dart".into(),
        DeviceConfig {
            pointer_fields: None,
            lighting: Some(lighting),
            onboard: Some(OnboardLighting::default()),
            pointer: Some(Pointer::default()),
            live_pointer: None,
            buttons: Some(buttons),
            headset: Some(HeadsetPrefs { auto_off: Some(20), equalizer: Some(crate::protocol::headset::CURVES[2].1), ..Default::default() }),
            sound: None,
        },
    );
    p.devices.insert(
        crate::catalog::G502_X.into(),
        DeviceConfig {
            live_pointer: Some(LivePointer { dpi: Some(1250), interval_ms: Some(2) }),
            ..Default::default()
        },
    );
    p
}

#[test]
fn migration_copies_profiles_and_settings_once() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let legacy = dir.path().join("old");
    let default = dir.path().join("new");
    let old = Store::open(&legacy);
    old.save(&full()).unwrap();
    old.save_settings(&Settings {
        active: full().name, follow_apps: true, ..Settings::default()
    }).unwrap();
    Store::open(legacy.join("demo")).save(&Profile::new("Demo")).unwrap();

    let demo = resolve_config_dir(None, true, &default, &legacy).unwrap();
    assert_eq!(demo, default.join("demo"));
    assert_eq!(Store::open(demo).load("Demo").unwrap().name, "Demo");
    let new = Store::open(&default);
    assert_eq!(new.load(&full().name).unwrap(), full());
    assert_eq!(new.settings().active, full().name);
    assert!(new.settings().follow_apps);
    assert_eq!(old.load(&full().name).unwrap(), full());
    assert!(old.settings().follow_apps);

    old.save(&Profile::new("New on old")).unwrap();
    resolve_config_dir(None, false, &default, &legacy).unwrap();
    assert!(new.load("New on old").is_err());
}

#[test]
fn migration_works_when_the_app_folder_does_not_exist_yet() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    // Windows keeps the settings one level down, in <app>/config.
    let legacy = dir.path().join("halyard/config");
    let default = dir.path().join("rigsy/config");
    Store::open(&legacy).save(&full()).unwrap();
    resolve_config_dir(None, false, &default, &legacy).unwrap();
    assert_eq!(Store::open(default).load(&full().name).unwrap(), full());
}

#[cfg(unix)]
#[test]
fn migration_follows_linked_profiles() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let legacy = dir.path().join("old");
    let default = dir.path().join("new");
    Store::open(dir.path().join("dotfiles")).save(&full()).unwrap();
    fs::create_dir(&legacy).unwrap();
    std::os::unix::fs::symlink(dir.path().join("dotfiles/profiles"), legacy.join("profiles"))
        .unwrap();
    resolve_config_dir(None, false, &default, &legacy).unwrap();
    assert_eq!(Store::open(default).load(&full().name).unwrap(), full());
}

#[test]
fn migration_failure_leaves_the_default_missing_and_allows_retry() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let legacy = dir.path().join("old");
    let default = dir.path().join("new");
    fs::write(&legacy, "not a folder").unwrap();
    assert!(resolve_config_dir(None, false, &default, &legacy).is_err());
    assert!(!default.exists());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);

    fs::remove_file(&legacy).unwrap();
    Store::open(&legacy).save(&full()).unwrap();
    resolve_config_dir(None, false, &default, &legacy).unwrap();
    assert_eq!(Store::open(default).load(&full().name).unwrap(), full());
}

#[test]
fn migration_skips_an_explicit_config_and_an_existing_default() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let legacy = dir.path().join("old");
    let default = dir.path().join("new");
    Store::open(&legacy).save(&full()).unwrap();

    let custom = dir.path().join("custom");
    assert_eq!(
        resolve_config_dir(Some(custom.clone()), true, &default, &legacy).unwrap(),
        custom,
    );
    assert!(!custom.exists() && !default.exists());

    fs::create_dir(&default).unwrap();
    resolve_config_dir(None, false, &default, &legacy).unwrap();
    assert_eq!(fs::read_dir(default).unwrap().count(), 0);
}

#[test]
fn profiles_survive_a_round_trip() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let store = Store::open(dir.path());
    let mut p = full();
    store.create(&p).unwrap();
    assert!(matches!(store.create(&p), Err(StoreError::Exists(_))));
    assert_eq!(store.load("late night raids").unwrap(), p);
    store.rename(&mut p, "Solo").unwrap();
    let (all, bad) = store.load_all();
    assert!(bad.is_empty());
    assert_eq!(all, [p]);
    store.delete("Solo").unwrap();
    assert!(store.load("Solo").is_err());
}

#[test]
fn broken_files_are_reported_not_fatal() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let store = Store::open(dir.path());
    store.save(&full()).unwrap();
    fs::write(dir.path().join("profiles/bad.toml"), "name = 3").unwrap();
    let (ok, bad) = store.load_all();
    assert_eq!((ok.len(), bad.len()), (1, 1));
}

#[test]
fn saves_a_profile_without_extras_using_its_serialized_order_and_precision() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let path = dir.path().join("profile.toml");
    let mut profile = Profile::new("Desktop");
    profile.devices.entry(crate::engine::DEVICE.into()).or_default().sound =
        Some(crate::profile::SoundPrefs { bass: Some(0.7), ..Default::default() });
    save_profile(&path, &profile).unwrap();
    let text = fs::read_to_string(path).unwrap();
    assert_eq!(text, toml::to_string_pretty(&profile).unwrap());
    assert!(text.contains("bass = 0.7\n"));
}

#[test]
fn loads_legacy_headset_equaliser_and_rejects_non_finite_gains() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let path = dir.path().join("legacy.toml");
    for (gain, expected) in [("12.0", Some(GAIN_MAX)), ("nan", None), ("inf", None), ("-inf", None)] {
        fs::write(&path, format!("name = 'Legacy'\n[devices.headset.headset]\nequalizer = [{gain}, -12.0, 1.5, 0, 0, 0, 0, 0, 0, 0]\n")).unwrap();
        if let Some(gain) = expected {
            let p = read_profile(&path).unwrap();
            let eq = p.devices["headset"].headset.as_ref().unwrap().equalizer.unwrap();
            assert_eq!(eq, [gain, -GAIN_MAX, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        } else {
            assert!(read_profile(&path).is_err());
        }
    }
}

#[test]
fn save_refuses_to_replace_an_unreadable_profile() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let store = Store::open(dir.path());
    let path = store.path_of("Default");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "name = 3").unwrap();
    let result = store.save(&Profile::new("Default"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "name = 3");
    assert!(result.unwrap_err().to_string().contains(&*path.to_string_lossy()));
}

#[test]
fn unsafe_profiles_are_refused() {
    let mut p = full();
    p.devices.get_mut("pulsefire-dart").unwrap().buttons.as_mut().unwrap().left = Binding::Disabled;
    assert!(p.validate().unwrap_err().contains("left click"));
    let mut p = full();
    p.macros.clear();
    assert!(p.validate().unwrap_err().contains("no macro named"));
    assert!(Profile::new("../..").validate().is_err());
    assert_eq!(slug("../Été 2!"), "été-2");
}
