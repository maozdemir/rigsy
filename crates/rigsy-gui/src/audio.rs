mod equaliser;
mod newer;

use eframe::egui::Ui;
use rigsy_core::{
    apps::Setting,
    manager::{Device, Link, Status},
    profile::{DeviceConfig, HeadsetPrefs},
    protocol::{
        headset::{abilities, Abilities},
        Protocol,
    },
};

use crate::ui::parts::{
    device_controls::{notice, number, setting},
    drop_down, section_heading, setting_row, switch, Row, Severity,
};

pub use equaliser::equaliser;

pub fn show(ui: &mut Ui, c: &mut DeviceConfig, d: &Device, st: &Status) {
    section_heading(
        ui,
        if d.model.is_headset() {
            "Audio"
        } else {
            "Microphone"
        },
    );
    if newer::show(ui, c, d, st) {
        return;
    }
    let can = abilities(d.model.protocol);
    let reason = unavailable(st);
    let prefs = c.headset.clone().unwrap_or_default();
    let mut new = prefs.clone();
    mute(
        ui,
        &mut new,
        st,
        can.mute,
        "Use the button on the headset.",
        reason,
    );
    monitoring(ui, &mut new, st, can, reason);
    if can.auto_off {
        auto_off(
            ui,
            &mut new,
            st,
            d.model.protocol != Protocol::Stinger3,
            reason,
        );
    }
    voice_and_surround(ui, &mut new, st, can.voice_prompts, reason);
    if new != prefs {
        c.headset = Some(new);
    }
    if can == Abilities::default() {
        ui.weak("This headset reports battery and microphone state. Its settings are read-only.");
    }
}

fn voice_and_surround(
    ui: &mut Ui,
    new: &mut HeadsetPrefs,
    st: &Status,
    voice_prompts: bool,
    reason: Option<&str>,
) {
    if voice_prompts {
        setting_row(
            ui,
            audio_row(
                Row::new("Voice prompts").for_setting(Setting::VoicePrompts),
                "Speak power and battery messages.",
                reason,
            ),
            |ui| {
                let mut on = new.voice_prompts.or(st.voice_prompts).unwrap_or(true);
                if switch(ui, "Voice prompts", &mut on).changed() {
                    new.voice_prompts = Some(on);
                }
            },
        );
    }
    if let Some(on) = st.surround {
        setting(ui, "Surround", "", |ui| {
            ui.label(if on { "On" } else { "Off" })
        });
    }
}

fn monitoring(
    ui: &mut Ui,
    prefs: &mut HeadsetPrefs,
    st: &Status,
    can: Abilities,
    reason: Option<&str>,
) {
    if can.sidetone {
        setting_row(
            ui,
            audio_row(
                Row::new("Mic monitoring").for_setting(Setting::Sidetone),
                "Hear your own voice in the headset.",
                reason,
            ),
            |ui| {
                let mut on = prefs.sidetone.or(st.sidetone).unwrap_or(false);
                if switch(ui, "Mic monitoring", &mut on).changed() {
                    prefs.sidetone = Some(on);
                }
            },
        );
    }
    if can.sidetone_volume {
        let old = prefs.sidetone_volume.or(st.sidetone_volume).unwrap_or(0);
        if let Some(level) = setting_row(
            ui,
            audio_row(
                Row::new("Monitoring level").for_setting(Setting::SidetoneVolume),
                "",
                reason,
            ),
            |ui| number(ui, "Monitoring level", f32::from(old), 0.0..=16.0, 1.0, ""),
        ) {
            prefs.sidetone_volume = Some(level as u8);
        }
    }
}

fn mute(
    ui: &mut Ui,
    prefs: &mut HeadsetPrefs,
    st: &Status,
    writable: bool,
    read_only: &str,
    reason: Option<&str>,
) {
    if let Some(mut muted) = prefs.mic_muted.or(st.mic_muted) {
        let state = if muted { "Muted" } else { "Live" };
        let disabled = reason.or((!writable).then_some(read_only));
        setting_row(
            ui,
            audio_row(
                Row::new("Microphone").for_setting(Setting::MicMute),
                "",
                disabled,
            ),
            |ui| {
                if writable {
                    if drop_down(
                        ui,
                        "Microphone",
                        &mut muted,
                        &[(false, "Live"), (true, "Muted")],
                    )
                    .changed()
                    {
                        prefs.mic_muted = Some(muted);
                    }
                } else {
                    ui.label(state);
                }
            },
        );
        if st.mic_attached == Some(false) {
            notice(ui, Severity::Warning, "The microphone is unplugged.");
        }
    }
}

fn auto_off(
    ui: &mut Ui,
    prefs: &mut HeadsetPrefs,
    st: &Status,
    one_hour: bool,
    reason: Option<&str>,
) {
    let mut value = prefs.auto_off.or(st.auto_off);
    let unknown = st
        .auto_off_seconds
        .filter(|_| value.is_none())
        .map(|s| format!("Current setting is {s} seconds."));
    let description = unknown.as_deref().unwrap_or("");
    setting_row(
        ui,
        audio_row(
            Row::new("Auto off").for_setting(Setting::AutoOff),
            description,
            reason,
        ),
        |ui| {
            let options = [
                (Some(0), "Never"),
                (Some(10), "10 min"),
                (Some(20), "20 min"),
                (Some(30), "30 min"),
                (Some(60), "1 hour"),
            ];
            if drop_down(
                ui,
                "Auto off",
                &mut value,
                &options[..if one_hour { 5 } else { 4 }],
            )
            .changed()
            {
                prefs.auto_off = value;
            }
        },
    );
}

fn unavailable(st: &Status) -> Option<&str> {
    match &st.link {
        Link::Ready => None,
        Link::Blocked(why) | Link::Failed(why) => Some(why),
        _ => Some("Wake the device to change its settings."),
    }
}

fn audio_row<'a>(row: Row<'a>, text: &'a str, reason: Option<&'a str>) -> Row<'a> {
    Row {
        description: (!text.is_empty()).then_some(text),
        disabled_reason: reason,
        ..row
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;
    use egui::{Event, Key, Modifiers, RawInput};
    use rigsy_core::manager::{Manager, Source};
    use std::{thread::sleep, time::Duration};

    /// The profile sends the setting. Sending it here too makes the headset
    /// announce it twice.
    #[test]
    fn a_toggle_changes_the_profile_without_also_sending_it() {
        let manager = Manager::start(Source::Demo);
        manager.settle();
        let devices = manager.devices();
        let d = devices
            .iter()
            .find(|d| abilities(d.model.protocol).sidetone)
            .unwrap();
        let before = d.status().sidetone;
        // Leave out the mute buttons, so the first control is the sidetone switch.
        let st = Status {
            mic_muted: None,
            ..d.status()
        };
        let mut config = DeviceConfig::default();
        let ctx = egui::Context::default();
        for key in [None, Some(Key::Tab), Some(Key::Space), None] {
            let events = key.into_iter().flat_map(|key| {
                [true, false].map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
            });
            let input = RawInput {
                events: events.collect(),
                focused: true,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| show(ui, &mut config, d, &st))
                .drop_without_applying_deltas();
        }
        let wanted = Some(!before.unwrap_or(false));
        assert_eq!(config.headset.unwrap().sidetone, wanted);
        sleep(Duration::from_millis(300));
        assert_eq!(d.status().sidetone, before);
    }
}
