use halyard_core::profile::Profile;

const OLD: &str =
    "name = \"Everyday\"\n\n[devices.cloud-iii-s-wireless.headset]\nsidetone = true\n";

#[test]
fn old_profiles_keep_the_headset_equalizer_unset() {
    let p: Profile = toml::from_str(OLD).unwrap();
    p.validate().unwrap();
    assert_eq!(toml::to_string_pretty(&p).unwrap(), OLD);
}

#[test]
fn headset_equalizer_validates_all_ten_gains() {
    let load = |gain| {
        let p: Profile = toml::from_str(&format!(
            "{OLD}equalizer = [-8.0, 8.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, {gain}]"
        ))
        .unwrap();
        p.validate()
    };
    assert!(load("0.5").is_ok());
    for gain in ["-8.01", "8.01", "nan", "inf"] {
        assert!(load(gain).is_err(), "accepted {gain}");
    }
    assert!(toml::from_str::<Profile>(&format!("{OLD}equalizer = [0.0]")).is_err());
}

#[test]
fn headset_equalizer_round_trips_independently_of_sound_processing() {
    let p: Profile = toml::from_str(&format!(
        "{OLD}equalizer = [-8.0, 8.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5]"
    ))
    .unwrap();
    let config = &p.devices["cloud-iii-s-wireless"];
    assert_eq!(config.headset.as_ref().unwrap().equalizer.unwrap()[9], 0.5);
    assert!(config.sound.is_none());
    assert_eq!(
        toml::from_str::<Profile>(&toml::to_string_pretty(&p).unwrap()).unwrap(),
        p
    );
}
