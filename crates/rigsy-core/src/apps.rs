//! Sparse foreground-app settings and the window's editing interface.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use toml::{Table, Value};

use crate::{profile::Profile, protocol::dart::Macro};

mod foreground;
mod hardware;
mod settings;
mod state;

pub use foreground::{watch_foreground, ForegroundEvent, ForegroundSource};
pub use hardware::DeviceBaselines;
pub use settings::Setting;
pub use state::{AppInfo, Controller, Foreground, Transition};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct App {
    pub name: String,
    #[serde(deserialize_with = "read_exes")]
    pub exe_names: Vec<String>,
    #[serde(default = "enabled")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub devices: BTreeMap<String, Table>,
    /// The existing profile-wide macro library is overridden as one unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macros: Option<Vec<Macro>>,
    #[serde(flatten)]
    pub extra: Table,
}

fn enabled() -> bool {
    true
}

fn read_exes<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(normalise_exes(Vec::<String>::deserialize(d)?))
}

fn normalise_exes(names: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    names
        .into_iter()
        .filter_map(|name| {
            let name = name
                .as_ref()
                .rsplit(['\\', '/'])
                .next()?
                .trim()
                .to_lowercase();
            (!name.is_empty() && seen.insert(name.clone())).then_some(name)
        })
        .collect()
}

impl App {
    pub fn new(name: impl Into<String>, exes: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        Self {
            name: name.into(),
            exe_names: normalise_exes(exes),
            enabled: true,
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Everywhere,
    App(String),
}

fn entry<'a>(profile: &'a Profile, scope: &Scope) -> Result<Option<&'a App>, String> {
    match scope {
        Scope::Everywhere => Ok(None),
        Scope::App(name) => profile
            .app_settings
            .iter()
            .find(|app| &app.name == name)
            .map(Some)
            .ok_or_else(|| format!("There is no app named {name}.")),
    }
}

fn index(profile: &Profile, scope: &Scope) -> Result<usize, String> {
    let Scope::App(name) = scope else {
        return Err("Choose an app first.".into());
    };
    profile
        .app_settings
        .iter()
        .position(|app| &app.name == name)
        .ok_or_else(|| "Choose an app first.".into())
}

/// Resolve the selected scope, including a disabled app when editing it.
pub fn effective(profile: &Profile, scope: &Scope) -> Result<Profile, String> {
    let mut resolved = Profile {
        name: profile.name.clone(),
        apps: profile.apps.clone(),
        devices: profile.devices.clone(),
        macros: profile.macros.clone(),
        extra: profile.extra.clone(),
        app_settings: Vec::new(),
    };
    if let Some(app) = entry(profile, scope)? {
        for (id, patch) in &app.devices {
            match settings::overlay(resolved.devices.get(id), patch)
                .map_err(|e| format!("{id}: {e}"))?
            {
                Some(device) => {
                    resolved.devices.insert(id.clone(), device);
                }
                None => {
                    resolved.devices.remove(id);
                }
            }
        }
        if let Some(macros) = &app.macros {
            resolved.macros.clone_from(macros);
        }
    }
    Ok(resolved)
}

pub fn set_for(profile: &mut Profile, scope: &Scope, edited: &Profile) -> Result<(), String> {
    set_for_settings(profile, scope, edited, &[])
}

/// In an app scope, edit only the listed settings when the list is non-empty,
/// retaining even values equal to Everywhere. An empty list infers edits.
/// The device ID is ignored for the profile-wide macro library.
pub fn set_for_settings(
    profile: &mut Profile,
    scope: &Scope,
    edited: &Profile,
    touched: &[(&str, Setting)],
) -> Result<(), String> {
    let mut changed = profile.clone();
    if *scope == Scope::Everywhere {
        changed.devices.clone_from(&edited.devices);
        changed.macros.clone_from(&edited.macros);
    } else {
        let i = index(profile, scope)?;
        let old = effective(profile, scope)?;
        let app = &mut changed.app_settings[i];
        let ids: BTreeSet<_> = old
            .devices
            .keys()
            .chain(edited.devices.keys())
            .map(String::as_str)
            .chain(touched.iter().map(|&(id, _)| id))
            .collect();
        for id in ids {
            let before = settings::snapshot(old.devices.get(id));
            let after = settings::snapshot(edited.devices.get(id));
            let base = settings::snapshot(profile.devices.get(id));
            let patch = app.devices.entry(id.into()).or_default();
            for key in settings::keys() {
                let explicit = touched
                    .iter()
                    .any(|&(device, setting)| device == id && setting.key() == key);
                if explicit || (touched.is_empty() && before.get(key) != after.get(key)) {
                    if !explicit && base.get(key) == after.get(key) {
                        patch.remove(key);
                    } else {
                        patch.insert(
                            key.into(),
                            after.get(key).cloned().unwrap_or_else(settings::unset),
                        );
                    }
                }
            }
        }
        app.devices.retain(|_, patch| !patch.is_empty());
        let macros_touched = touched
            .iter()
            .any(|&(_, setting)| setting == Setting::Macros);
        if macros_touched || (touched.is_empty() && edited.macros != old.macros) {
            app.macros =
                (macros_touched || edited.macros != profile.macros).then(|| edited.macros.clone());
        }
    }
    changed.validate()?;
    *profile = changed;
    Ok(())
}

pub fn everywhere_value(profile: &Profile, device: &str, setting: Setting) -> Option<Value> {
    if setting == Setting::Macros {
        return Value::try_from(&profile.macros).ok();
    }
    settings::snapshot(profile.devices.get(device)).remove(setting.key())
}

/// Outer None means inherited. Inner None means the app explicitly clears this setting.
pub fn own_value(
    profile: &Profile,
    scope: &Scope,
    device: &str,
    setting: Setting,
) -> Option<Option<Value>> {
    let app = entry(profile, scope).ok()??;
    if setting == Setting::Macros {
        return Some(Some(Value::try_from(app.macros.as_ref()?).ok()?));
    }
    app.devices
        .get(device)?
        .get(setting.key())
        .map(settings::value)
}

pub fn is_own(profile: &Profile, scope: &Scope, device: &str, setting: Setting) -> bool {
    own_value(profile, scope, device, setting).is_some()
}

fn change_app(
    profile: &mut Profile,
    scope: &Scope,
    edit: impl FnOnce(&mut App),
) -> Result<(), String> {
    let i = index(profile, scope)?;
    let mut changed = profile.clone();
    edit(&mut changed.app_settings[i]);
    changed.validate()?;
    *profile = changed;
    Ok(())
}

pub fn reset(
    profile: &mut Profile,
    scope: &Scope,
    device: &str,
    setting: Setting,
) -> Result<(), String> {
    change_app(profile, scope, |app| {
        if setting == Setting::Macros {
            app.macros = None;
        } else if let Some(patch) = app.devices.get_mut(device) {
            patch.remove(setting.key());
            if patch.is_empty() {
                app.devices.remove(device);
            }
        }
    })
}

pub fn reset_all(profile: &mut Profile, scope: &Scope) -> Result<(), String> {
    change_app(profile, scope, clear_overrides)
}

fn clear_overrides(app: &mut App) {
    app.devices.retain(|_, patch| {
        for key in settings::keys() {
            patch.remove(key);
        }
        !patch.is_empty()
    });
    app.macros = None;
}

/// Copy the source app's own settings. Copying Everywhere restores inheritance.
pub fn copy_from(profile: &mut Profile, destination: &Scope, source: &Scope) -> Result<(), String> {
    let source = entry(profile, source)?.cloned();
    change_app(profile, destination, |target| {
        clear_overrides(target);
        if let Some(source) = source {
            for (id, patch) in source.devices {
                for key in settings::keys() {
                    if let Some(value) = patch.get(key) {
                        target
                            .devices
                            .entry(id.clone())
                            .or_default()
                            .insert(key.into(), value.clone());
                    }
                }
            }
            target.macros = source.macros;
        }
    })
}

pub fn rename(profile: &mut Profile, scope: &Scope, name: &str) -> Result<Scope, String> {
    let name = name.trim();
    change_app(profile, scope, |app| app.name = name.into())?;
    Ok(Scope::App(name.into()))
}

pub fn remove(profile: &mut Profile, scope: &Scope) -> Result<(), String> {
    let i = index(profile, scope)?;
    profile.app_settings.remove(i);
    Ok(())
}

pub fn enable(profile: &mut Profile, scope: &Scope, enabled: bool) -> Result<(), String> {
    change_app(profile, scope, |app| app.enabled = enabled)
}

pub fn add(
    profile: &mut Profile,
    name: &str,
    exes: impl IntoIterator<Item = impl AsRef<str>>,
) -> Result<Scope, String> {
    let name = name.trim();
    let mut changed = profile.clone();
    changed.app_settings.push(App::new(name, exes));
    changed.validate()?;
    *profile = changed;
    Ok(Scope::App(name.into()))
}

pub(crate) fn validate(profile: &Profile) -> Result<(), String> {
    let mut names = BTreeSet::new();
    for app in &profile.app_settings {
        if app.name.trim().is_empty() || !names.insert(app.name.to_lowercase()) {
            return Err("Each app needs a different name.".into());
        }
        effective(profile, &Scope::App(app.name.clone()))?
            .validate_settings()
            .map_err(|error| format!("{}: {error}", app.name))?;
    }
    Ok(())
}

fn matching(profile: &Profile, exe: &str) -> Scope {
    profile
        .app_settings
        .iter()
        .find(|app| app.enabled && app.exe_names.iter().any(|name| name == exe))
        .map_or(Scope::Everywhere, |app| Scope::App(app.name.clone()))
}
