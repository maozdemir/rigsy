use super::*;
use crate::profile::PointerFields;

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum EditError {
    #[error("{label} needs an Everywhere value on {device}.", label = .0.label(), device = .1)]
    NeedsEverywhere(Setting, String, Option<Value>),
    #[error("{0}")]
    Invalid(String),
}

impl From<String> for EditError {
    fn from(error: String) -> Self {
        Self::Invalid(error)
    }
}

/// An explicit restoration value to save in the same edit as the app override.
pub struct EverywhereValue<'a> {
    pub device: &'a str,
    pub setting: Setting,
    pub value: Value,
}

pub fn set_for(profile: &mut Profile, scope: &Scope, edited: &Profile) -> Result<(), EditError> {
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
) -> Result<(), EditError> {
    set_for_with_everywhere(profile, scope, edited, touched, &[], None)
}

/// Commit the app edit and the supplied Everywhere values together. Cached
/// device status can supply editor suggestions without opening a device.
pub fn set_for_with_everywhere(
    profile: &mut Profile,
    scope: &Scope,
    edited: &Profile,
    touched: &[(&str, Setting)],
    everywhere: &[EverywhereValue<'_>],
    status: Option<(&str, &crate::manager::Status)>,
) -> Result<(), EditError> {
    let mut changed = profile.clone();
    if *scope == Scope::Everywhere {
        changed.devices.clone_from(&edited.devices);
        changed.macros.clone_from(&edited.macros);
        for (id, config) in &mut changed.devices {
            config.mark_pointer_fields(touched_pointer(id, touched));
        }
    } else {
        let i = index(profile, scope)?;
        let (old, mut old_warnings) = resolve(profile, Some(&profile.app_settings[i]));
        for value in everywhere {
            if value.setting == Setting::Macros {
                changed.macros = value
                    .value
                    .clone()
                    .try_into()
                    .map_err(|e: toml::de::Error| EditError::Invalid(e.to_string()))?;
            } else {
                let patch = [(value.setting.key().to_owned(), value.value.clone())]
                    .into_iter()
                    .collect();
                let config = settings::overlay(changed.devices.get(value.device), &patch)?
                    .ok_or_else(|| EditError::Invalid("Choose an Everywhere value.".into()))?;
                changed.devices.insert(value.device.into(), config);
            }
        }
        let app = &mut changed.app_settings[i];
        let ids: BTreeSet<_> = old
            .devices
            .keys()
            .chain(edited.devices.keys())
            .map(String::as_str)
            .chain(touched.iter().map(|&(id, _)| id))
            .collect();
        for id in ids {
            let status = status
                .filter(|(device, _)| *device == id)
                .map(|(_, status)| status);
            let before = settings::snapshot(old.devices.get(id));
            let mut after = edited.devices.get(id).cloned();
            if let Some(config) = &mut after {
                config.mark_pointer_fields(touched_pointer(id, touched));
            }
            let mut after = settings::snapshot(after.as_ref());
            if touched.contains(&(id, Setting::SoundEngine)) {
                after.entry(Setting::SoundEngine.key()).or_insert(Value::Boolean(false));
            }
            let base = settings::snapshot(changed.devices.get(id));
            let patch = app.devices.entry(id.into()).or_default();
            for key in settings::keys() {
                let explicit = touched
                    .iter()
                    .any(|&(device, setting)| device == id && setting.key() == key);
                if explicit || (touched.is_empty() && before.get(key) != after.get(key)) {
                    if !explicit && base.get(key) == after.get(key) {
                        patch.remove(key);
                    } else {
                        if let Some(setting) =
                            Setting::DEVICE_SETTINGS.iter().find(|s| s.key() == key)
                        {
                            if after.contains_key(key)
                                && !base.contains_key(key)
                                && !hardware::can_restore(*setting, id, status)
                            {
                                return Err(EditError::NeedsEverywhere(
                                    *setting,
                                    id.into(),
                                    hardware::suggestion(*setting, status),
                                ));
                            }
                        }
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
            let own: Vec<_> = edited
                .macros
                .iter()
                .filter(|item| !changed.macros.contains(item))
                .cloned()
                .collect();
            if !own.is_empty()
                && app.macros.is_none()
                && changed.macros.is_empty()
                && !everywhere
                    .iter()
                    .any(|value| value.setting == Setting::Macros)
            {
                return Err(EditError::NeedsEverywhere(
                    Setting::Macros,
                    String::new(),
                    Some(Value::Array(Vec::new())),
                ));
            }
            app.macros = (!own.is_empty()).then_some(own);
            app.hidden_macros = changed.macros.iter()
                .filter(|base| !edited.macros.iter().any(|item| item.name == base.name))
                .map(|base| base.name.clone())
                .collect();
        }
        let (_, warnings) = resolve(&changed, entry(&changed, scope)?);
        for warning in warnings {
            let Some(i) = old_warnings.iter().position(|old| *old == warning) else {
                return Err(EditError::Invalid(warning));
            };
            old_warnings.swap_remove(i);
        }
    }
    changed.validate()?;
    *profile = changed;
    Ok(())
}

fn touched_pointer(id: &str, touched: &[(&str, Setting)]) -> PointerFields {
    let has = |setting| touched.contains(&(id, setting));
    PointerFields {
        dpi: has(Setting::Dpi),
        poll_rate: has(Setting::PollRate),
        low_battery_warning: has(Setting::LowBatteryWarning),
    }
}
