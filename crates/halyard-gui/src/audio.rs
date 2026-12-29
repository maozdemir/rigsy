use eframe::egui::{Slider, Ui};
use halyard_core::{
    manager::{Device, Link, Status},
    profile::DeviceConfig,
    protocol::headset::{abilities, Abilities, Setting},
};

use crate::{
    theme::*,
    widgets::{row, segmented, toggle},
};

pub fn show(ui: &mut Ui, c: &mut DeviceConfig, d: &Device, st: &Status) {
    let can = abilities(d.model.protocol);
    ui.add_enabled_ui(st.link == Link::Ready, |ui| {
        // Mute is momentary, so it is not part of the profile.
        if let Some(m) = st.mic_muted {
            row(ui, "Microphone", |ui| {
                if can.mute {
                    let mut live = !m;
                    if segmented(ui, &mut live, &[(true, "Live"), (false, "Muted")]) {
                        d.set_headset(Setting::MicMuted(!live));
                    }
                } else {
                    ui.label(if m { "Muted" } else { "Live" });
                    ui.label(soft("Use the button on the headset to change it."));
                }
                if st.mic_attached == Some(false) {
                    ui.colored_label(WARN, "The microphone is unplugged.");
                }
            });
        }
        let prefs = c.headset.clone().unwrap_or_default();
        let mut new = prefs.clone();
        if can.sidetone {
            row(ui, "Sidetone", |ui| {
                let mut on = new.sidetone.or(st.sidetone).unwrap_or(false);
                if toggle(ui, &mut on, "Hear your own voice").changed() {
                    new.sidetone = Some(on);
                    d.set_headset(Setting::Sidetone(on));
                }
            });
        }
        if can.sidetone_volume {
            row(ui, "Sidetone level", |ui| {
                let mut v = new.sidetone_volume.or(st.sidetone_volume).unwrap_or(0);
                if ui.add(Slider::new(&mut v, 0..=16)).changed() {
                    new.sidetone_volume = Some(v);
                }
            });
        }
        if can.auto_off {
            row(ui, "Turn off after", |ui| {
                let mut v = new.auto_off.or(st.auto_off).unwrap_or(0);
                let options = [(0, "Never"), (10, "10 min"), (20, "20 min"), (30, "30 min"), (60, "1 hour")];
                if segmented(ui, &mut v, &options) {
                    new.auto_off = Some(v);
                }
                ui.label(soft("of silence"));
            });
        }
        if can.voice_prompts {
            row(ui, "Voice prompts", |ui| {
                let mut on = new.voice_prompts.or(st.voice_prompts).unwrap_or(true);
                if toggle(ui, &mut on, "Speak power and battery messages").changed() {
                    new.voice_prompts = Some(on);
                    d.set_headset(Setting::VoicePrompts(on));
                }
            });
        }
        if let Some(s) = st.surround {
            row(ui, "Surround", |ui| ui.label(if s { "On" } else { "Off" }));
        }
        if new != prefs {
            c.headset = Some(new);
        }
    });
    if can == Abilities::default() {
        ui.label(title("Status only"));
        ui.label(soft("This headset reports its battery and microphone state, but has no settings Halyard can change."));
    } else {
        ui.add_space(4.0);
        ui.label(soft("Settings you change here are saved in the profile. Mute is not."));
    }
}
