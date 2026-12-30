use rigsy_core::profile::{Profile, SoundPrefs};

#[test]
fn old_profile_round_trips_without_a_sound_section() {
    let old = "name = 'Old'\n[devices.cloud-iii-s-wireless.headset]\nauto_off = 20\n";
    let p: Profile = toml::from_str(old).unwrap();
    p.validate().unwrap();
    assert!(p.devices["cloud-iii-s-wireless"].sound.is_none());
    let saved = toml::to_string(&p).unwrap();
    assert!(!saved.contains(".sound"));
    assert_eq!(toml::from_str::<Profile>(&saved).unwrap(), p);
}

#[test]
fn sound_ranges_reject_outliers_and_non_finite_values() {
    let mut p = Profile::new("Sound");
    for sound in [
        SoundPrefs {
            distance: Some(0.09),
            ..Default::default()
        },
        SoundPrefs {
            width: Some((0.2, 1.1)),
            ..Default::default()
        },
        SoundPrefs {
            eq: Some([-8.1; 10]),
            ..Default::default()
        },
        SoundPrefs {
            bass: Some(f32::NAN),
            ..Default::default()
        },
        SoundPrefs {
            bass: Some(f32::INFINITY),
            ..Default::default()
        },
    ] {
        p.devices
            .entry("cloud-iii-s-wireless".into())
            .or_default()
            .sound = Some(sound);
        assert!(p.validate().is_err());
    }
    p.devices
        .entry("cloud-iii-s-wireless".into())
        .or_default()
        .sound = Some(SoundPrefs::neutral());
    p.validate().unwrap();
}

#[test]
fn resolving_a_partial_sound_section_keeps_it_sparse_on_disk() {
    let old = "name = 'Bass'\n[devices.cloud-iii-s-wireless.sound]\nbass = 2.0\n";
    let p: Profile = toml::from_str(old).unwrap();
    let sound = p.devices["cloud-iii-s-wireless"].sound.as_ref().unwrap();
    assert_eq!(
        sound.effective(),
        SoundPrefs {
            bass: Some(2.0),
            ..SoundPrefs::neutral()
        }
    );
    let saved = toml::to_string(&p).unwrap();
    assert_eq!(toml::from_str::<Profile>(&saved).unwrap(), p);
    assert!(!saved.contains("surround"));
}

#[test]
fn stopping_and_starting_restores_every_sound_setting() {
    let original = SoundPrefs {
        surround: Some(false),
        room: Some(rigsy_core::profile::Room::NearField),
        distance: Some(0.4),
        width: Some((0.3, 0.7)),
        bass: Some(2.0),
        eq: Some([1.0; 10]),
        mic_cleanup: rigsy_core::profile::MicCleanup::ALL.last().copied(),
        ..Default::default()
    };
    let mut sound = original.clone();
    sound.set_running(false);
    assert!(!sound.active());
    assert_eq!(
        sound.for_engine(),
        SoundPrefs {
            room: original.room,
            distance: original.distance,
            width: original.width,
            ..SoundPrefs::neutral()
        }
    );
    let saved = toml::to_string(&sound).unwrap();
    let mut sound: SoundPrefs = toml::from_str(&saved).unwrap();
    assert!(!sound.active());
    assert_eq!(sound.effective().bass, original.bass);
    sound.set_running(true);
    assert_eq!(sound, original);
    assert_eq!(sound.for_engine(), original.effective());
}

#[test]
fn starting_with_no_processing_enables_surround() {
    let mut sound = SoundPrefs::default();
    sound.set_running(true);
    assert!(sound.active());
    assert_eq!(sound.surround, Some(true));
}
