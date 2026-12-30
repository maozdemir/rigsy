use std::{fs, time::Duration};

use rigsy_core::{
    apps::{self, App, Controller, Foreground, Scope, Setting},
    profile::{self, Profile},
};

fn profile_with_app() -> (Profile, Scope) {
    let mut profile = Profile::new("Default");
    profile.app_settings.push(App::new("Game", ["GAME.EXE"]));
    (profile, Scope::App("Game".into()))
}

#[path = "app_settings/regressions.rs"]
mod regressions;

#[test]
fn cloud_ii_sidetone_requires_an_everywhere_value() {
    let (mut profile, scope) = profile_with_app();
    let id = "cloud-ii-wireless";
    let mut edit = apps::effective(&profile, &scope).unwrap();
    edit.devices.entry(id.into()).or_default().headset = Some(profile::HeadsetPrefs {
        sidetone: Some(true),
        ..Default::default()
    });
    assert!(matches!(
        apps::set_for_settings(&mut profile, &scope, &edit, &[(id, Setting::Sidetone)]),
        Err(apps::EditError::NeedsEverywhere(Setting::Sidetone, _, _))
    ));
}

#[test]
fn sound_engine_pause_applies_leaves_and_resets() {
    for paused in [false, true] {
        let (mut profile, scope) = profile_with_app();
        let id = rigsy_core::engine::DEVICE;
        profile.devices.entry(id.into()).or_default().sound = Some(profile::SoundPrefs {
            paused,
            surround: Some(true),
            ..Default::default()
        });
        let active = |profile: &Profile| profile.devices[id].sound.as_ref().unwrap().active();
        let mut edit = apps::effective(&profile, &scope).unwrap();
        edit.devices.get_mut(id).unwrap().sound.as_mut().unwrap().paused = !paused;
        apps::set_for_settings(&mut profile, &scope, &edit, &[(id, Setting::SoundEngine)]).unwrap();

        let mut controller = Controller::default();
        controller.observe(&profile, Foreground::App(apps::AppInfo::new("game.exe", "Game")), Duration::ZERO);
        assert_eq!(controller.next_check(&profile, Duration::ZERO), Some(Duration::from_millis(400)));
        assert_eq!(active(&controller.effective_profile(&profile, Duration::from_secs(1)).unwrap()), paused);
        assert_eq!(controller.next_check(&profile, Duration::from_secs(1)), None);
        controller.observe(&profile, Foreground::Unknown, Duration::from_secs(2));
        assert_eq!(active(&controller.effective_profile(&profile, Duration::from_secs(4)).unwrap()), !paused);
        apps::reset(&mut profile, &scope, id, Setting::SoundEngine).unwrap();
        assert_eq!(active(&apps::effective(&profile, &scope).unwrap()), !paused);
        assert_eq!(profile.devices[id].sound.as_ref().unwrap().surround, Some(true));
    }
}

#[test]
fn edits_round_trip_without_changing_everywhere() {
    for base in [None, Some(false), Some(true)] {
        for chosen in [None, Some(false), Some(true)] {
            for rate in [1, 2, 4, 8] {
                let (mut profile, scope) = profile_with_app();
                let headset = profile.devices.entry("headset".into()).or_default();
                headset
                    .headset
                    .get_or_insert_with(Default::default)
                    .sidetone = base;
                let everywhere = apps::effective(&profile, &Scope::Everywhere).unwrap();
                let mut edited = everywhere.clone();
                edited
                    .devices
                    .get_mut("headset")
                    .unwrap()
                    .headset
                    .as_mut()
                    .unwrap()
                    .sidetone = chosen;
                edited
                    .devices
                    .entry("mouse".into())
                    .or_default()
                    .live_pointer
                    .get_or_insert_with(Default::default)
                    .interval_ms = Some(rate);
                apps::set_for(&mut profile, &scope, &edited).unwrap();
                assert_eq!(apps::effective(&profile, &scope).unwrap(), edited);
                assert_eq!(
                    apps::effective(&profile, &Scope::Everywhere).unwrap(),
                    everywhere
                );
                assert_eq!(profile.app_settings[0].exe_names, ["game.exe"]);
            }
        }
    }
}

#[test]
fn a_deliberate_equal_value_stays_own_until_reset() {
    let (mut profile, scope) = profile_with_app();
    let device = profile.devices.entry("headset".into()).or_default();
    device
        .headset
        .get_or_insert_with(Default::default)
        .voice_prompts = Some(true);
    let mut edited = apps::effective(&profile, &scope).unwrap();
    apps::set_for_settings(
        &mut profile,
        &scope,
        &edited,
        &[("headset", Setting::VoicePrompts)],
    )
    .unwrap();
    edited
        .devices
        .get_mut("headset")
        .unwrap()
        .headset
        .as_mut()
        .unwrap()
        .voice_prompts = Some(false);
    apps::set_for(&mut profile, &Scope::Everywhere, &edited).unwrap();
    assert_eq!(
        apps::own_value(&profile, &scope, "headset", Setting::VoicePrompts),
        Some(Some(true.into()))
    );
    assert_eq!(
        apps::everywhere_value(&profile, "headset", Setting::VoicePrompts),
        Some(false.into())
    );
    apps::reset(&mut profile, &scope, "headset", Setting::VoicePrompts).unwrap();
    assert_eq!(apps::effective(&profile, &scope).unwrap(), edited);
}

#[test]
fn foreground_dwell_grace_and_preview_use_injected_time() {
    let (profile, game) = profile_with_app();
    let mut controller = Controller::default();
    let ms = Duration::from_millis;
    let exe = || Foreground::App(apps::AppInfo::new("game.exe", "Game"));
    controller.observe(&profile, exe(), ms(0));
    assert_eq!(
        controller.active_scope(&profile, ms(399)),
        Scope::Everywhere
    );
    assert_eq!(controller.active_scope(&profile, ms(400)), game);
    controller.observe(&profile, Foreground::Overlay, ms(410));
    assert_eq!(controller.active_scope(&profile, ms(3000)), game);
    controller.observe(&profile, Foreground::Rigsy, ms(3001));
    assert_eq!(controller.last_app_before_rigsy().unwrap().exe, "game.exe");
    controller.set_edit_scope(Some(Scope::Everywhere));
    assert_eq!(
        controller.active_scope(&profile, ms(3001)),
        Scope::Everywhere
    );
    controller.observe(&profile, Foreground::Overlay, ms(3002));
    assert_eq!(controller.active_scope(&profile, ms(3002)), Scope::Everywhere);
    controller.observe(&profile, Foreground::Unknown, ms(3003));
    assert_eq!(controller.active_scope(&profile, ms(4501)), Scope::Everywhere);
    assert_eq!(
        controller.active_scope(&profile, ms(4502)),
        Scope::Everywhere
    );
}

#[test]
fn saving_legacy_files_preserves_unknown_values_and_unchanged_text() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let file = dir.path().join("old.toml");
    let original =
        "# My profile\nname = 'Old'\n[devices.other.headset]\nfuture = 42\nsidetone = true\n";
    fs::write(&file, original).unwrap();
    let mut profile = profile::read_profile(&file).unwrap();
    profile::save_profile(&file, &profile).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
    profile.app_settings.push(App::new("Game", ["game.exe"]));
    profile::save_profile(&file, &profile).unwrap();
    assert!(fs::read_to_string(&file).unwrap().contains("future = 42"));
}

#[test]
fn copying_pins_and_resetting_leave_other_settings_inherited() {
    let (mut profile, game) = profile_with_app();
    let desktop = apps::add(&mut profile, "Discord", ["Discord.EXE"]).unwrap();
    let mic = profile.devices.entry("mic".into()).or_default();
    mic.headset.get_or_insert_with(Default::default).sidetone = Some(true);
    let mut edited = apps::effective(&profile, &game).unwrap();
    edited
        .devices
        .get_mut("mic")
        .unwrap()
        .headset
        .as_mut()
        .unwrap()
        .auto_off = Some(5);
    apps::set_for_settings(
        &mut profile,
        &game,
        &edited,
        &[("mic", Setting::Sidetone), ("mic", Setting::AutoOff)],
    )
    .unwrap();
    apps::copy_from(&mut profile, &desktop, &game).unwrap();
    assert!(apps::is_own(&profile, &desktop, "mic", Setting::Sidetone));
    assert!(!apps::is_own(
        &profile,
        &desktop,
        "mic",
        Setting::VoicePrompts
    ));
    let renamed = apps::rename(&mut profile, &desktop, "Chat").unwrap();
    apps::enable(&mut profile, &renamed, false).unwrap();
    assert_eq!(apps::effective(&profile, &renamed).unwrap(), edited);
    apps::reset_all(&mut profile, &renamed).unwrap();
    assert!(!apps::is_own(&profile, &renamed, "mic", Setting::AutoOff));
    apps::remove(&mut profile, &game).unwrap();
    assert_eq!(profile.app_settings[0].name, "Chat");
}

#[test]
fn a_quick_switch_keeps_settings_and_only_engine_toggles_are_slow() {
    let (mut profile, game) = profile_with_app();
    let mut edited = apps::effective(&profile, &game).unwrap();
    let sound = edited
        .devices
        .entry(rigsy_core::engine::DEVICE.into())
        .or_default();
    sound.sound.get_or_insert_with(Default::default).surround = Some(true);
    apps::set_for(&mut profile, &game, &edited).unwrap();
    let mut controller = Controller::default();
    let ms = Duration::from_millis;
    let foreground = || Foreground::App(apps::AppInfo::new("game.exe", "Game"));
    let base = controller.effective_profile(&profile, ms(0)).unwrap();
    controller.observe(&profile, foreground(), ms(0));
    controller.observe(&profile, Foreground::Unknown, ms(399));
    assert_eq!(
        controller.effective_profile(&profile, ms(400)).unwrap(),
        base
    );
    controller.observe(&profile, foreground(), ms(500));
    let playing = controller.effective_profile(&profile, ms(900)).unwrap();
    assert!(
        apps::Transition::between(Some(&base), playing.clone())
            .unwrap()
            .slow
    );
    controller.observe(&profile, Foreground::Unknown, ms(1000));
    controller.observe(&profile, foreground(), ms(1200));
    let same = controller.effective_profile(&profile, ms(1200)).unwrap();
    assert!(apps::Transition::between(Some(&playing), same).is_none());
    edited
        .devices
        .get_mut(rigsy_core::engine::DEVICE)
        .unwrap()
        .sound
        .as_mut()
        .unwrap()
        .distance = Some(0.5);
    assert!(
        !apps::Transition::between(Some(&playing), edited)
            .unwrap()
            .slow
    );
}

#[test]
fn rear_width_inherits_when_the_app_owns_front_width() {
    let (mut profile, game) = profile_with_app();
    let id = rigsy_core::engine::DEVICE;
    profile
        .devices
        .entry(id.into())
        .or_default()
        .sound
        .get_or_insert_with(Default::default)
        .width = Some((1.0, 1.0));
    let mut edited = apps::effective(&profile, &game).unwrap();
    edited
        .devices
        .get_mut(id)
        .unwrap()
        .sound
        .as_mut()
        .unwrap()
        .width = Some((0.5, 1.0));
    apps::set_for(&mut profile, &game, &edited).unwrap();
    assert!(apps::is_own(&profile, &game, id, Setting::FrontWidth));
    assert!(!apps::is_own(&profile, &game, id, Setting::RearWidth));
    let mut everywhere = apps::effective(&profile, &Scope::Everywhere).unwrap();
    everywhere
        .devices
        .get_mut(id)
        .unwrap()
        .sound
        .as_mut()
        .unwrap()
        .width = Some((0.7, 0.2));
    apps::set_for(&mut profile, &Scope::Everywhere, &everywhere).unwrap();
    let effective = apps::effective(&profile, &game).unwrap();
    assert_eq!(
        effective.devices[id].sound.as_ref().unwrap().width,
        Some((0.5, 0.2))
    );
}
