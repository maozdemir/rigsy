//! Sparse foreground-app settings and the window's editing interface.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use toml::{Table, Value};

use crate::{profile::Profile, protocol::dart::Macro};

mod edits;
mod foreground;
pub(crate) mod hardware;
pub(crate) mod settings;
mod state;

pub use edits::{set_for, set_for_settings, set_for_with_everywhere, EditError, EverywhereValue};
pub use foreground::{suggestible, watch_foreground, ForegroundEvent, ForegroundSource};
pub use settings::Setting;
pub use state::{AppInfo, Controller, Foreground, Transition};
pub use toml::Value as SettingValue;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct App {
    pub name: String,
    #[serde(deserialize_with = "read_exes")]
    pub exe_names: Vec<String>,
    #[serde(default = "enabled")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub devices: BTreeMap<String, Table>,
    /// Macros added or replaced by name in this app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macros: Option<Vec<Macro>>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub hidden_macros: BTreeSet<String>,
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

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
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
    Ok(resolve(profile, entry(profile, scope)?).0)
}

fn resolve(profile: &Profile, app: Option<&App>) -> (Profile, Vec<String>) {
    let mut warnings = Vec::new();
    let mut resolved = Profile {
        name: profile.name.clone(),
        apps: profile.apps.clone(),
        devices: profile.devices.clone(),
        macros: profile.macros.clone(),
        extra: profile.extra.clone(),
        app_settings: Vec::new(),
    };
    if let Some(app) = app {
        use crate::protocol::dart::{Binding, Button};
        resolved.macros.retain(|item| !app.hidden_macros.contains(&item.name));
        for item in app.macros.iter().flatten() {
            if let Some(existing) = resolved.macros.iter_mut().find(|m| m.name == item.name) {
                *existing = item.clone();
            } else {
                resolved.macros.push(item.clone());
            }
        }
        for (id, patch) in &app.devices {
            let base = profile.devices.get(id);
            let device = match settings::overlay(base, patch) {
                Ok(device) => device,
                Err(error) => {
                    warnings.push(format!("{id}: {error}"));
                    continue;
                }
            };
            if let Some(mut device) = device {
                if let Some(buttons) = &mut device.buttons {
                    for button in Button::ALL {
                        if let Binding::Macro(name) = buttons.get(button) {
                            let valid = resolved.macros.iter().any(|m| m.name == *name && m.problem().is_none());
                            if !valid {
                                warnings.push(format!("{id}: dropped {} binding for macro {name}.", button.label()));
                                *buttons.get_mut(button) = base.and_then(|d| d.buttons.as_ref())
                                    .map(|b| b.get(button))
                                    .filter(|binding| !matches!(binding, Binding::Macro(_)))
                                    .cloned().unwrap_or(Binding::Disabled);
                            }
                        }
                    }
                }
                let validation = Profile {
                    devices: [(id.clone(), device.clone())].into(),
                    macros: resolved.macros.clone(),
                    ..Profile::default()
                };
                if let Err(error) = validation.validate_settings() {
                    warnings.push(error);
                    continue;
                }
                resolved.devices.insert(id.clone(), device);
            } else {
                resolved.devices.remove(id);
            }
        }
        // An app macro can also affect an inherited binding. Ignore invalid
        // replacements so the Everywhere binding remains usable.
        for item in &mut resolved.macros {
            if item.problem().is_some() {
                if let Some(base) = profile.macros.iter().find(|base| base.name == item.name) {
                    warnings.push(format!("Ignored invalid replacement for macro {}.", item.name));
                    *item = base.clone();
                }
            }
        }
    }
    (resolved, warnings)
}

pub fn everywhere_value(profile: &Profile, device: &str, setting: Setting) -> Option<Value> {
    if setting == Setting::Macros {
        return Value::try_from(&profile.macros).ok();
    }
    settings::snapshot(profile.devices.get(device)).remove(setting.key())
        .or_else(|| (setting == Setting::SoundEngine).then_some(Value::Boolean(false)))
}

pub fn changed_settings(before: &Profile, after: &Profile) -> Vec<(String, Setting)> {
    settings::changed(before, after)
}

pub fn restoration_suggestion(setting: Setting, status: &crate::manager::Status) -> Option<Value> {
    hardware::suggestion(setting, Some(status))
}

pub fn parse_setting_value(text: &str) -> Result<Value, String> {
    let mut values: Table = format!("value = {text}").parse::<Table>().map_err(|e| e.to_string())?;
    values.remove("value").ok_or_else(|| "Choose an Everywhere value.".into())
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
        return if app.macros.is_some() || !app.hidden_macros.is_empty() {
            Some(Some(Value::try_from(app.macros.as_deref().unwrap_or_default()).ok()?))
        } else {
            None
        };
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
            app.hidden_macros.clear();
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
    app.hidden_macros.clear();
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
            target.hidden_macros = source.hidden_macros;
        }
    })
}

pub fn rename(profile: &mut Profile, scope: &Scope, name: &str) -> Result<Scope, String> {
    let name = name.trim();
    let i = index(profile, scope)?;
    check_name(profile, name, Some(i))?;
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
    check_name(profile, name, None)?;
    let mut changed = profile.clone();
    let app = App::new(name, exes);
    for exe in &app.exe_names {
        if let Some(other) = profile.app_settings.iter().find(|other|
            other.exe_names.iter().any(|name| name.eq_ignore_ascii_case(exe)))
        {
            return Err(format!("{exe} is already assigned to {}.", other.name));
        }
    }
    changed.app_settings.push(app);
    changed.validate()?;
    *profile = changed;
    Ok(Scope::App(name.into()))
}

fn check_name(profile: &Profile, name: &str, skip: Option<usize>) -> Result<(), String> {
    if name.trim().is_empty() || profile.app_settings.iter().enumerate().any(|(i, app)| {
        Some(i) != skip && app.name.to_lowercase() == name.to_lowercase()
    }) {
        return Err("Each app needs a different name.".into());
    }
    Ok(())
}

/// Warnings for enabled app overrides that cannot be used.
pub fn warnings(profile: &Profile) -> Vec<String> {
    profile.app_settings.iter().enumerate().filter(|(_, app)| app.enabled).flat_map(|(i, app)| {
        let mut messages = resolve(profile, Some(app)).1;
        if let Err(error) = check_name(profile, &app.name, Some(i)) {
            messages.push(error);
        }
        for (other_id, other) in profile.app_settings.iter().enumerate() {
            if i != other_id && other.enabled {
                for exe in app.exe_names.iter().filter(|exe| other.exe_names.contains(exe)) {
                    messages.push(format!("{exe} is also assigned to {}.", other.name));
                }
            }
        }
        messages.into_iter().map(|warning| format!("{}: {warning}", app.name))
    }).collect()
}

fn matching(profile: &Profile, exe: &str) -> Scope {
    profile
        .app_settings
        .iter()
        .find(|app| app.enabled && app.exe_names.iter().any(|name| name == exe))
        .map_or(Scope::Everywhere, |app| Scope::App(app.name.clone()))
}
