//! Profiles and where they live on disk.
//!
//! One TOML file per profile, so they can be shared, diffed and hand-edited.
//! Every section is optional: a missing section means "leave the device alone".

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    effects::Lighting,
    pictures::PictureColour,
    protocol::{
        dart::{Binding, Button, Buttons, Macro, OnboardLighting, PollRate, Stage, STAGES},
        headset::{self, Curve, Setting, GAIN_MAX},
    },
    Rgb,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pointer {
    pub poll_rate: PollRate,
    pub active_stage: usize,
    /// Battery percentage at which a wireless mouse starts to warn.
    #[serde(default = "warn_default")]
    pub low_battery_warning: u8,
    pub stages: [Stage; STAGES],
}

fn warn_default() -> u8 {
    10
}

impl Default for Pointer {
    fn default() -> Self {
        let s = |enabled, dpi, color| Stage { enabled, dpi, color };
        Pointer {
            poll_rate: PollRate::default(),
            active_stage: 1,
            low_battery_warning: warn_default(),
            stages: [
                s(true, 400, Rgb(255, 80, 60)),
                s(true, 800, Rgb(0, 214, 170)),
                s(true, 1600, Rgb(40, 120, 255)),
                s(false, 3200, Rgb(180, 60, 255)),
                s(false, 6400, Rgb(255, 190, 40)),
            ],
        }
    }
}

/// Headset settings a profile sets when it becomes active.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HeadsetPrefs {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sidetone: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sidetone_volume: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_off: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_prompts: Option<bool>,
    /// Decibels per band, 32 Hz to 16 kHz.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub equalizer: Option<Curve>,
    /// High-pass and low-pass filter bits, on models that can preserve all audio settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filters: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polar_pattern: Option<crate::protocol::quadcast::PolarPattern>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor_balance: Option<u8>,
}

impl HeadsetPrefs {
    pub(crate) fn changes_from(&self, old: &Self) -> Vec<Setting> {
        let mut out = Vec::new();
        if self.sidetone != old.sidetone {
            out.extend(self.sidetone.map(Setting::Sidetone));
        }
        if self.sidetone_volume != old.sidetone_volume {
            out.extend(self.sidetone_volume.map(Setting::SidetoneVolume));
        }
        if self.auto_off != old.auto_off {
            out.extend(self.auto_off.map(Setting::AutoOff));
        }
        if self.voice_prompts != old.voice_prompts {
            out.extend(self.voice_prompts.map(Setting::VoicePrompts));
        }
        if self.polar_pattern != old.polar_pattern {
            out.extend(self.polar_pattern.map(Setting::Polar));
        }
        if self.monitor_balance != old.monitor_balance {
            out.extend(self.monitor_balance.map(Setting::MonitorBalance));
        }
        if self.filters != old.filters {
            out.extend(self.filters.map(Setting::Filters));
        }
        if let Some(c) = &self.equalizer {
            out.extend(headset::curve_changes(old.equalizer.as_ref(), c));
        }
        out
    }

    // ----------------------------------------------------------------- manager

}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Room {
    #[serde(rename = "Near-Field")]
    NearField,
    #[serde(rename = "Near-Field Flat")]
    NearFieldFlat,
    #[serde(rename = "Mid-Field A")]
    MidFieldA,
    #[serde(rename = "Mid-Field B")]
    MidFieldB,
    #[serde(rename = "Mid-Field Dialog")]
    MidFieldDialog,
    #[serde(rename = "Mid-Field Flat")]
    MidFieldFlat,
}

impl Room {
    pub const ALL: [Self; 6] = [
        Self::NearField, Self::NearFieldFlat, Self::MidFieldA, Self::MidFieldB,
        Self::MidFieldDialog, Self::MidFieldFlat,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::NearField => "Near-Field",
            Self::NearFieldFlat => "Near-Field Flat",
            Self::MidFieldA => "Mid-Field A",
            Self::MidFieldB => "Mid-Field B",
            Self::MidFieldDialog => "Mid-Field Dialog",
            Self::MidFieldFlat => "Mid-Field Flat",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MicCleanup {
    Off,
    Low,
    Moderate,
    High,
    #[serde(rename = "Very High")]
    VeryHigh,
}

impl MicCleanup {
    pub const ALL: [Self; 5] = [Self::Off, Self::Low, Self::Moderate, Self::High, Self::VeryHigh];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Low => "Low",
            Self::Moderate => "Moderate",
            Self::High => "High",
            Self::VeryHigh => "Very High",
        }
    }
}

/// Optional software audio processing for the Cloud III S.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SoundPrefs {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surround: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room: Option<Room>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<(f32, f32)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eq: Option<[f32; 10]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bass: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mic_cleanup: Option<MicCleanup>,
}

impl SoundPrefs {
    pub fn neutral() -> Self {
        Self {
            surround: Some(false),
            room: Some(Room::NearField),
            distance: Some(1.0),
            width: Some((1.0, 1.0)),
            eq: Some([0.0; 10]),
            bass: Some(0.0),
            mic_cleanup: Some(MicCleanup::Off),
        }
    }

    /// Resolve missing fields without changing the stored preferences.
    pub fn effective(&self) -> Self {
        let neutral = Self::neutral();
        Self {
            surround: self.surround.or(neutral.surround),
            room: self.room.or(neutral.room),
            distance: self.distance.or(neutral.distance),
            width: self.width.or(neutral.width),
            eq: self.eq.or(neutral.eq),
            bass: self.bass.or(neutral.bass),
            mic_cleanup: self.mic_cleanup.or(neutral.mic_cleanup),
        }
    }

    pub fn active(&self) -> bool {
        self.surround == Some(true) || self.eq.is_some_and(eq_active)
            || self.bass.is_some_and(|gain| gain != 0.0) || self.mic_active()
    }

    pub fn mic_active(&self) -> bool {
        self.mic_cleanup.is_some_and(|level| level != MicCleanup::Off)
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        let range = |name, value, low, high| {
            (low..=high).contains(&value).then_some(())
                .ok_or_else(|| format!("{name} must be between {low} and {high}."))
        };
        if let Some(distance) = self.distance {
            range("Distance", distance, 0.1, 1.0)?;
        }
        if let Some((front, rear)) = self.width {
            range("Front width", front, 0.0, 1.0)?;
            range("Rear width", rear, 0.0, 1.0)?;
        }
        for gain in self.eq.iter().flatten() {
            range("EQ gain", *gain, -8.0, 8.0)?;
        }
        if let Some(bass) = self.bass {
            range("Bass", bass, -6.0, 6.0)?;
        }
        Ok(())
    }
}

pub(crate) fn eq_active(gains: [f32; 10]) -> bool {
    gains.iter().any(|&gain| gain != 0.0)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LivePointer {
    pub dpi: Option<u16>,
    pub interval_ms: Option<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeviceConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lighting: Option<Lighting>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onboard: Option<OnboardLighting>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pointer: Option<Pointer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_pointer: Option<LivePointer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buttons: Option<Buttons>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headset: Option<HeadsetPrefs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<SoundPrefs>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    /// Executable names that switch to this profile while they run.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub devices: BTreeMap<String, DeviceConfig>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub macros: Vec<Macro>,
}

impl Profile {
    pub fn new(name: impl Into<String>) -> Self {
        Profile { name: name.into(), ..Default::default() }
    }

    /// Checks what serde cannot, so hand-edited and imported files are safe.
    pub fn validate(&self) -> Result<(), String> {
        if slug(&self.name).is_empty() {
            return Err("A profile needs a name with at least one letter or digit.".into());
        }
        for (id, d) in &self.devices {
            if let Some(sound) = &d.sound {
                sound.validate().map_err(|e| format!("{id}: {e}"))?;
            }
            if let Some(b) = &d.buttons {
                if !b.has_left_click() {
                    return Err(format!("{id}: keep a left click on at least one button."));
                }
                for button in Button::ALL {
                    if let Binding::Macro(name) = b.get(button) {
                        if !button.takes_macro() {
                            return Err(format!("{id}: the {} cannot hold a macro.", button.label().to_lowercase()));
                        }
                        match self.macros.iter().find(|m| m.name == *name) {
                            None => return Err(format!("{id}: there is no macro named \"{name}\".")),
                            Some(m) => {
                                if let Some(p) = m.problem() {
                                    return Err(format!("Macro \"{name}\": {p}"));
                                }
                            }
                        }
                    }
                }
            }
            if let Some(c) = d.headset.as_ref().and_then(|h| h.equalizer) {
                // Written so that NaN fails too.
                if !c.iter().all(|g| g.abs() <= GAIN_MAX) {
                    return Err(format!("{id}: equaliser bands go from -{GAIN_MAX} to +{GAIN_MAX} dB."));
                }
            }
            if let Some(p) = &d.pointer {
                if !p.stages.get(p.active_stage).is_some_and(|s| s.enabled) {
                    return Err(format!("{id}: the active DPI stage must be one that is on."));
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Follow,
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub active: String,
    #[serde(default)]
    pub theme: Theme,
    /// Follow running apps listed in profiles.
    #[serde(default)]
    pub follow_apps: bool,
    #[serde(default = "updates_on")]
    pub check_updates: bool,
    #[serde(default)]
    pub device_pictures: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub picture_colours: BTreeMap<String, PictureColour>,
}

fn updates_on() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            active: "Default".into(),
            theme: Theme::default(),
            follow_apps: false,
            check_updates: updates_on(),
            device_pictures: false,
            picture_colours: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
#[test]
fn settings_theme_defaults_and_round_trips() {
    assert_eq!(Settings::default().theme, Theme::Follow);
    let old: Settings = toml::from_str("active = 'Work'\nfollow_apps = true").unwrap();
    assert_eq!(old.theme, Theme::Follow);
    assert_eq!(old.active, "Work");
    assert!(old.follow_apps);
    for (choice, name) in [(Theme::Follow, "follow"), (Theme::Light, "light"), (Theme::Dark, "dark")] {
        let settings = Settings { theme: choice, ..old.clone() };
        let file = toml::to_string(&settings).unwrap();
        assert!(file.contains(&format!("theme = \"{name}\"")));
        assert_eq!(toml::from_str::<Settings>(&file).unwrap(), settings);
    }
}

/// File name for a profile: lower case, runs of anything else become a dash.
fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

mod store;
pub use store::{read_profile, save_profile, write, Store, StoreError};
