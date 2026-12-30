use eframe::egui::{self, vec2, DragValue, Shape, Slider, Stroke, Ui};
use rigsy_core::{
    manager::{Device, Link, Status},
    profile::{DeviceConfig, HeadsetPrefs},
    protocol::{headset::{abilities, curve_name, Abilities, Setting, BANDS, CURVES, GAIN_MAX, GAIN_STEP}, Protocol},
};

use crate::{
    theme::*,
    widgets::{primary, row, segmented, toggle},
};

pub fn show(ui: &mut Ui, c: &mut DeviceConfig, d: &Device, st: &Status) {
    if d.model.protocol == Protocol::DisplayOnly {
        ui.label(soft("Use the controls on the headset."));
        return;
    }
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
        ui.label(soft("This headset reports its battery and microphone state, but has no settings Rigsy can change."));
    } else {
        ui.add_space(4.0);
        ui.label(soft("Settings you change here are saved in the profile. Mute is not."));
    }
}

pub fn equaliser(ui: &mut Ui, c: &mut DeviceConfig) {
    let Some(mut curve) = c.headset.as_ref().and_then(|h| h.equalizer) else {
        ui.label(title("The headset is using its own curve"));
        ui.label(soft(
            "Headsets don't say how their equaliser is set, so Rigsy can't show it. \
             Setting it here starts from flat and replaces all ten bands.",
        ));
        ui.add_space(4.0);
        if primary(ui, "Set the equaliser").clicked() {
            c.headset.get_or_insert_with(Default::default).equalizer = Some(CURVES[0].1);
        }
        return;
    };
    let mut release = false;
    ui.horizontal(|ui| {
        row(ui, "Curve", |ui| {
            egui::ComboBox::from_id_salt("curve").width(170.0).selected_text(curve_name(&curve)).show_ui(ui, |ui| {
                for (name, preset) in CURVES {
                    ui.selectable_value(&mut curve, preset, name);
                }
            });
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            release = ui
                .button("Leave to headset")
                .on_hover_text("Stop setting the equaliser in this profile. The headset keeps the last curve.")
                .clicked();
        });
    });
    ui.add_space(6.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.spacing_mut().slider_width = 150.0;
        let zero = ui.painter().add(Shape::Noop);
        let mut span: Option<egui::Rect> = None;
        for (gain, band) in curve.iter_mut().zip(BANDS) {
            ui.push_id(band, |ui| {
                ui.allocate_ui_with_layout(vec2(74.0, 220.0), egui::Layout::top_down(egui::Align::Center), |ui| {
                    let name = ui.label(band);
                    let slider = Slider::new(gain, -GAIN_MAX..=GAIN_MAX)
                        .step_by(f64::from(GAIN_STEP))
                        .vertical()
                        .trailing_fill(false)
                        .show_value(false);
                    // Placed by hand: a slider doesn't follow a centred layout.
                    let (_, cell) = ui.allocate_space(vec2(74.0, 154.0));
                    let track = egui::Rect::from_center_size(cell.center(), vec2(ui.spacing().interact_size.y, 150.0));
                    let r = ui.put(track, slider).labelled_by(name.id);
                    span = Some(span.map_or(r.rect, |s| s.union(r.rect)));
                    let field = DragValue::new(gain)
                        .range(-GAIN_MAX..=GAIN_MAX)
                        .speed(0.1)
                        .fixed_decimals(1)
                        .custom_formatter(|v, _| if v == 0.0 { "0.0".into() } else { format!("{v:+.1}") });
                    if ui.add_sized([58.0, 28.0], field).labelled_by(name.id).changed() {
                        *gain = (*gain / GAIN_STEP).round() * GAIN_STEP;
                    }
                });
            });
        }
        // Where the headset leaves the sound as it is.
        if let Some(s) = span {
            let line = Shape::hline(s.expand(18.0).x_range(), s.center().y, Stroke::new(1.0, LINE));
            ui.painter().set(zero, line);
        }
    });
    ui.label(soft("Gains in decibels. Large boosts can distort at high volume; lowering the other bands is safer."));
    let prefs = c.headset.get_or_insert_with(Default::default);
    prefs.equalizer = (!release).then_some(curve);
    if *prefs == HeadsetPrefs::default() {
        c.headset = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let d = devices.iter().find(|d| abilities(d.model.protocol).sidetone).unwrap();
        let before = d.status().sidetone;
        // Leave out the mute buttons, so the first control is the sidetone switch.
        let st = Status { mic_muted: None, ..d.status() };
        let mut config = DeviceConfig::default();
        let ctx = egui::Context::default();
        for key in [None, Some(Key::Tab), Some(Key::Space), None] {
            let events = key.into_iter().flat_map(|key| {
                [true, false].map(|pressed| Event::Key {
                    key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE,
                })
            });
            let input = RawInput { events: events.collect(), focused: true, ..Default::default() };
            ctx.run_ui(input, |ui| show(ui, &mut config, d, &st)).drop_without_applying_deltas();
        }
        let wanted = Some(!before.unwrap_or(false));
        assert_eq!(config.headset.unwrap().sidetone, wanted);
        sleep(Duration::from_millis(300));
        assert_eq!(d.status().sidetone, before);
    }
}
