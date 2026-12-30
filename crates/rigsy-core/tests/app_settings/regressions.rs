use super::*;

#[test]
fn returning_to_an_app_added_in_the_background_keeps_its_preview() {
    let ms = Duration::from_millis;
    for return_at in [200, 900] {
        let mut profile = Profile::new("Default");
        let mut controller = Controller::default();
        controller.observe(&profile, Foreground::Rigsy, ms(0));
        let game = apps::add(&mut profile, "Game", ["game.exe"]).unwrap();
        let mut edited = apps::effective(&profile, &game).unwrap();
        edited.devices.entry("headset".into()).or_default().headset = Some(profile::HeadsetPrefs {
            sidetone: Some(true),
            ..Default::default()
        });
        apps::set_for(&mut profile, &game, &edited).unwrap();
        controller.set_edit_scope(Some(game.clone()));

        let mut applied = apps::effective(&profile, &Scope::Everywhere).unwrap();
        let mut transitions = Vec::new();
        let mut apply = |controller: &mut Controller, at| {
            let next = controller.effective_profile(&profile, ms(at)).unwrap();
            if let Some(change) = apps::Transition::between(Some(&applied), next) {
                applied = change.profile;
                transitions.push(applied.clone());
            }
        };
        apply(&mut controller, 100);
        controller.observe(
            &profile,
            Foreground::App(apps::AppInfo::new("game.exe", "Game")),
            ms(return_at),
        );
        for at in [return_at, return_at + 399, return_at + 400] {
            apply(&mut controller, at);
        }
        assert_eq!(transitions, [edited], "return at {return_at} ms");
    }
}

#[test]
fn unrelated_app_edit_keeps_the_sound_engine_paused() {
    let (mut profile, game) = profile_with_app();
    let id = rigsy_core::engine::DEVICE;
    profile.devices.entry(id.into()).or_default().sound = Some(profile::SoundPrefs {
        paused: true,
        surround: Some(true),
        bass: Some(1.0),
        ..Default::default()
    });
    let mut edited = apps::effective(&profile, &game).unwrap();
    edited.devices.get_mut(id).unwrap().sound.as_mut().unwrap().bass = Some(1.3);
    apps::set_for_settings(&mut profile, &game, &edited, &[(id, Setting::Bass)]).unwrap();
    for scope in [&Scope::Everywhere, &game] {
        let resolved = apps::effective(&profile, scope).unwrap();
        let sound = resolved.devices[id].sound.as_ref().unwrap();
        assert!(sound.paused);
        assert!(!sound.for_engine().active());
    }
    assert!(!apps::is_own(&profile, &game, id, Setting::SoundEngine));
    assert_eq!(profile.devices[id].sound.as_ref().unwrap().bass, Some(1.0));
}

#[test]
fn deleting_an_inherited_macro_only_hides_it_in_that_app() {
    let (mut profile, scope) = profile_with_app();
    let item = rigsy_core::protocol::dart::Macro {
        name: "Everywhere macro".into(),
        repeat: Default::default(),
        steps: Vec::new(),
    };
    profile.macros.push(item.clone());
    let mut edited = apps::effective(&profile, &scope).unwrap();
    edited.macros.clear();
    apps::set_for_settings(&mut profile, &scope, &edited, &[("", Setting::Macros)]).unwrap();
    assert!(apps::effective(&profile, &scope).unwrap().macros.is_empty());
    assert!(apps::is_own(&profile, &scope, "", Setting::Macros));
    assert_eq!(profile.macros, [item]);
    apps::reset(&mut profile, &scope, "", Setting::Macros).unwrap();
    assert_eq!(apps::effective(&profile, &scope).unwrap().macros, profile.macros);
}
use rigsy_core::protocol::dart::{Binding, Buttons, Macro};

#[test]
fn unreadable_equaliser_requires_an_everywhere_value_atomically() {
    let (mut profile, game) = profile_with_app();
    let original = profile.clone();
    let mut edit = profile.clone();
    let device = rigsy_core::engine::DEVICE;
    edit.devices.entry(device.into()).or_default().headset = Some(profile::HeadsetPrefs {
        equalizer: Some([1.0; 10]),
        ..Default::default()
    });
    let error = apps::set_for(&mut profile, &game, &edit).unwrap_err();
    let apps::EditError::NeedsEverywhere(Setting::Equaliser, id, Some(flat)) = error else {
        panic!("{error}");
    };
    assert_eq!(id, device);
    assert_eq!(flat, toml::Value::try_from([0.0; 10]).unwrap());
    assert_eq!(profile, original);
    let everywhere = [apps::EverywhereValue {
        device: &id,
        setting: Setting::Equaliser,
        value: flat,
    }];
    apps::set_for_with_everywhere(&mut profile, &game, &edit, &[], &everywhere, None).unwrap();
    assert_eq!(
        profile.devices[&id].headset.as_ref().unwrap().equalizer,
        Some([0.0; 10])
    );
    assert_eq!(
        apps::effective(&profile, &game).unwrap().devices[&id]
            .headset
            .as_ref()
            .unwrap()
            .equalizer,
        Some([1.0; 10])
    );
}

#[test]
fn invalid_app_edit_returns_the_validation_message() {
    let (mut profile, game) = profile_with_app();
    let id = "pulsefire-dart";
    profile.devices.entry(id.into()).or_default().buttons = Some(Buttons::default());
    let original = profile.clone();
    let mut edit = profile.clone();
    edit.devices.get_mut(id).unwrap().buttons.as_mut().unwrap().left = Binding::Disabled;
    assert_eq!(
        apps::set_for(&mut profile, &game, &edit).unwrap_err().to_string(),
        "pulsefire-dart: keep a left click on at least one button."
    );
    assert_eq!(profile, original);
}

#[test]
fn an_app_edit_ignores_existing_warnings_and_refuses_new_ones() {
    let (mut profile, game) = profile_with_app();
    let buttons = Buttons {
        back: Binding::Macro("Missing".into()),
        ..Buttons::default()
    };
    profile.app_settings[0]
        .devices
        .entry("a-dart".into())
        .or_default()
        .insert("buttons".into(), toml::Value::try_from(buttons).unwrap());
    let id = "pulsefire-dart";
    profile.devices.entry(id.into()).or_default().buttons = Some(Buttons::default());
    let mut edit = apps::effective(&profile, &game).unwrap();
    let buttons = edit.devices.get_mut(id).unwrap().buttons.as_mut().unwrap();
    buttons.back = Binding::Disabled;
    apps::set_for_settings(&mut profile, &game, &edit, &[(id, Setting::Buttons)]).unwrap();
    assert_eq!(apps::effective(&profile, &game).unwrap(), edit);

    let saved = profile.clone();
    edit.devices.get_mut(id).unwrap().buttons.as_mut().unwrap().left = Binding::Disabled;
    assert_eq!(
        apps::set_for_settings(&mut profile, &game, &edit, &[(id, Setting::Buttons)])
            .unwrap_err()
            .to_string(),
        "pulsefire-dart: keep a left click on at least one button."
    );
    assert_eq!(profile, saved);
}

#[test]
fn macros_overlay_and_a_removed_macro_does_not_block_everywhere() {
    let (mut profile, game) = profile_with_app();
    let named = |name: &str| Macro {
        name: name.into(),
        repeat: Default::default(),
        steps: vec![rigsy_core::protocol::dart::Step::Scroll {
            notches: 1,
            wait_ms: 0,
        }],
    };
    profile.macros = vec![named("Common"), named("Removed")];
    profile.app_settings[0].macros = Some(vec![named("Game")]);
    let buttons = Buttons {
        back: Binding::Macro("Removed".into()),
        ..Buttons::default()
    };
    profile.app_settings[0]
        .devices
        .entry("dart".into())
        .or_default()
        .insert("buttons".into(), toml::Value::try_from(&buttons).unwrap());
    let resolved = apps::effective(&profile, &game).unwrap();
    assert_eq!(resolved.macros.len(), 3);
    let mut base = profile.clone();
    base.macros.pop();
    apps::set_for(&mut profile, &Scope::Everywhere, &base).unwrap();
    let resolved = apps::effective(&profile, &game).unwrap();
    assert_ne!(
        resolved.devices["dart"].buttons.as_ref().unwrap().back,
        buttons.back
    );
}

#[test]
fn duplicate_exe_is_refused() {
    let (mut profile, _) = profile_with_app();
    assert!(apps::add(&mut profile, "Other", [r"C:\games\GAME.exe"]).is_err());
    assert_eq!(profile.app_settings.len(), 1);
}

#[test]
fn starting_the_sound_engine_for_eq_is_slow() {
    let base = Profile::new("Default");
    let mut edited = base.clone();
    edited
        .devices
        .entry(rigsy_core::engine::DEVICE.into())
        .or_default()
        .sound = Some(profile::SoundPrefs {
        eq: Some([1.0; 10]),
        ..Default::default()
    });
    assert!(apps::Transition::between(Some(&base), edited).unwrap().slow);
}

#[test]
fn preservation_respects_removed_sections_and_named_lists() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let file = dir.path().join("profiles.toml");
    fs::write(&file, "name = 'Default'\n[devices.mouse.headset]\nsidetone = true\nfuture = 7\n[[app_settings]]\nname = 'One'\nexe_names = ['one.exe']\nfuture = 1\n[[app_settings]]\nname = 'Two'\nexe_names = ['two.exe']\nfuture = 2\n").unwrap();
    let mut profile = profile::read_profile(&file).unwrap();
    profile.devices.get_mut("mouse").unwrap().headset = None;
    profile.app_settings.swap(0, 1);
    profile::save_profile(&file, &profile).unwrap();
    let loaded = profile::read_profile(&file).unwrap();
    assert!(loaded.devices["mouse"].headset.is_none());
    assert_eq!(loaded.app_settings[0].extra["future"].as_integer(), Some(2));
}

#[cfg(windows)]
#[test]
fn process_discovery_uses_names_or_limited_query_access() {
    let listing = include_str!("../../src/autoswitch.rs");
    let manifest = include_str!("../../Cargo.toml");
    let foreground = include_str!("../../src/apps/foreground/windows.rs");
    assert!(!manifest
        .split("[target.")
        .next()
        .unwrap()
        .contains("sysinfo"));
    assert!(listing.contains("process_snapshot"));
    for arguments in foreground.split("OpenProcess(").skip(1) {
        assert!(arguments.starts_with("PROCESS_QUERY_LIMITED_INFORMATION,"));
    }
}

#[cfg(windows)]
#[test]
fn foreground_hook_has_a_periodic_check_and_shell_overlays() {
    let source = include_str!("../../src/apps/foreground/windows.rs");
    assert!(source.contains("SetTimer(None, 0, 1000, None)"));
    assert!(source.contains("message.message == WM_TIMER"));
    assert!(source.contains("\"shellhost.exe\""));
    assert!(source.contains("\"gamebar.exe\""));
}

#[cfg(windows)]
#[test]
fn owned_child_test_allows_asynchronous_exit() {
    let source = include_str!("../../src/engine/process.rs");
    let test = source
        .split("fn finish_reaps_a_running_owned_child()")
        .nth(1)
        .unwrap();
    assert!(test
        .split("fn environment")
        .next()
        .unwrap()
        .contains("Duration::from_secs(10)"));
}

#[test]
fn hand_edited_app_with_bad_settings_still_loads() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let file = dir.path().join("profiles.toml");
    fs::write(&file, "name = 'Default'\n[[app_settings]]\nname = 'Game'\nexe_names = ['game.exe']\n[app_settings.devices.headset]\n'headset.sidetone' = 'oops'\n").unwrap();
    let profile = profile::read_profile(&file).unwrap();
    assert_eq!(profile.app_settings.len(), 1);
    assert_eq!(apps::warnings(&profile).len(), 1);
    let mut disabled = profile;
    disabled.app_settings[0].enabled = false;
    assert!(apps::warnings(&disabled).is_empty());
}

#[test]
fn invalid_app_names_do_not_block_editing_everywhere() {
    let (mut profile, _) = profile_with_app();
    profile.app_settings.push(App::new("game", ["chat.exe"]));
    let mut everywhere = Profile::new("Default");
    everywhere
        .devices
        .entry("headset".into())
        .or_default()
        .headset = Some(profile::HeadsetPrefs {
        sidetone: Some(true),
        ..Default::default()
    });
    apps::set_for(&mut profile, &Scope::Everywhere, &everywhere).unwrap();
    assert_eq!(profile.devices, everywhere.devices);
    assert_eq!(apps::warnings(&profile).len(), 2);
}
