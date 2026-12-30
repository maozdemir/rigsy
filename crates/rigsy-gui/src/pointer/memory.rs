use eframe::egui::Ui;
use rigsy_core::{
    manager::{Device, Status},
    profile::DeviceConfig,
    protocol::dart::OnboardEffect,
};

use crate::ui::parts::{
    device_controls::{colour_well, notice, number, setting},
    drop_down, main_button, section_heading, Severity,
};

pub fn onboard(ui: &mut Ui, c: &mut DeviceConfig, d: &Device, st: &Status, saved: bool) -> bool {
    section_heading(ui, "Mouse memory");
    stored_lighting(ui, c);
    let description = save_description(c);
    notice(ui, Severity::Warning, "Saving replaces the mouse's stored settings. They stay with the mouse when Rigsy is closed or on another computer.");
    let save = setting(ui, "Save to mouse memory", &description, |ui| {
        main_button(ui, "Save to mouse").clicked()
    });
    if save {
        d.save_onboard();
    }
    if saved {
        notice(ui, Severity::Info, "Saved to the mouse.");
    }
    if let Some(version) = &st.firmware {
        setting(ui, "Firmware", "Version reported by the mouse.", |ui| {
            ui.label(version)
        });
    }
    save
}

fn stored_lighting(ui: &mut Ui, c: &mut DeviceConfig) {
    let mut light = c.onboard.unwrap_or_default();
    let before = light;
    setting(
        ui,
        "Light effect",
        "Choose the effect stored on the mouse.",
        |ui| {
            let choices = OnboardEffect::ALL.map(|effect| (effect, effect.label()));
            drop_down(ui, "Stored light effect", &mut light.effect, &choices);
        },
    );
    if light.effect != OnboardEffect::Cycle {
        setting(ui, "Colour", "Choose the stored light colour.", |ui| {
            colour_well(ui, &mut light.color, "Stored light colour")
        });
    }
    stored_percent(
        ui,
        "Brightness",
        "Set how bright the stored effect is.",
        &mut light.brightness,
    );
    if light.effect != OnboardEffect::Static {
        stored_percent(
            ui,
            "Speed",
            "Set how fast the stored effect changes.",
            &mut light.speed,
        );
    }
    if light != before {
        c.onboard = Some(light);
    }
}

fn stored_percent(ui: &mut Ui, name: &str, text: &str, value: &mut u8) {
    if let Some(next) = setting(ui, name, text, |ui| {
        number(ui, name, f32::from(*value), 0.0..=100.0, 1.0, "%")
    }) {
        *value = next as u8;
    }
}

fn save_description(c: &DeviceConfig) -> String {
    let mut parts = vec!["the light effect above"];
    if c.pointer.is_some() {
        parts.push("this profile's DPI and polling rate");
    }
    if c.buttons.is_some() {
        parts.push("this profile's buttons and macros");
    }
    let last = parts.pop().expect("the light effect is always saved");
    if parts.is_empty() {
        format!("Save {last}.")
    } else {
        format!("Save {} and {last}.", parts.join(", "))
    }
}
