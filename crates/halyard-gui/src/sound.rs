use eframe::egui::{ComboBox, Slider, Ui};
use halyard_core::{
    engine::{State, Status, DEVICE},
    manager::Device,
    profile::{DeviceConfig, MicCleanup, Room, SoundPrefs},
};

use crate::{
    theme::*,
    widgets::{row, toggle},
};

pub fn supports(device: &Device) -> bool {
    device.id == DEVICE && (cfg!(windows) || device.simulated)
}

pub fn show(ui: &mut Ui, config: &mut DeviceConfig, device: &Device, status: &Status) {
    if !supports(device) {
        return;
    }

    ui.separator();
    ui.label(title("Sound engine"));
    match &status.state {
        State::InUse => {
            ui.colored_label(WARN, "Close NGENUITY to use the sound engine.");
        }
        State::Failed(why) => {
            ui.colored_label(BAD, why.as_ref());
        }
        state => {
            ui.label(soft(state.to_string()));
        }
    }

    for warning in &status.rejected_settings {
        ui.colored_label(WARN, warning.as_ref());
    }
    if status.mic_waiting {
        ui.colored_label(WARN, "Mic clean-up is waiting for the headset microphone.");
    }

    let old = config.sound.clone().unwrap_or_default();
    let mut prefs = old.clone();
    let enabled = !matches!(status.state, State::Unavailable(_));
    ui.add_enabled_ui(enabled, |ui| controls(ui, &mut prefs));
    if enabled && prefs.active() {
        ui.label(soft(
            "Windows switches its default output to NGENUITY - 8 Channel Spatial while the engine runs. \
             Halyard switches it back afterwards. Set apps with their own output choice to use it too.",
        ));
    }
    if enabled && prefs.surround == Some(true) && status.spatial_output == Some(false) {
        ui.colored_label(
            WARN,
            "Windows does not show an active NGENUITY spatial output.",
        );
    }
    if enabled && prefs.mic_active() {
        ui.label(soft(
            "With mic clean-up on, Windows switches its default microphone to NGENUITY - Microphone while the engine runs. \
             Halyard switches it back afterwards. Select it in apps with their own microphone choice.",
        ));
    }
    #[cfg(windows)]
    if enabled && !device.simulated && (prefs.surround == Some(true) || prefs.mic_active()) {
        settings_button(ui);
    }
    if prefs != old {
        config.sound = (prefs != SoundPrefs::default()).then_some(prefs);
    }
}

fn controls(ui: &mut Ui, prefs: &mut SoundPrefs) {
    let SoundPrefs {
        surround: Some(surround),
        room: Some(room),
        distance: Some(distance),
        width: Some(width),
        eq: Some(eq),
        bass: Some(bass),
        mic_cleanup: Some(mic),
    } = prefs.effective()
    else {
        return;
    };

    row(ui, "Surround", |ui| {
        let mut enabled = surround;
        if toggle(ui, &mut enabled, "Spatial sound for games and chat").changed() {
            prefs.surround = Some(enabled);
        }
    });
    row(ui, "Room", |ui| {
        choice(
            ui,
            "sound-room",
            &mut prefs.room,
            room,
            &Room::ALL,
            Room::label,
        );
    });
    row(ui, "Distance", |ui| {
        slider(ui, &mut prefs.distance, distance, 0.1..=1.0, "");
    });
    let (mut front, mut rear) = (width.0, width.1);
    row(ui, "Front width", |ui| {
        slider_value(ui, &mut front, 0.0..=1.0, "")
    });
    row(ui, "Rear width", |ui| {
        slider_value(ui, &mut rear, 0.0..=1.0, "")
    });
    if (front, rear) != width {
        prefs.width = Some((front, rear));
    }
    row(ui, "Bass", |ui| {
        slider(ui, &mut prefs.bass, bass, -6.0..=6.0, " dB")
    });
    ui.collapsing("Sound engine equaliser", |ui| {
        let mut gains = eq;
        for (band, gain) in gains.iter_mut().enumerate() {
            row(ui, &format!("Band {}", band + 1), |ui| {
                ui.add(Slider::new(gain, -8.0..=8.0).step_by(0.1).suffix(" dB"));
            });
        }
        if gains != eq {
            prefs.eq = Some(gains);
        }
    });
    row(ui, "Mic clean-up", |ui| {
        choice(
            ui,
            "sound-mic",
            &mut prefs.mic_cleanup,
            mic,
            &MicCleanup::ALL,
            MicCleanup::label,
        );
    });
    if ui.button("Reset").clicked() {
        *prefs = SoundPrefs::default();
    }
}

fn slider(
    ui: &mut Ui,
    pref: &mut Option<f32>,
    mut value: f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
) {
    if slider_value(ui, &mut value, range, suffix) {
        *pref = Some(value);
    }
}

fn slider_value(
    ui: &mut Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
) -> bool {
    ui.add(Slider::new(value, range).step_by(0.01).suffix(suffix))
        .changed()
}

fn choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: &str,
    pref: &mut Option<T>,
    value: T,
    values: &[T],
    label: impl Fn(T) -> &'static str,
) {
    ComboBox::from_id_salt(id)
        .selected_text(label(value))
        .show_ui(ui, |ui| {
            for &item in values {
                if ui.selectable_label(item == value, label(item)).clicked() && item != value {
                    *pref = Some(item);
                }
            }
        });
}

#[cfg(windows)]
fn settings_button(ui: &mut Ui) {
    use std::{path::PathBuf, process::Command};

    let id = ui.scope_id().with("sound-settings-error");
    if ui.button("Open Windows sound settings").clicked() {
        let opened = std::env::var_os("WINDIR").is_some_and(|dir| {
            Command::new(PathBuf::from(dir).join("explorer.exe"))
                .arg("ms-settings:sound")
                .spawn()
                .is_ok()
        });
        ui.data_mut(|d| d.insert_temp(id, !opened));
    }
    if ui.data(|d| d.get_temp(id).unwrap_or(false)) {
        ui.colored_label(BAD, "Can't open Windows sound settings.");
    }
}
