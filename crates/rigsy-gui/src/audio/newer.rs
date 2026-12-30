use super::*;
use rigsy_core::protocol::{
    quadcast::{PolarPattern, BALANCE_CENTRE},
    universal::{AudioBlock, AudioField as Field, DeviceKind},
};

pub(super) fn show(ui: &mut Ui, config: &mut DeviceConfig, d: &Device, st: &Status) -> bool {
    match d.model.protocol {
        Protocol::QuadCast2S => {
            let mut prefs = config.headset.clone().unwrap_or_default();
            let old = prefs.clone();
            quadcast(ui, &mut prefs, st, unavailable(st));
            if old != prefs {
                config.headset = Some(prefs);
            }
        }
        Protocol::Universal(model) => {
            if let Some(warning) = st.audio_warning {
                notice(ui, Severity::Warning, warning);
            }
            let reason = unavailable(st).or_else(|| {
                st.audio_write_locked.then_some(
                    st.audio_warning
                        .unwrap_or("The current audio settings cannot be copied safely."),
                )
            });
            universal(ui, config, st, model, reason);
        }
        _ => return false,
    }
    true
}

fn quadcast(ui: &mut Ui, prefs: &mut HeadsetPrefs, st: &Status, reason: Option<&str>) {
    mute(ui, prefs, st, true, "", reason);
    if let Some(mut polar) = prefs.polar_pattern.or(st.polar_pattern) {
        setting_row(
            ui,
            audio_row(
                Row::new("Polar pattern").for_setting(Setting::PolarPattern),
                "Choose where the microphone picks up sound.",
                reason,
            ),
            |ui| {
                if drop_down(ui, "Polar pattern", &mut polar, &PolarPattern::OPTIONS).changed() {
                    prefs.polar_pattern = Some(polar);
                }
            },
        );
    }
    if let Some(balance) = prefs.monitor_balance.or(st.monitor_balance) {
        let relative = i16::from(balance) - i16::from(BALANCE_CENTRE);
        let detail = format!("Balance {relative:+}. Use the microphone dial for other positions.");
        let disabled = reason.or((relative == 0).then_some("Already centred."));
        setting_row(
            ui,
            audio_row(
                Row::new("Monitor balance").for_setting(Setting::MonitorBalance),
                &detail,
                disabled,
            ),
            |ui| {
                if crate::ui::parts::button(ui, "Centre").clicked() {
                    prefs.monitor_balance = Some(BALANCE_CENTRE);
                }
            },
        );
    }
}

fn universal(
    ui: &mut Ui,
    config: &mut DeviceConfig,
    st: &Status,
    model: DeviceKind,
    reason: Option<&str>,
) {
    if let Some(firmware) = &st.firmware {
        reading(ui, "Firmware", Some(firmware));
    }
    let mut prefs = config.headset.clone().unwrap_or_default();
    if model.wireless() {
        auto_off(ui, &mut prefs, st, false, reason);
    }
    mute(
        ui,
        &mut prefs,
        st,
        false,
        "Read-only. The device's level settings cannot be copied safely.",
        reason,
    );
    if let Some(audio) = &st.audio {
        universal_status(ui, audio, model, &mut prefs, reason);
    }
    if prefs != config.headset.clone().unwrap_or_default() {
        config.headset = Some(prefs);
    }
}

fn universal_status(
    ui: &mut Ui,
    audio: &AudioBlock,
    model: DeviceKind,
    prefs: &mut HeadsetPrefs,
    reason: Option<&str>,
) {
    let value = |field| audio.value(field);
    if !model.wireless() {
        polar_reading(ui, value(Field::Polar));
    }
    if model.wireless() {
        on_off(ui, "Mic monitoring", value(Field::Sidetone));
    }
    match model {
        DeviceKind::Alpha2 => {
            reading(ui, "Microphone level", value(Field::MicLevel));
            reading(ui, "Monitoring level", value(Field::SidetoneLevel));
            reading(
                ui,
                "Chat mix",
                value(Field::ChatMix).map(|v| {
                    if (0x7b..=0x85).contains(&v) {
                        i16::from(v) - 128
                    } else {
                        0
                    }
                }),
            );
            playback(ui, audio);
            reading(ui, "Playback equaliser slot", value(Field::PlaybackEq));
        }
        DeviceKind::Flight2 => {}
        DeviceKind::SoloCast2 => filters(ui, audio, prefs, reason),
        DeviceKind::SoloCast2Pro => {
            reading(ui, "Microphone level", value(Field::MicLevel));
            on_off(ui, "Monitoring", value(Field::BalanceOn));
            reading(ui, "Monitor balance", value(Field::Balance));
            playback(ui, audio);
        }
        DeviceKind::FlipCast => {
            reading(
                ui,
                "Monitor balance",
                value(Field::Balance).map(|v| u16::from(v) + 1),
            );
        }
    }
}

fn polar_reading(ui: &mut Ui, value: Option<u8>) {
    let polar = match value {
        Some(1) => Some("Cardioid"),
        Some(2) => Some("Stereo"),
        Some(3) => Some("Bidirectional"),
        Some(4) => Some("Omnidirectional"),
        _ => None,
    };
    reading(ui, "Polar pattern", polar);
}

fn filters(ui: &mut Ui, audio: &AudioBlock, prefs: &mut HeadsetPrefs, reason: Option<&str>) {
    if let Some(current) = audio.value(Field::Filters) {
        let mut value = prefs.filters.unwrap_or(current);
        let disabled = reason.or((!audio.can_set_filters())
            .then_some("Read-only. The other audio settings cannot be copied safely."));
        for (bit, label, detail) in [
            (1, "High-pass filter", "Reduce low-frequency sound."),
            (2, "Low-pass filter", "Reduce high-frequency sound."),
        ] {
            setting_row(
                ui,
                audio_row(
                    Row::new(label).for_setting(Setting::Filters),
                    detail,
                    disabled,
                ),
                |ui| {
                    let mut on = value & bit != 0;
                    if switch(ui, label, &mut on).changed() {
                        value = if on { value | bit } else { value & !bit };
                        prefs.filters = Some(value);
                    }
                },
            );
        }
    }
}

fn playback(ui: &mut Ui, audio: &AudioBlock) {
    reading(
        ui,
        "Playback",
        audio
            .value(Field::PlaybackUnmuted)
            .map(|v| if v == 1 { "Live" } else { "Muted" }),
    );
    reading(ui, "Playback level", audio.value(Field::PlaybackLevel));
}

fn on_off(ui: &mut Ui, label: &str, value: Option<u8>) {
    reading(ui, label, value.map(|v| if v == 1 { "On" } else { "Off" }));
}

fn reading(ui: &mut Ui, label: &str, value: Option<impl std::fmt::Display>) {
    if let Some(value) = value {
        setting(ui, label, "Read-only device value.", |ui| {
            ui.label(value.to_string())
        });
    }
}
