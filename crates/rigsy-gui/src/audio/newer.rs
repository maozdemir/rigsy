use super::*;
use rigsy_core::protocol::{
    quadcast::{PolarPattern, BALANCE_CENTRE},
    universal::{AudioBlock, AudioField as Field, DeviceKind},
};

pub(super) fn show(ui: &mut Ui, config: &mut DeviceConfig, d: &Device, st: &Status) -> bool {
    match d.model.protocol {
        Protocol::QuadCast2S => {
            ui.add_enabled_ui(st.link == Link::Ready, |ui| quadcast(ui, d, st));
        }
        Protocol::Universal(model) => {
            if let Some(warning) = st.audio_warning {
                ui.colored_label(WARN, warning);
            }
            ui.add_enabled_ui(st.link == Link::Ready && !st.audio_write_locked, |ui| {
                universal(ui, config, d, st, model);
            });
        }
        _ => return false,
    }
    true
}

fn quadcast(ui: &mut Ui, d: &Device, st: &Status) {
    mute(ui, d, st, true, "");
    if let Some(mut polar) = st.polar_pattern {
        row(ui, "Polar pattern", |ui| {
            if segmented(ui, &mut polar, &PolarPattern::OPTIONS) {
                d.set_headset(Setting::Polar(polar));
            }
        });
    }
    if let Some(balance) = st.monitor_balance {
        row(ui, "Monitor balance", |ui| {
            let relative = i16::from(balance) - i16::from(BALANCE_CENTRE);
            ui.label(if relative == 0 { "Centred".into() } else { format!("{relative:+}") });
            if ui.add_enabled(relative != 0, egui::Button::new("Centre")).clicked() {
                d.set_headset(Setting::MonitorBalance(BALANCE_CENTRE));
            }
            ui.label(soft("Use the microphone dial for other positions."));
        });
    }
}

fn universal(ui: &mut Ui, config: &mut DeviceConfig, d: &Device, st: &Status, model: DeviceKind) {
    if let Some(firmware) = &st.firmware {
        row(ui, "Firmware", |ui| ui.label(firmware));
    }
    let mut prefs = config.headset.clone().unwrap_or_default();
    if model.wireless() {
        auto_off(ui, &mut prefs, st, false);
    }
    mute(ui, d, st, false, "Read-only. The device's level settings cannot be copied safely.");
    if let Some(audio) = &st.audio {
        let value = |field| audio.value(field);
        if !model.wireless() {
            let polar = match value(Field::Polar) {
                Some(1) => Some("Cardioid"),
                Some(2) => Some("Stereo"),
                Some(3) => Some("Bidirectional"),
                Some(4) => Some("Omnidirectional"),
                _ => None,
            };
            reading(ui, "Polar pattern", polar);
        }
        if model.wireless() {
            on_off(ui, "Sidetone", value(Field::Sidetone));
        }
        match model {
            DeviceKind::Alpha2 => {
                reading(ui, "Microphone level", value(Field::MicLevel));
                reading(ui, "Sidetone level", value(Field::SidetoneLevel));
                reading(ui, "Chat mix", value(Field::ChatMix).map(|v| if (0x7b..=0x85).contains(&v) { i16::from(v) - 128 } else { 0 }));
                playback(ui, audio);
                reading(ui, "Playback equaliser slot", value(Field::PlaybackEq));
            }
            DeviceKind::Flight2 => {}
            DeviceKind::SoloCast2 => filters(ui, audio, &mut prefs),
            DeviceKind::SoloCast2Pro => {
                reading(ui, "Microphone level", value(Field::MicLevel));
                on_off(ui, "Monitoring", value(Field::BalanceOn));
                reading(ui, "Monitor balance", value(Field::Balance));
                playback(ui, audio);
            }
            DeviceKind::FlipCast => {
                reading(ui, "Monitor balance", value(Field::Balance).map(|v| u16::from(v) + 1));
            }
        }
    }
    if prefs != config.headset.clone().unwrap_or_default() {
        config.headset = Some(prefs);
    }
}

fn filters(ui: &mut Ui, audio: &AudioBlock, prefs: &mut HeadsetPrefs) {
    if let Some(current) = audio.value(Field::Filters) {
        let mut value = prefs.filters.unwrap_or(current);
        for (bit, label) in [(1, "High-pass filter"), (2, "Low-pass filter")] {
            row(ui, label, |ui| {
                if audio.can_set_filters() {
                    let mut on = value & bit != 0;
                    if toggle(ui, &mut on, "On").changed() {
                        value = if on { value | bit } else { value & !bit };
                        prefs.filters = Some(value);
                    }
                } else {
                    ui.label(if current & bit != 0 { "On" } else { "Off" });
                    ui.label(soft("Read-only. The other audio settings cannot be copied safely."));
                }
            });
        }
    }
}

fn playback(ui: &mut Ui, audio: &AudioBlock) {
    reading(ui, "Playback", audio.value(Field::PlaybackUnmuted).map(|v| if v == 1 { "Live" } else { "Muted" }));
    reading(ui, "Playback level", audio.value(Field::PlaybackLevel));
}

fn on_off(ui: &mut Ui, label: &str, value: Option<u8>) {
    reading(ui, label, value.map(|v| if v == 1 { "On" } else { "Off" }));
}

fn reading(ui: &mut Ui, label: &str, value: Option<impl std::fmt::Display>) {
    if let Some(value) = value {
        row(ui, label, |ui| {
            ui.label(value.to_string());
            ui.label(soft("Read-only"));
        });
    }
}
