use std::collections::BTreeSet;

use toml::{Table, Value};

use crate::{
    manager::Status,
    profile::{DeviceConfig, HeadsetPrefs, LivePointer, Pointer},
    protocol::{dart, universal::AudioField},
};

use super::{settings, Setting};

const READABLE: &[Setting] = &[
    Setting::MicMute,
    Setting::Sidetone, Setting::SidetoneVolume, Setting::AutoOff,
    Setting::VoicePrompts, Setting::Filters, Setting::PolarPattern,
    Setting::MonitorBalance, Setting::LiveDpi, Setting::LivePollRate,
];

pub(super) fn can_restore(setting: Setting, id: &str, status: Option<&Status>) -> bool {
    if setting == Setting::Sidetone && id.split('#').next() == Some("cloud-ii-wireless") {
        return false;
    }
    if status.is_some_and(|s| observed_values(s).contains_key(setting.key())) {
        return true;
    }
    // Sound is scoped to Rigsy's engine, whose neutral settings are known.
    if id == crate::engine::DEVICE && setting.key().starts_with("sound.") {
        return true;
    }
    READABLE.contains(&setting)
}

pub(super) fn suggestion(
    setting: Setting, status: Option<&Status>,
) -> Option<Value> {
    match setting {
        Setting::Sidetone => Some(Value::Boolean(status.and_then(|s| s.sidetone).unwrap_or(false))),
        Setting::Equaliser => Value::try_from([0.0; 10]).ok(),
        Setting::Dpi => {
            // The stored report exposes DPI and colours, but not the enabled
            // mask. Present these as a suggestion the user can confirm.
            let status = status?;
            let mut pointer = Pointer::default();
            for (stage, (dpi, color)) in pointer.stages.iter_mut().zip(status.stored_stages?) {
                stage.dpi = dpi;
                stage.color = color;
            }
            if let Some(active) = status.active_stage.map(usize::from).filter(|i| *i < dart::STAGES) {
                pointer.active_stage = active;
                pointer.stages[active].enabled = true;
            }
            settings::snapshot(Some(&DeviceConfig { pointer: Some(pointer), ..Default::default() }))
                .remove(setting.key())
        }
        Setting::Lighting | Setting::Brightness => {
            let lighting = status?.controlled_lighting.clone()?;
            settings::snapshot(Some(&DeviceConfig { lighting: Some(lighting), ..Default::default() }))
                .remove(setting.key())
        }
        _ => None,
    }
}

/// This state belongs to the device ID and survives an interrupted link.
#[derive(Clone, Default)]
pub(crate) struct Baseline {
    values: Table,
    owned: BTreeSet<&'static str>,
}

impl Baseline {
    pub(crate) fn forget_unowned(&mut self) {
        self.values.retain(|key, _| self.owned.contains(key));
    }

    pub(crate) fn resolve(
        &mut self, base: &DeviceConfig, desired: &DeviceConfig, status: &Status,
    ) -> DeviceConfig {
        let everywhere = settings::snapshot(Some(base));
        let requested = settings::snapshot(Some(desired));
        let observed = observed_values(status);
        let mut patch = Table::new();
        for setting in Setting::DEVICE_SETTINGS {
            let key = setting.key();
            let base = everywhere.get(key);
            let want = requested.get(key).filter(|want| Some(*want) != base);
            let was_owned = self.owned.contains(key);
            if let Some(value) = base.or_else(|| (!was_owned).then(|| observed.get(key)).flatten()) {
                self.values.insert(key.into(), value.clone());
            }
            if base.is_some() && !requested.contains_key(key)
                && (matches!(setting, Setting::Buttons) || key.starts_with("pointer."))
            {
                self.owned.remove(key);
                patch.insert(key.into(), settings::unset());
            } else if let Some(want) = want.filter(|_| self.values.contains_key(key)) {
                self.owned.insert(key);
                patch.insert(key.into(), want.clone());
            } else if self.owned.remove(key) && base.is_none() {
                if let Some(value) = self.values.get(key) {
                    patch.insert(key.into(), value.clone());
                }
            }
        }
        settings::overlay(Some(base), &patch).ok().flatten().unwrap_or_else(|| base.clone())
    }

    pub(crate) fn confirm_live_restore(
        &mut self, before: &Self, expected: LivePointer, actual: &Status,
    ) {
        for (setting, restored) in [
            (Setting::LiveDpi, expected.dpi == actual.live_pointer.dpi),
            (Setting::LivePollRate, expected.interval_ms == actual.live_pointer.interval_ms),
        ] {
            if !restored && before.owned.contains(setting.key()) {
                self.owned.insert(setting.key());
            }
        }
    }

    pub(crate) fn before_write(&self, previous: &Self) -> Self {
        let mut pending = self.clone();
        pending.owned.extend(previous.owned.iter().copied());
        pending
    }

    pub(crate) fn for_save(&self, base: &DeviceConfig) -> DeviceConfig {
        let configured = settings::snapshot(Some(base));
        let patch = self.owned.iter().filter_map(|key|
            (!configured.contains_key(*key)).then(|| self.values.get(*key))
                .flatten().map(|value| ((*key).into(), value.clone()))
        ).collect();
        settings::overlay(Some(base), &patch).ok().flatten().unwrap_or_else(|| base.clone())
    }
}

fn observed_values(status: &Status) -> Table {
    settings::snapshot(Some(&DeviceConfig {
        headset: Some(HeadsetPrefs {
            mic_muted: status.mic_muted,
            sidetone: status.sidetone,
            sidetone_volume: status.sidetone_volume,
            auto_off: status.auto_off.or_else(|| {
                let seconds = status.auto_off_seconds?;
                if seconds.is_multiple_of(60) { u8::try_from(seconds / 60).ok() } else { None }
            }),
            voice_prompts: status.voice_prompts,
            filters: status
                .audio
                .as_ref()
                .and_then(|audio| audio.value(AudioField::Filters)),
            polar_pattern: status.polar_pattern,
            monitor_balance: status.monitor_balance,
            ..HeadsetPrefs::default()
        }),
        live_pointer: Some(LivePointer {
            dpi: status.live_pointer.dpi,
            interval_ms: status.live_pointer.interval_ms,
        }),
        ..DeviceConfig::default()
    }))
}
