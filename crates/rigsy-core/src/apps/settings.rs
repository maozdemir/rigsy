use serde::{Deserialize, Serialize};
use toml::{Table, Value};

use crate::profile::{DeviceConfig, Pointer, PointerFields, Profile};

macro_rules! settings {
    ($($name:ident => $key:literal, $label:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Setting {
            $($name,)*
            Macros,
        }

        impl Setting {
            pub const DEVICE_SETTINGS: &[Self] = &[$(Self::$name,)*];

            pub fn key(self) -> &'static str {
                match self {
                    $(Self::$name => $key,)*
                    Self::Macros => "macros",
                }
            }

            pub fn label(self) -> &'static str {
                match self {
                    $(Self::$name => $label,)*
                    Self::Macros => "Macros",
                }
            }
        }
    };
}

settings! {
    Dpi => "pointer.dpi", "DPI stages";
    PollRate => "pointer.poll_rate", "Polling rate";
    LowBatteryWarning => "pointer.low_battery_warning", "Low battery warning";
    LiveDpi => "live_pointer.dpi", "DPI";
    LivePollRate => "live_pointer.interval_ms", "Polling interval (ms)";
    Lighting => "lighting.layers", "Lighting";
    Brightness => "lighting.brightness", "Brightness";
    Buttons => "buttons", "Button bindings";
    MicMute => "headset.mic_muted", "Microphone";
    Sidetone => "headset.sidetone", "Sidetone";
    SidetoneVolume => "headset.sidetone_volume", "Sidetone volume";
    AutoOff => "headset.auto_off", "Auto-off";
    VoicePrompts => "headset.voice_prompts", "Voice prompts";
    Equaliser => "headset.equalizer", "Headset equaliser";
    Filters => "headset.filters", "Filters";
    PolarPattern => "headset.polar_pattern", "Polar pattern";
    MonitorBalance => "headset.monitor_balance", "Monitor balance";
    SoundEngine => "sound.paused", "Sound engine";
    Surround => "sound.surround", "Surround";
    Room => "sound.room", "Room";
    Distance => "sound.distance", "Distance";
    FrontWidth => "sound.front_width", "Front width";
    RearWidth => "sound.rear_width", "Rear width";
    SoundEqualiser => "sound.eq", "Sound equaliser";
    Bass => "sound.bass", "Bass";
    MicCleanup => "sound.mic_cleanup", "Mic clean-up";
}

pub(super) fn changed(before: &Profile, after: &Profile) -> Vec<(String, Setting)> {
    let ids: std::collections::BTreeSet<_> = before.devices.keys().chain(after.devices.keys()).collect();
    let mut changes = Vec::new();
    for id in ids {
        let old = snapshot(before.devices.get(id));
        let new = snapshot(after.devices.get(id));
        for &setting in Setting::DEVICE_SETTINGS {
            let key = setting.key();
            let default = match setting {
                Setting::FrontWidth | Setting::RearWidth => Some(Value::Float(1.0)),
                Setting::SoundEngine => Some(Value::Boolean(false)),
                _ => None,
            };
            if old.get(key).or(default.as_ref()) != new.get(key).or(default.as_ref()) {
                changes.push((id.clone(), setting));
            }
        }
    }
    if before.macros != after.macros {
        changes.push((String::new(), Setting::Macros));
    }
    changes
}

const EMPTY_SECTIONS: &[&str] = &["@device", "@headset", "@sound", "@live_pointer"];

pub(super) fn keys() -> impl Iterator<Item = &'static str> {
    Setting::DEVICE_SETTINGS
        .iter()
        .map(|s| s.key())
        .chain(EMPTY_SECTIONS.iter().copied())
}

#[derive(Serialize, Deserialize)]
struct Dpi {
    active_stage: usize,
    stages: [crate::protocol::dart::Stage; crate::protocol::dart::STAGES],
}

pub(super) fn snapshot(config: Option<&DeviceConfig>) -> Table {
    let Some(config) = config else {
        return Table::new();
    };
    let plain = Table::try_from(config).expect("device settings are TOML values");
    let mut values = Table::new();
    for key in keys() {
        if let Some(fields) = config.pointer_fields {
            let managed = match key {
                "pointer.dpi" => fields.dpi,
                "pointer.poll_rate" => fields.poll_rate,
                "pointer.low_battery_warning" => fields.low_battery_warning,
                _ => true,
            };
            if !managed {
                continue;
            }
        }
        let value = match key {
            "@device" => plain.is_empty().then_some(Value::Boolean(true)),
            "lighting.layers" if config.lighting.as_ref().is_some_and(|lights| lights.off) => {
                // Keep the power state with the layers so one app reset restores both.
                let lighting = plain.get("lighting").unwrap();
                Some(Value::Table([
                    ("layers".into(), lighting.get("layers").unwrap().clone()),
                    ("off".into(), Value::Boolean(true)),
                ].into_iter().collect()))
            }
            "pointer.dpi" => config.pointer.as_ref().map(|p| {
                Value::try_from(Dpi {
                    active_stage: p.active_stage,
                    stages: p.stages,
                })
                .expect("DPI stages are TOML values")
            }),
            "sound.front_width" | "sound.rear_width" => {
                let index = usize::from(key == "sound.rear_width");
                plain
                    .get("sound")
                    .and_then(|sound| sound.get("width"))
                    .and_then(Value::as_array)
                    .and_then(|width| width.get(index))
                    .cloned()
            }
            key if key.starts_with('@') => plain.get(&key[1..]).and_then(|v| {
                v.as_table()
                    .filter(|t| t.is_empty())
                    .map(|_| Value::Boolean(true))
            }),
            key => match key.split_once('.') {
                Some((section, field)) => plain.get(section).and_then(|v| v.get(field)),
                None => plain.get(key),
            }
            .cloned(),
        };
        if let Some(value) = value {
            values.insert(key.into(), value);
        }
    }
    values
}

pub(super) fn unset() -> Value {
    Value::Table(
        [("unset".into(), Value::Boolean(true))]
            .into_iter()
            .collect(),
    )
}

pub(super) fn value(v: &Value) -> Option<Value> {
    (v != &unset()).then(|| v.clone())
}

fn section<'a>(table: &'a mut Table, key: &str) -> &'a mut Table {
    table
        .entry(key)
        .or_insert_with(|| Value::Table(Table::new()))
        .as_table_mut()
        .expect("sections are tables")
}

pub(super) fn overlay(
    base: Option<&DeviceConfig>,
    patch: &Table,
) -> Result<Option<DeviceConfig>, String> {
    let mut values = snapshot(base);
    let mut plain = Table::new();
    if let Some(onboard) = base.and_then(|d| d.onboard) {
        plain.insert(
            "onboard".into(),
            Value::try_from(onboard).map_err(|e| e.to_string())?,
        );
    }
    for key in keys() {
        if let Some(change) = patch.get(key) {
            match value(change) {
                Some(change) => {
                    values.insert(key.into(), change);
                }
                None => {
                    values.remove(key);
                }
            }
        }
    }
    let pointer = PointerFields {
        dpi: values.contains_key(Setting::Dpi.key()),
        poll_rate: values.contains_key(Setting::PollRate.key()),
        low_battery_warning: values.contains_key(Setting::LowBatteryWarning.key()),
    };
    if (pointer.dpi || pointer.poll_rate || pointer.low_battery_warning)
        && !(pointer.dpi && pointer.poll_rate && pointer.low_battery_warning)
    {
        plain.insert("pointer_fields".into(), Value::try_from(pointer).map_err(|e| e.to_string())?);
    }
    let keep_empty = values.remove("@device").is_some();
    let front = values.remove("sound.front_width");
    let rear = values.remove("sound.rear_width");
    if front.is_some() || rear.is_some() {
        section(&mut plain, "sound").insert(
            "width".into(),
            Value::Array(
                [front, rear]
                    .into_iter()
                    .map(|value| value.unwrap_or(Value::Float(1.0)))
                    .collect(),
            ),
        );
    }
    for (key, value) in values {
        match key.as_str() {
            "lighting.layers" => {
                let lighting = section(&mut plain, "lighting");
                if let Value::Table(mut state) = value {
                    let layers = state.remove("layers").ok_or("Lighting state needs layers.")?;
                    lighting.insert("layers".into(), layers);
                    if let Some(off) = state.remove("off") {
                        lighting.insert("off".into(), off);
                    }
                } else {
                    lighting.insert("layers".into(), value);
                }
            }
            "pointer.dpi" => {
                let dpi: Dpi = value
                    .try_into()
                    .map_err(|e: toml::de::Error| e.to_string())?;
                let pointer = section(&mut plain, "pointer");
                pointer.insert(
                    "active_stage".into(),
                    Value::Integer(dpi.active_stage as i64),
                );
                pointer.insert(
                    "stages".into(),
                    Value::try_from(dpi.stages).map_err(|e| e.to_string())?,
                );
            }
            key if key.starts_with('@') => {
                section(&mut plain, &key[1..]);
            }
            key => match key.split_once('.') {
                Some((group, field)) => {
                    section(&mut plain, group).insert(field.into(), value);
                }
                None => {
                    plain.insert(key.into(), value);
                }
            },
        }
    }
    // A setting may outlive the Everywhere section from which it originally inherited.
    fill_defaults(&mut plain, "pointer", Pointer::default());
    fill_defaults(&mut plain, "lighting", crate::effects::Lighting::default());
    if plain.is_empty() && !keep_empty {
        return Ok(None);
    }
    plain
        .try_into()
        .map(Some)
        .map_err(|e: toml::de::Error| e.to_string())
}

fn fill_defaults(plain: &mut Table, key: &str, defaults: impl Serialize) {
    if let Some(table) = plain.get_mut(key).and_then(Value::as_table_mut) {
        for (field, default) in Table::try_from(defaults).expect("defaults are TOML values") {
            table.entry(field).or_insert(default);
        }
    }
}
