use crate::ui::parts::{
    button,
    device_controls::{disclosure, notice, setting},
    drop_down, section_heading, setting_row, Row, Severity,
};
use eframe::egui::Ui;
use rigsy_core::{
    keys,
    profile::DeviceConfig,
    protocol::dart::{Binding, Button, Buttons, Click, Macro, Media},
};

/// Returns the button to point out on the drawing.
pub fn buttons(ui: &mut Ui, c: &mut DeviceConfig, macros: &[Macro]) -> Option<Button> {
    section_heading(ui, "Buttons");
    let mut bindings = c.buttons.clone().unwrap_or_default();
    let mut lit = None;
    for mouse_button in Button::ALL {
        let r = ui
            .push_id(mouse_button.label(), |ui| {
                let binding = bindings.get_mut(mouse_button);
                setting(
                    ui,
                    mouse_button.label(),
                    "Choose what this mouse button does.",
                    |ui| {
                        binding_kind(ui, mouse_button, binding, macros);
                    },
                );
                disclosure(ui, "Assignment details", |ui| {
                    setting(
                        ui,
                        "Action",
                        "Choose the action sent by this button.",
                        |ui| binding_value(ui, binding, macros),
                    );
                });
            })
            .response;
        if ui.rect_contains_pointer(r.rect) {
            lit = Some(mouse_button);
        }
    }
    reset(ui, &mut bindings);
    if !bindings.has_left_click() {
        notice(
            ui,
            Severity::Error,
            "Not applied. Keep Left click on at least one button.",
        );
    }
    if c.buttons.is_some() || bindings != Buttons::default() {
        c.buttons = Some(bindings);
    }
    lit
}

fn reset(ui: &mut Ui, bindings: &mut Buttons) {
    let disabled_reason =
        (*bindings == Buttons::default()).then_some("Using the default assignments.");
    if setting_row(
        ui,
        Row {
            description: Some("Restore every button to its default action."),
            disabled_reason,
            ..Row::new("Reset buttons")
        },
        |ui| button(ui, "Reset all").clicked(),
    ) {
        *bindings = Buttons::default();
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Click,
    Key,
    Media,
    Macro,
    NextDpi,
    Disabled,
}

fn binding_kind(ui: &mut Ui, button: Button, binding: &mut Binding, macros: &[Macro]) {
    use Kind::*;
    let mut kind = match binding {
        Binding::Click(_) => Click,
        Binding::Key(_) => Key,
        Binding::Media(_) => Media,
        Binding::Macro(_) => Macro,
        Binding::NextDpi => NextDpi,
        Binding::Disabled => Disabled,
    };
    let first = macros.iter().find(|m| m.problem().is_none());
    let mut choices = vec![
        (Click, "Mouse click"),
        (Key, "Keyboard key"),
        (Media, "Media control"),
        (NextDpi, "Next DPI stage"),
    ];
    if button.takes_macro() && first.is_some() {
        choices.push((Macro, "Macro"));
    }
    choices.push((Disabled, "Disabled"));
    if drop_down(ui, button.label(), &mut kind, &choices).changed() {
        *binding = match kind {
            Click => match button.default_binding() {
                click @ Binding::Click(_) => click,
                _ => Binding::Click(rigsy_core::protocol::dart::Click::Middle),
            },
            Key => Binding::Key(0x3a),
            Media => Binding::Media(rigsy_core::protocol::dart::Media::PlayPause),
            Macro => Binding::Macro(
                first
                    .expect("macro option requires a valid macro")
                    .name
                    .clone(),
            ),
            NextDpi => Binding::NextDpi,
            Disabled => Binding::Disabled,
        };
    }
}

fn binding_value(ui: &mut Ui, binding: &mut Binding, macros: &[Macro]) {
    match binding {
        Binding::Click(click) => {
            drop_down(
                ui,
                "Mouse click",
                click,
                &Click::ALL.map(|value| (value, value.label())),
            );
        }
        Binding::Media(media) => {
            drop_down(
                ui,
                "Media control",
                media,
                &Media::ALL.map(|value| (value, value.label())),
            );
        }
        Binding::Key(key) => key_choice(ui, "Keyboard key", key),
        Binding::Macro(name) => {
            let valid: Vec<_> = macros.iter().filter(|m| m.problem().is_none()).collect();
            let mut selected = valid.iter().position(|m| m.name == *name);
            let mut choices: Vec<_> = valid
                .iter()
                .enumerate()
                .map(|(i, m)| (Some(i), m.name.as_str()))
                .collect();
            if selected.is_none() {
                choices.push((None, name));
            }
            if drop_down(ui, "Macro assignment", &mut selected, &choices).changed() {
                if let Some(i) = selected {
                    name.clone_from(&valid[i].name);
                }
            }
        }
        Binding::NextDpi => {
            ui.label("Next DPI stage");
        }
        Binding::Disabled => {
            ui.label("Disabled");
        }
    }
}

pub(super) fn key_choice(ui: &mut Ui, name: &str, key: &mut u8) {
    let options: Vec<_> = keys::KEYS
        .iter()
        .map(|(label, usage)| (*usage, *label))
        .collect();
    drop_down(ui, name, key, &options);
}
