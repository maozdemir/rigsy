use super::*;

impl Worker {
    /// Link state as reported by a dongle.
    pub(super) fn linked(&mut self, v: bool) {
        let mut s = self.status.write().unwrap();
        if v && s.link == Link::Asleep {
            self.woke = true;
            if self.model.is_headset() {
                s.mic_muted = None;
                s.mic_attached = None;
                s.sidetone = None;
                s.sidetone_volume = None;
                s.auto_off = None;
                s.auto_off_seconds = None;
                s.voice_prompts = None;
                s.surround = None;
                s.device_profile = None;
                s.audio = None;
                s.polar_pattern = None;
                s.monitor_balance = None;
                s.balance_status = None;
                if let Some(plan) = &self.plan {
                    plan.baseline.lock().unwrap().forget_unowned();
                }
            }
        }
        s.link = if v { Link::Ready } else { Link::Asleep };
        s.awaiting_link = false;
    }

    pub(super) fn note(&mut self, r: Reading) {
        if let Reading::Linked(v) = r {
            return self.linked(v);
        }
        let mut s = self.status.write().unwrap();
        match r {
            Reading::Linked(_) => {}
            Reading::Battery(v) => {
                s.battery = Some(v);
                if s.battery_details.is_some_and(|d| v > d.low_threshold) {
                    s.low_battery = false;
                }
            }
            Reading::Colour(v) => s.shell_colour = Some(v.into()),
            Reading::Charging(v) => s.charging = Some(v),
            Reading::MicMuted(v) => s.mic_muted = Some(v),
            Reading::MicAttached(v) => s.mic_attached = Some(v),
            Reading::Sidetone(v) => s.sidetone = Some(v),
            Reading::SidetoneVolume(v) => s.sidetone_volume = Some(v),
            Reading::AutoOff(v) => {
                s.auto_off = Some(v);
                s.auto_off_seconds = Some(u32::from(v) * 60);
            }
            Reading::AutoOffSeconds(v) => {
                s.auto_off = None;
                s.auto_off_seconds = Some(v);
            }
            Reading::UniversalStatus {
                firmware,
                secondary_firmware,
                features,
            } => {
                s.firmware = Some(format!("{firmware:04X}"));
                s.secondary_firmware = secondary_firmware;
                s.feature_bits = Some(features);
            }
            Reading::Audio(block) => {
                s.mic_muted = block.value(AudioField::MicMute).map(|v| v == 1);
                s.sidetone = block.value(AudioField::Sidetone).map(|v| v == 1);
                s.sidetone_volume = block.value(AudioField::SidetoneLevel);
                s.audio = Some(block);
            }
            Reading::AudioValue(field, value) => {
                if let Some(audio) = &mut s.audio {
                    audio.note(field, value);
                }
                if field == AudioField::MicMute {
                    s.mic_muted = Some(value == 1);
                }
            }
            Reading::RefreshAudio => self.refresh_audio = true,
            Reading::Polar(v) => s.polar_pattern = Some(v),
            Reading::MonitorBalance(v) => s.monitor_balance = Some(v),
            Reading::BalanceStatus(v) => s.balance_status = Some(v),
            Reading::LowBattery => s.low_battery = true,
            Reading::DeviceProfile(v) => s.device_profile = Some(v),
            Reading::BatteryDetails {
                charging,
                temperature,
                voltage,
                low_threshold,
            } => {
                s.battery_details = Some(BatteryDetails {
                    charging,
                    temperature,
                    voltage,
                    low_threshold,
                });
            }
            Reading::VoicePrompts(v) => s.voice_prompts = Some(v),
            Reading::Surround(v) => s.surround = Some(v),
        }
    }
}
