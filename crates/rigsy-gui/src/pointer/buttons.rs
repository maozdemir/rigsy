use crate::ui::parts::{
    button, device_controls::notice, drop_down, section_heading, setting_row, trailing_row, Row,
    Severity, DROP_DOWN_WIDTH,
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
                let width = 2.0 * DROP_DOWN_WIDTH + ui.spacing().item_spacing.x;
                trailing_row(ui, Row::new(mouse_button.label()), width, |ui| {
                    ui.with_layout(
                        eframe::egui::Layout::right_to_left(eframe::egui::Align::Center)
                            .with_main_wrap(true),
                        |ui| {
                            // The rightmost control selects the assignment. The value is
                            // drawn beside it from the newly selected assignment.
                            binding_kind(ui, mouse_button, binding, macros);
                            binding_value(ui, binding, macros);
                        },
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
    Click(Click),
    Key,
    Media,
    Macro,
    NextDpi,
    Disabled,
}

fn binding_kind(ui: &mut Ui, button: Button, binding: &mut Binding, macros: &[Macro]) {
    use Kind::*;
    let mut kind = match binding {
        Binding::Click(value) => Click(*value),
        Binding::Key(_) => Key,
        Binding::Media(_) => Media,
        Binding::Macro(_) => Macro,
        Binding::NextDpi => NextDpi,
        Binding::Disabled => Disabled,
    };
    let first = macros.iter().find(|m| m.problem().is_none());
    let mut choices = vec![
        (Key, "Keyboard key"),
        (Media, "Media control"),
        (NextDpi, "Next DPI stage"),
    ];
    choices.splice(
        0..0,
        rigsy_core::protocol::dart::Click::ALL.map(|click| (Click(click), click.label())),
    );
    if button.takes_macro() && first.is_some() {
        choices.push((Macro, "Macro"));
    }
    choices.push((Disabled, "Disabled"));
    if drop_down(ui, button.label(), &mut kind, &choices).changed() {
        *binding = match kind {
            Click(click) => Binding::Click(click),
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
        Binding::Click(_) | Binding::NextDpi | Binding::Disabled => {}
    }
}

pub(super) fn key_choice(ui: &mut Ui, name: &str, key: &mut u8) {
    let options: Vec<_> = keys::KEYS
        .iter()
        .map(|(label, usage)| (*usage, *label))
        .collect();
    drop_down(ui, name, key, &options);
}
