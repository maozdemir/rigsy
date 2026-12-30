mod steps;

use eframe::egui::{self, Ui};
use rigsy_core::{
    keys,
    protocol::dart::{Click, Macro, Repeat, Step, MAX_EVENTS},
};

use crate::ui::{
    icons::Icon,
    parts::{
        button, dangerous_button,
        device_controls::{notice, setting, text_field},
        drop_down, icon_button, main_button, section_heading, Severity,
    },
};

#[derive(Default)]
pub struct MacroUi {
    index: usize,
    recording: bool,
    rename: Option<String>,
    /// Key presses taken from the window, waiting to become steps.
    captured: Vec<Step>,
    pasted: bool,
    /// Set whenever the editor is drawn, so recording ends once it isn't.
    shown: bool,
}

impl MacroUi {
    /// Takes key presses out of the window's input before the interface sees
    /// them, so Tab, Enter and Ctrl+Z are recorded rather than acted on.
    pub fn capture(&mut self, input: &mut egui::RawInput) {
        if !std::mem::take(&mut self.shown) {
            self.recording = false;
        }
        if !self.recording {
            return;
        }
        let mut take = |modifiers: u8, key: egui::Key| {
            if let Some(usage) = usage_of(key) {
                self.captured.push(Step::Keys {
                    modifiers,
                    keys: vec![usage],
                    hold_ms: 30,
                    wait_ms: 30,
                });
            }
        };
        let pasted = &mut self.pasted;
        input
            .events
            .retain(|event| record_event(event, &mut take, pasted));
    }
}

fn record_event(e: &egui::Event, take: &mut impl FnMut(u8, egui::Key), pasted: &mut bool) -> bool {
    const CTRL: u8 = 0x01;
    match e {
        // The toolkit reports these three combinations by meaning.
        egui::Event::Copy => take(CTRL, egui::Key::C),
        egui::Event::Cut => take(CTRL, egui::Key::X),
        egui::Event::Paste(_) => {
            *pasted = true;
            take(CTRL, egui::Key::V);
        }
        // With nothing to paste, only the key's release arrives.
        egui::Event::Key {
            key: egui::Key::V,
            pressed: false,
            modifiers,
            ..
        } => {
            if !std::mem::take(pasted) && modifiers.command_only() {
                take(CTRL, egui::Key::V);
            }
        }
        egui::Event::Key {
            key,
            physical_key,
            pressed: true,
            repeat: false,
            modifiers,
            ..
        } => {
            let held = u8::from(modifiers.ctrl)
                | u8::from(modifiers.shift) << 1
                | u8::from(modifiers.alt) << 2
                | u8::from(modifiers.mac_cmd) << 3;
            // The mouse sends key positions, not characters.
            take(held, physical_key.unwrap_or(*key));
        }
        egui::Event::Key { .. } | egui::Event::Text(_) => {}
        _ => return true,
    }
    false
}

/// Renaming or deleting a macro must follow through to buttons in every device.
pub enum MacroEdit {
    Renamed(String, String),
    Deleted(String),
}

pub fn macros(ui: &mut Ui, s: &mut MacroUi, list: &mut Vec<Macro>) -> Option<MacroEdit> {
    if !select_macro(ui, s, list) {
        return None;
    }
    let taken: Vec<_> = list.iter().map(|m| m.name.clone()).collect();
    let m = &mut list[s.index];
    let edit = rename(ui, s, m, &taken);
    setting(ui, "Repeat", "Choose how long the macro plays.", |ui| {
        drop_down(
            ui,
            "Repeat",
            &mut m.repeat,
            &[
                (Repeat::Once, "Once"),
                (Repeat::WhileHeld, "While held"),
                (Repeat::Toggle, "Until pressed again"),
            ],
        );
    });
    recorder(ui, s, m);
    steps::show(ui, m, s.recording);
    summary(ui, m);
    if setting(
        ui,
        "Delete macro",
        "Remove the macro and clear any button assignments that use it.",
        |ui| dangerous_button(ui, "Delete macro").clicked(),
    ) {
        let removed = list.remove(s.index).name;
        let removed = match edit {
            Some(MacroEdit::Renamed(old, _)) => old,
            _ => removed,
        };
        *s = MacroUi {
            index: s.index.saturating_sub(1),
            ..Default::default()
        };
        return Some(MacroEdit::Deleted(removed));
    }
    edit
}

fn select_macro(ui: &mut Ui, s: &mut MacroUi, list: &mut Vec<Macro>) -> bool {
    section_heading(ui, "Macros");
    if setting(
        ui,
        "New macro",
        "Record a series of keys and clicks for a mouse button.",
        |ui| icon_button(ui, Icon::Plus, "New macro").clicked(),
    ) {
        let name = (1..)
            .map(|n| format!("Macro {n}"))
            .find(|n| !list.iter().any(|m| m.name == *n))
            .expect("unbounded range");
        list.push(Macro {
            name,
            repeat: Repeat::Once,
            steps: Vec::new(),
        });
        *s = MacroUi {
            index: list.len() - 1,
            ..Default::default()
        };
    }
    if list.is_empty() {
        ui.weak("Add a macro, then assign it in Buttons.");
        return false;
    }
    s.index = s.index.min(list.len() - 1);
    let mut selected = s.index;
    setting(ui, "Macro", "Choose which macro to edit.", |ui| {
        let options: Vec<_> = list
            .iter()
            .enumerate()
            .map(|(i, m)| (i, m.name.as_str()))
            .collect();
        drop_down(ui, "Macro", &mut selected, &options);
    });
    if selected != s.index {
        *s = MacroUi {
            index: selected,
            ..Default::default()
        };
    }
    true
}

fn rename(ui: &mut Ui, s: &mut MacroUi, m: &mut Macro, taken: &[String]) -> Option<MacroEdit> {
    let mut text = s.rename.clone().unwrap_or_else(|| m.name.clone());
    let response = setting(ui, "Name", "Choose a unique name for this macro.", |ui| {
        text_field(ui, "Macro name", &mut text, 180.0)
    });
    if response.changed() {
        s.rename = Some(text);
    }
    if !response.lost_focus() {
        return None;
    }
    let new = s.rename.take()?.trim().to_owned();
    if new.is_empty() || taken.contains(&new) {
        return None;
    }
    let old = std::mem::replace(&mut m.name, new.clone());
    Some(MacroEdit::Renamed(old, new))
}

fn recorder(ui: &mut Ui, s: &mut MacroUi, m: &mut Macro) {
    let text = if s.recording {
        "Type now. Each key press becomes a step."
    } else {
        "Add steps by typing in this window."
    };
    let response = setting(ui, "Recorder", text, |ui| {
        if s.recording {
            main_button(ui, "Stop recording")
        } else {
            button(ui, "Record keys")
        }
    });
    if response.clicked() {
        s.recording = !s.recording;
        response.surrender_focus();
    }
    if !s.recording {
        manual_steps(ui, m);
    }
    s.shown = true;
    m.steps.append(&mut s.captured);
}

fn manual_steps(ui: &mut Ui, m: &mut Macro) {
    for (label, text, step) in [
        (
            "Add key",
            "Send one or more keyboard keys.",
            Step::Keys {
                modifiers: 0,
                keys: vec![0x04],
                hold_ms: 30,
                wait_ms: 30,
            },
        ),
        (
            "Add click",
            "Send a mouse button click.",
            Step::Click {
                button: Click::Left,
                hold_ms: 30,
                wait_ms: 30,
            },
        ),
        (
            "Add scroll",
            "Send a mouse wheel movement.",
            Step::Scroll {
                notches: -1,
                wait_ms: 30,
            },
        ),
    ] {
        if setting(ui, label, text, |ui| button(ui, label).clicked()) {
            m.steps.push(step);
        }
    }
}

fn summary(ui: &mut Ui, m: &Macro) {
    match m.problem() {
        Some(problem) if !m.steps.is_empty() => notice(ui, Severity::Error, &problem),
        _ => {
            ui.weak(format!(
                "Uses {} of {MAX_EVENTS} events the mouse can store.",
                m.event_count()
            ));
        }
    }
}

fn usage_of(key: egui::Key) -> Option<u8> {
    let name = match key {
        egui::Key::ArrowDown => "Down",
        egui::Key::ArrowUp => "Up",
        egui::Key::ArrowLeft => "Left",
        egui::Key::ArrowRight => "Right",
        egui::Key::PageUp => "Page Up",
        egui::Key::PageDown => "Page Down",
        egui::Key::OpenBracket => "Left bracket",
        egui::Key::CloseBracket => "Right bracket",
        egui::Key::CapsLock => "Caps Lock",
        egui::Key::NumLock => "Num Lock",
        egui::Key::ScrollLock => "Scroll Lock",
        egui::Key::PrintScreen => "Print Screen",
        other => other.name(),
    };
    keys::usage(name)
}

#[cfg(test)]
mod tests;
