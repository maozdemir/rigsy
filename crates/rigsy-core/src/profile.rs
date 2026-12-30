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
        headset::{Curve, GAIN_MAX},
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

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeviceConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lighting: Option<Lighting>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onboard: Option<OnboardLighting>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pointer: Option<Pointer>,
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub active: String,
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
            follow_apps: false,
            check_updates: updates_on(),
            device_pictures: false,
            picture_colours: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("{path} is not a valid profile: {reason}")]
    Invalid { path: PathBuf, reason: String },
    #[error("a profile named \"{0}\" already exists")]
    Exists(String),
    #[error("there is no profile named \"{0}\"")]
    Missing(String),
    #[error("{0}")]
    Refused(String),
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

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn open(dir: impl Into<PathBuf>) -> Self {
        Store { dir: dir.into() }
    }

    /// Resolve the configuration folder and copy the old default on first use.
    pub fn config_dir(config: Option<PathBuf>, demo: bool) -> io::Result<PathBuf> {
        let default = user_config_dir("rigsy");
        let legacy = user_config_dir("halyard");
        resolve_config_dir(config, demo, &default, &legacy).map_err(|e| {
            io::Error::new(
                e.kind(),
                format!("Can't copy settings from {} to {}. {e}", legacy.display(), default.display()),
            )
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path_of(&self, name: &str) -> PathBuf {
        self.dir.join("profiles").join(format!("{}.toml", slug(name)))
    }

    /// All readable profiles by name, plus a message for each unreadable file.
    pub fn load_all(&self) -> (Vec<Profile>, Vec<StoreError>) {
        let (mut ok, mut bad) = (Vec::new(), Vec::new());
        let Ok(entries) = fs::read_dir(self.dir.join("profiles")) else {
            return (ok, bad);
        };
        for path in entries.flatten().map(|e| e.path()) {
            if path.extension().is_some_and(|e| e == "toml") {
                match read_profile(&path) {
                    Ok(p) => ok.push(p),
                    Err(e) => bad.push(e),
                }
            }
        }
        ok.sort_by_key(|p| p.name.to_lowercase());
        (ok, bad)
    }

    pub fn load(&self, name: &str) -> Result<Profile, StoreError> {
        let path = self.path_of(name);
        match path.symlink_metadata() {
            Ok(_) => read_profile(&path),
            Err(source) if source.kind() == io::ErrorKind::NotFound => Err(StoreError::Missing(name.into())),
            Err(source) => Err(StoreError::Io { path, source }),
        }
    }

    pub fn save(&self, p: &Profile) -> Result<(), StoreError> {
        save_profile(&self.path_of(&p.name), p)
    }

    /// Saves a profile that must not replace another.
    pub fn create(&self, p: &Profile) -> Result<(), StoreError> {
        let path = self.path_of(&p.name);
        match path.symlink_metadata() {
            Ok(_) => Err(StoreError::Exists(p.name.clone())),
            Err(source) if source.kind() == io::ErrorKind::NotFound => self.save(p),
            Err(source) => Err(StoreError::Io { path, source }),
        }
    }

    pub fn rename(&self, p: &mut Profile, to: &str) -> Result<(), StoreError> {
        let old = self.path_of(&p.name);
        let mut renamed = p.clone();
        renamed.name = to.trim().into();
        if self.path_of(to) == old {
            self.save(&renamed)?;
        } else {
            self.create(&renamed)?;
            if old.exists() {
                fs::remove_file(&old).map_err(|source| StoreError::Io { path: old, source })?;
            }
        }
        *p = renamed;
        Ok(())
    }

    pub fn delete(&self, name: &str) -> Result<(), StoreError> {
        let path = self.path_of(name);
        fs::remove_file(&path).map_err(|source| StoreError::Io { path, source })
    }

    pub fn settings(&self) -> Settings {
        fs::read_to_string(self.dir.join("settings.toml"))
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_settings(&self, s: &Settings) -> Result<(), StoreError> {
        write(&self.dir.join("settings.toml"), s)
    }
}

fn user_config_dir(app: &str) -> PathBuf {
    directories::ProjectDirs::from("", "", app)
        .map_or_else(|| PathBuf::from(format!(".{app}")), |d| d.config_dir().to_path_buf())
}

fn resolve_config_dir(
    config: Option<PathBuf>,
    demo: bool,
    default: &Path,
    legacy: &Path,
) -> io::Result<PathBuf> {
    if let Some(dir) = config {
        return Ok(dir);
    }
    if !config_exists(default)? && legacy.try_exists()? {
        copy_config(legacy, default)?;
    }
    Ok(if demo { default.join("demo") } else { default.to_path_buf() })
}

fn config_exists(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn copy_config(legacy: &Path, default: &Path) -> io::Result<()> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    if let Some(parent) = default.parent() {
        fs::create_dir_all(parent)?;
    }
    let staging = loop {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = default.with_extension(format!("migrate-{}-{id}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => break path,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let result = copy_config_contents(legacy, &staging).and_then(|()| {
        if config_exists(default)? {
            return Ok(());
        }
        match fs::rename(&staging, default) {
            Err(_) if config_exists(default)? => Ok(()),
            result => result,
        }
    });
    // The staging directory is gone after a successful rename.
    let _ = fs::remove_dir_all(&staging);
    result
}

fn copy_config_contents(from: &Path, to: &Path) -> io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        // Follows links, as reading the profiles does.
        let kind = fs::metadata(entry.path())?;
        let dest = to.join(entry.file_name());
        if kind.is_dir() {
            fs::create_dir(&dest)?;
            copy_config_contents(&entry.path(), &dest)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), dest)?;
        } else {
            return Err(io::Error::other(format!("Can't copy {}.", entry.path().display())));
        }
    }
    Ok(())
}

pub fn read_profile(path: &Path) -> Result<Profile, StoreError> {
    let text =
        fs::read_to_string(path).map_err(|source| StoreError::Io { path: path.into(), source })?;
    let invalid = |reason: String| StoreError::Invalid { path: path.into(), reason };
    let mut p: Profile = toml::from_str(&text).map_err(|e| invalid(e.message().into()))?;
    let headset_gains = p.devices.values_mut()
        .filter_map(|d| d.headset.as_mut()?.equalizer.as_mut())
        .flatten();
    for gain in headset_gains {
        if gain.is_finite() {
            *gain = gain.clamp(-GAIN_MAX, GAIN_MAX);
        }
    }
    p.validate().map_err(invalid)?;
    Ok(p)
}

/// Saves a profile, preserving any existing file that cannot be loaded.
pub fn save_profile(path: &Path, p: &Profile) -> Result<(), StoreError> {
    p.validate().map_err(StoreError::Refused)?;
    match path.symlink_metadata() {
        Ok(_) => { read_profile(path)?; }
        Err(source) if source.kind() == io::ErrorKind::NotFound => {}
        Err(source) => return Err(StoreError::Io { path: path.into(), source }),
    }
    write(path, p)
}

/// Writes next to the target and renames, so a crash cannot leave half a file.
pub fn write<T: Serialize>(path: &Path, value: &T) -> Result<(), StoreError> {
    let text = toml::to_string_pretty(value)
        .map_err(|e| StoreError::Invalid { path: path.into(), reason: e.to_string() })?;
    let io = |source| StoreError::Io { path: path.into(), source };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(io)?;
    }
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, text).and_then(|_| fs::rename(&tmp, path)).map_err(io)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        effects::{Effect, Layer},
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
                lighting: Some(lighting),
                onboard: Some(OnboardLighting::default()),
                pointer: Some(Pointer::default()),
                buttons: Some(buttons),
                headset: Some(HeadsetPrefs { auto_off: Some(20), equalizer: Some(crate::protocol::headset::CURVES[2].1), ..Default::default() }),
                sound: None,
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
}
