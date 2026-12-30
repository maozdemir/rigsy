use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
};

use toml::{Table, Value};

use crate::{
    manager::{Device, Status},
    profile::{DeviceConfig, HeadsetPrefs, LivePointer, Profile},
    protocol::universal::AudioField,
};

use super::{settings, Setting};

const READABLE: &[Setting] = &[
    Setting::Sidetone,
    Setting::SidetoneVolume,
    Setting::AutoOff,
    Setting::VoicePrompts,
    Setting::Filters,
    Setting::PolarPattern,
    Setting::MonitorBalance,
    Setting::LiveDpi,
    Setting::LivePollRate,
];

/// Keeps the device's observed setting when an app temporarily takes control of
/// a value left unset in Everywhere. Snapshots live only for this connection.
#[derive(Default)]
pub struct DeviceBaselines {
    connected: BTreeMap<String, Connection>,
}

struct Connection {
    device: Weak<Device>,
    saved: BTreeMap<&'static str, Saved>,
}

struct Saved {
    value: Option<Value>,
    sent: bool,
}

impl Saved {
    fn choose(&mut self, want: Option<&Value>, everywhere: Option<&Value>) -> Option<Value> {
        if want.is_some() {
            if self.sent || want != self.value.as_ref() || everywhere.is_some() {
                self.sent = true;
                return None;
            }
            // The original value is already on this device.
            return Some(settings::unset());
        }
        self.sent.then(|| self.value.clone()).flatten()
    }
}

impl DeviceBaselines {
    /// Call before applying a resolved profile through the manager. Reading
    /// cached device status does not issue any device command.
    pub fn resolve(
        &mut self,
        devices: &[Arc<Device>],
        everywhere: &Profile,
        mut profile: Profile,
    ) -> Result<Profile, String> {
        self.connected.retain(|id, connection| {
            devices
                .iter()
                .any(|device| &device.id == id && connection.device.ptr_eq(&Arc::downgrade(device)))
        });
        for device in devices {
            let id = &device.id;
            let desired = profile.devices.get(id);
            let base = everywhere.devices.get(id);
            if desired == base && !self.connected.contains_key(id) {
                continue;
            }
            let snapshot = settings::snapshot(desired);
            let baseline = settings::snapshot(base);
            let connection = self
                .connected
                .entry(id.clone())
                .or_insert_with(|| Connection {
                    device: Arc::downgrade(device),
                    saved: BTreeMap::new(),
                });
            let mut observed = None;
            let mut patch = Table::new();
            for setting in READABLE {
                let key = setting.key();
                let want = snapshot.get(key);
                let base = baseline.get(key);
                if want.is_some() && base.is_none() {
                    connection.saved.entry(key).or_insert_with(|| Saved {
                        value: observed
                            .get_or_insert_with(|| observed_values(&device.status()))
                            .remove(key),
                        sent: false,
                    });
                }
                if let Some(saved) = connection.saved.get_mut(key) {
                    if let Some(value) = saved.choose(want, base) {
                        patch.insert(key.into(), value);
                    }
                }
            }
            if !patch.is_empty() {
                match settings::overlay(desired, &patch)? {
                    Some(config) => {
                        profile.devices.insert(id.clone(), config);
                    }
                    None => {
                        profile.devices.remove(id);
                    }
                }
            }
        }
        Ok(profile)
    }
}

fn observed_values(status: &Status) -> Table {
    settings::snapshot(Some(&DeviceConfig {
        headset: Some(HeadsetPrefs {
            sidetone: status.sidetone,
            sidetone_volume: status.sidetone_volume,
            auto_off: status.auto_off,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observed_voice_value_is_only_sent_to_restore_a_change() {
        let on = Value::Boolean(true);
        let off = Value::Boolean(false);
        let mut saved = Saved {
            value: Some(on.clone()),
            sent: false,
        };
        assert_eq!(saved.choose(Some(&on), None), Some(settings::unset()));
        assert_eq!(saved.choose(None, None), None);
        assert_eq!(saved.choose(Some(&off), None), None);
        assert_eq!(saved.choose(None, None), Some(on));
    }
}
