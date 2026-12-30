//! Mouse pages: sensitivity, buttons, macros and on-board memory.

use eframe::egui::{self, DragValue, Slider, Ui};
use rigsy_core::{
    apps::{self, EditError, Scope},
    keys,
    manager::{Device, Status},
    profile::{DeviceConfig, Pointer, PointerFields, Profile},
    protocol::dart::{
        Binding, Button, Buttons, Click, Macro, Media, OnboardEffect, PollRate, Repeat, Step,
        DPI_MAX, DPI_MIN, DPI_STEP, MAX_DELAY_MS, MAX_EVENTS,
    },
};

use crate::{
    theme::*,
    widgets::{icon_button, primary, row, segmented, swatch, toggle, Icon},
};

pub fn scoped_sensitivity(
    ui: &mut Ui, profile: &mut Profile, config: &mut DeviceConfig, device: &Device, status: &Status,
) -> Result<(), EditError> {
    let scope_id = ui.scope_id().with((&profile.name, &device.id, "pointer scope"));
    let mut app = ui.data(|data| data.get_temp::<String>(scope_id))
        .filter(|name| profile.app_settings.iter().any(|app| app.name == *name));
    if !profile.app_settings.is_empty() {
        egui::ComboBox::from_id_salt(scope_id)
            .selected_text(app.as_deref().unwrap_or("Everywhere"))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app, None, "Everywhere");
                for entry in &profile.app_settings {
                    ui.selectable_value(&mut app, Some(entry.name.clone()), &entry.name);
                }
            });
    }
    let wireless = device.model.slug.contains("wireless");
    if let Some(app) = app {
        ui.data_mut(|data| data.insert_temp(scope_id, app.clone()));
        let scope = Scope::App(app);
        let mut edit = apps::effective(profile, &scope)?;
        let config = edit.devices.entry(device.id.clone()).or_default();
        let before = config.clone();
        sensitivity(ui, config, status, wireless);
        if *config != before {
            apps::set_for(profile, &scope, &edit)?;
        }
    } else {
        ui.data_mut(|data| data.remove::<String>(scope_id));
        sensitivity(ui, config, status, wireless);
    }
    Ok(())
}

fn sensitivity(ui: &mut Ui, c: &mut DeviceConfig, st: &Status, wireless: bool) {
    let Some(p) = &mut c.pointer else {
        ui.label(title("Using the mouse's stored DPI and polling rate"));
        ui.label(soft("This profile doesn't change them. Take over to set your own."));
        ui.add_space(6.0);
        if primary(ui, "Set DPI in this profile").clicked() {
            let mut p = Pointer::default();
            if let Some(stored) = st.stored_stages {
                for (s, (dpi, color)) in p.stages.iter_mut().zip(stored) {
                    (s.dpi, s.color, s.enabled) = (dpi.clamp(DPI_MIN, DPI_MAX), color, true);
                }
            }
            if let Some(a) = st.active_stage {
                p.active_stage = usize::from(a);
            }
            c.pointer = Some(p);
            c.pointer_fields = Some(PointerFields { dpi: true, ..Default::default() });
        }
        return;
    };
    let before = p.clone();
    let mut release = false;
    ui.horizontal(|ui| {
        ui.label(title("DPI stages"));
        ui.label(soft("The DPI button steps through the ones that are on."));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            release = ui
                .button("Leave to mouse")
                .on_hover_text("Stop setting DPI and polling rate in this profile")
                .clicked();
        });
    });
    let on = p.stages.iter().filter(|s| s.enabled).count();
    for i in 0..p.stages.len() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                let left = ui.cursor().left();
                let s = &mut p.stages[i];
                // The last stage standing, and the one in use, stay on.
                ui.add_enabled_ui(!(s.enabled && (on == 1 || p.active_stage == i)), |ui| {
                    toggle(ui, &mut s.enabled, &format!("Stage {}", i + 1));
                });
                // Digits differ in width; the sliders still start on one line.
                ui.add_space((left + 114.0 - ui.cursor().left()).max(0.0));
                ui.add_enabled_ui(s.enabled, |ui| {
                    ui.spacing_mut().slider_width = 270.0;
                    let mut dpi = f64::from(s.dpi);
                    let slider = Slider::new(&mut dpi, f64::from(DPI_MIN)..=f64::from(DPI_MAX))
                        .logarithmic(true)
                        .step_by(f64::from(DPI_STEP))
                        .show_value(false);
                    let mut changed = ui.add(slider).changed();
                    let field = DragValue::new(&mut dpi)
                        .range(f64::from(DPI_MIN)..=f64::from(DPI_MAX))
                        .speed(f64::from(DPI_STEP))
                        .max_decimals(0)
                        .suffix(" DPI");
                    changed |= ui.add_sized([92.0, 28.0], field).changed();
                    if changed {
                        s.dpi = ((dpi / f64::from(DPI_STEP)).round() as u16 * DPI_STEP).clamp(DPI_MIN, DPI_MAX);
                    }
                    swatch(ui, &mut s.color, "Indicator colour");
                    if ui.radio(p.active_stage == i, "In use").clicked() {
                        p.active_stage = i;
                    }
                });
            });
        });
    }
    ui.add_space(8.0);
    row(ui, "Polling rate", |ui| {
        let labels = PollRate::ALL.map(|r| (r, format!("{} Hz", r.hz())));
        let options: Vec<_> = labels.iter().map(|(r, s)| (*r, s.as_str())).collect();
        segmented(ui, &mut p.poll_rate, &options);
        if wireless {
            ui.label(soft("Lower rates save battery."));
        }
    });
    if wireless {
        row(ui, "Low battery light", |ui| {
            ui.add(Slider::new(&mut p.low_battery_warning, 5..=25).suffix("%"));
        });
    }
    if release {
        c.pointer = None;
        c.pointer_fields = None;
    } else {
        let edited = PointerFields {
            dpi: p.stages != before.stages || p.active_stage != before.active_stage,
            poll_rate: p.poll_rate != before.poll_rate,
            low_battery_warning: p.low_battery_warning != before.low_battery_warning,
        };
        c.mark_pointer_fields(edited);
    }
}

/// Returns the button to point out on the drawing.
pub fn buttons(ui: &mut Ui, c: &mut DeviceConfig, macros: &[Macro]) -> Option<Button> {
    let mut b = c.buttons.clone().unwrap_or_default();
    let mut lit = None;
    ui.horizontal(|ui| {
        ui.label(title("Buttons"));
        let custom = b != Buttons::default();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_enabled(custom, egui::Button::new("Reset all")).clicked() {
                b = Buttons::default();
            }
        });
    });
    for button in Button::ALL {
        let r = ui
            .push_id(button.label(), |ui| {
                row(ui, button.label(), |ui| binding(ui, button, b.get_mut(button), macros))
            })
            .response;
        if ui.rect_contains_pointer(r.rect) {
            lit = Some(button);
        }
    }
    if !b.has_left_click() {
        ui.colored_label(BAD, "Not applied: keep Left click on at least one button.");
    }
    // Stay hands-off until something differs from the factory assignment.
    if c.buttons.is_some() || b != Buttons::default() {
        c.buttons = Some(b);
    }
    lit
}

fn binding(ui: &mut Ui, button: Button, b: &mut Binding, macros: &[Macro]) {
    let kind = match b {
        Binding::Click(_) => "Mouse click",
        Binding::Key(_) => "Keyboard key",
        Binding::Media(_) => "Media control",
        Binding::Macro(_) => "Macro",
        Binding::NextDpi => "Next DPI stage",
        Binding::Disabled => "Disabled",
    };
    egui::ComboBox::from_id_salt("kind").width(150.0).selected_text(kind).show_ui(ui, |ui| {
        let mut choice = |ui: &mut Ui, label: &str, make: &dyn Fn() -> Binding| {
            if ui.selectable_label(kind == label, label).clicked() && kind != label {
                *b = make();
            }
        };
        choice(ui, "Mouse click", &|| match button.default_binding() {
            click @ Binding::Click(_) => click,
            _ => Binding::Click(Click::Middle),
        });
        choice(ui, "Keyboard key", &|| Binding::Key(0x3a));
        choice(ui, "Media control", &|| Binding::Media(Media::PlayPause));
        choice(ui, "Next DPI stage", &|| Binding::NextDpi);
        let first = macros.iter().find(|m| m.problem().is_none());
        ui.add_enabled_ui(button.takes_macro() && first.is_some(), |ui| {
            choice(ui, "Macro", &|| Binding::Macro(first.map_or(String::new(), |m| m.name.clone())));
        })
        .response
        .on_disabled_hover_text(if button.takes_macro() {
            "Create a macro first, on the Macros tab"
        } else {
            "The mouse can't store macros on the left and right buttons"
        });
        choice(ui, "Disabled", &|| Binding::Disabled);
    });
    match b {
        Binding::Click(c) => {
            egui::ComboBox::from_id_salt("click").selected_text(c.label()).show_ui(ui, |ui| {
                for o in Click::ALL {
                    ui.selectable_value(c, o, o.label());
                }
            });
        }
        Binding::Media(m) => {
            egui::ComboBox::from_id_salt("media").selected_text(m.label()).show_ui(ui, |ui| {
                for o in Media::ALL {
                    ui.selectable_value(m, o, o.label());
                }
            });
        }
        Binding::Key(k) => key_choice(ui, k),
        Binding::Macro(name) => {
            egui::ComboBox::from_id_salt("macro").selected_text(name.as_str()).show_ui(ui, |ui| {
                for m in macros.iter().filter(|m| m.problem().is_none()) {
                    ui.selectable_value(name, m.name.clone(), &m.name);
                }
            });
        }
        Binding::NextDpi | Binding::Disabled => {}
    }
}

fn key_choice(ui: &mut Ui, k: &mut u8) {
    egui::ComboBox::from_id_salt("key").selected_text(keys::name(*k)).height(320.0).show_ui(ui, |ui| {
        for (name, usage) in keys::KEYS {
            ui.selectable_value(k, *usage, *name);
        }
    });
}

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
        const CTRL: u8 = 0x01;
        let mut take = |modifiers: u8, key: egui::Key| {
            if let Some(usage) = usage_of(key) {
                self.captured.push(Step::Keys { modifiers, keys: vec![usage], hold_ms: 30, wait_ms: 30 });
            }
        };
        let pasted = &mut self.pasted;
        input.events.retain(|e| {
            match e {
                // The toolkit reports these three combinations by meaning.
                egui::Event::Copy => take(CTRL, egui::Key::C),
                egui::Event::Cut => take(CTRL, egui::Key::X),
                egui::Event::Paste(_) => {
                    *pasted = true;
                    take(CTRL, egui::Key::V);
                }
                // With nothing to paste, only the key's release arrives.
                egui::Event::Key { key: egui::Key::V, pressed: false, modifiers, .. } => {
                    if !std::mem::take(pasted) && modifiers.command_only() {
                        take(CTRL, egui::Key::V);
                    }
                }
                egui::Event::Key { key, physical_key, pressed: true, repeat: false, modifiers, .. } => {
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
        });
    }
}

/// Renaming or deleting a macro must follow through to buttons in every device.
pub enum MacroEdit {
    Renamed(String, String),
    Deleted(String),
}

pub fn macros(ui: &mut Ui, s: &mut MacroUi, list: &mut Vec<Macro>) -> Option<MacroEdit> {
    let mut edit = None;
    ui.horizontal_top(|ui| {
        ui.allocate_ui(egui::vec2(200.0, 0.0), |ui| {
            ui.vertical(|ui| {
                ui.set_width(200.0);
                ui.horizontal(|ui| {
                    ui.label(title("Macros"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(ui, Icon::Plus, "New macro").clicked() {
                            let name = (1..)
                                .map(|n| format!("Macro {n}"))
                                .find(|n| !list.iter().any(|m| m.name == *n))
                                .expect("unbounded range");
                            list.push(Macro { name, repeat: Repeat::Once, steps: Vec::new() });
                            *s = MacroUi { index: list.len() - 1, ..Default::default() };
                        }
                    });
                });
                for (i, m) in list.iter().enumerate() {
                    let b = egui::Button::selectable(i == s.index, &m.name).min_size(egui::vec2(200.0, 30.0));
                    if ui.add(b).clicked() {
                        *s = MacroUi { index: i, ..Default::default() };
                    }
                }
            })
        });
        ui.add_space(14.0);
        ui.vertical(|ui| {
            if s.index >= list.len() {
                ui.label(title("No macros in this profile"));
                ui.label(soft("A macro plays a series of key presses and clicks from one mouse button."));
                ui.label(soft("Add one with the plus button, then assign it on the Buttons tab."));
                return;
            }
            let taken: Vec<String> = list.iter().map(|m| m.name.clone()).collect();
            let m = &mut list[s.index];
            let mut delete = false;
            ui.horizontal(|ui| {
                let mut text = s.rename.clone().unwrap_or_else(|| m.name.clone());
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(180.0));
                if r.changed() {
                    s.rename = Some(text);
                }
                if r.lost_focus() {
                    if let Some(new) = s.rename.take().map(|t| t.trim().to_owned()) {
                        if !new.is_empty() && !taken.contains(&new) {
                            edit = Some(MacroEdit::Renamed(m.name.clone(), new.clone()));
                            m.name = new;
                        }
                    }
                }
                delete = ui.button("Delete macro").clicked();
            });
            row(ui, "Plays", |ui| {
                segmented(
                    ui,
                    &mut m.repeat,
                    &[
                        (Repeat::Once, "Once"),
                        (Repeat::WhileHeld, "While held"),
                        (Repeat::Toggle, "Until pressed again"),
                    ],
                );
            });
            ui.horizontal(|ui| {
                let label = if s.recording { "Stop recording" } else { "Record keys" };
                let r = if s.recording { primary(ui, label) } else { ui.button(label) };
                if r.clicked() {
                    s.recording = !s.recording;
                    // Space or Enter must reach the recorder, not this button.
                    r.surrender_focus();
                }
                if !s.recording {
                    if ui.button("Add key").clicked() {
                        m.steps.push(Step::Keys { modifiers: 0, keys: vec![0x04], hold_ms: 30, wait_ms: 30 });
                    }
                    if ui.button("Add click").clicked() {
                        m.steps.push(Step::Click { button: Click::Left, hold_ms: 30, wait_ms: 30 });
                    }
                    if ui.button("Add scroll").clicked() {
                        m.steps.push(Step::Scroll { notches: -1, wait_ms: 30 });
                    }
                } else {
                    ui.label("Type now. Each key press becomes a step.");
                }
            });
            // Steps go below the buttons, so Stop stays put while they pile up.
            s.shown = true;
            m.steps.append(&mut s.captured);
            steps(ui, m, s.recording);
            match m.problem() {
                Some(p) if !m.steps.is_empty() => {
                    ui.colored_label(BAD, p);
                }
                _ => {
                    ui.label(soft(format!("Uses {} of {MAX_EVENTS} events the mouse can store.", m.event_count())));
                }
            }
            if delete {
                edit = Some(MacroEdit::Deleted(list.remove(s.index).name));
                *s = MacroUi { index: s.index.saturating_sub(1), ..Default::default() };
            }
        });
    });
    edit
}

fn millis(ui: &mut Ui, v: &mut u32, prefix: &str) {
    ui.add(DragValue::new(v).range(0..=MAX_DELAY_MS).speed(5).prefix(prefix).suffix(" ms"));
}

fn steps(ui: &mut Ui, m: &mut Macro, follow: bool) {
    let n = m.steps.len();
    let (mut swap, mut remove) = (None, None);
    egui::ScrollArea::vertical().max_height(190.0).id_salt("steps").stick_to_bottom(follow).show(ui, |ui| {
        for (i, step) in m.steps.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    match step {
                        Step::Keys { modifiers, keys: held, hold_ms, wait_ms } => {
                            for (name, bit) in keys::MODIFIERS {
                                let on = *modifiers & bit != 0;
                                if ui.selectable_label(on, *name).clicked() {
                                    *modifiers ^= bit;
                                }
                            }
                            if held.is_empty() {
                                held.push(0x04);
                            }
                            for (j, k) in held.iter_mut().enumerate() {
                                ui.push_id(j, |ui| {
                                    ui.spacing_mut().combo_width = 110.0;
                                    key_choice(ui, k);
                                });
                            }
                            millis(ui, hold_ms, "hold ");
                            millis(ui, wait_ms, "wait ");
                        }
                        Step::Click { button, hold_ms, wait_ms } => {
                            egui::ComboBox::from_id_salt("b").selected_text(button.label()).show_ui(ui, |ui| {
                                for o in Click::ALL {
                                    ui.selectable_value(button, o, o.label());
                                }
                            });
                            millis(ui, hold_ms, "hold ");
                            millis(ui, wait_ms, "wait ");
                        }
                        Step::Scroll { notches, wait_ms } => {
                            let mut up = *notches > 0;
                            let mut count = notches.unsigned_abs().max(1);
                            segmented(ui, &mut up, &[(true, "Scroll up"), (false, "Scroll down")]);
                            ui.add(DragValue::new(&mut count).range(1..=20).suffix(" notches"));
                            *notches = if up { count as i8 } else { -(count as i8) };
                            millis(ui, wait_ms, "wait ");
                        }
                    }
                    ui.add_enabled_ui(i > 0, |ui| {
                        if icon_button(ui, Icon::Up, "Move earlier").clicked() {
                            swap = Some((i, i - 1));
                        }
                    });
                    ui.add_enabled_ui(i + 1 < n, |ui| {
                        if icon_button(ui, Icon::Down, "Move later").clicked() {
                            swap = Some((i, i + 1));
                        }
                    });
                    if icon_button(ui, Icon::Cross, "Delete step").clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
    });
    if let Some((a, b)) = swap {
        m.steps.swap(a, b);
    }
    if let Some(i) = remove {
        m.steps.remove(i);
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

pub fn onboard(ui: &mut Ui, c: &mut DeviceConfig, d: &Device, st: &Status, saved: bool) -> bool {
    let mut save = false;
    ui.label(title("Stored on the mouse"));
    ui.label(soft("The mouse keeps these settings when Rigsy is closed or on another computer."));
    ui.add_space(4.0);
    let mut l = c.onboard.unwrap_or_default();
    let before = l;
    row(ui, "Light effect", |ui| {
        egui::ComboBox::from_id_salt("onboard").selected_text(l.effect.label()).show_ui(ui, |ui| {
            for e in OnboardEffect::ALL {
                ui.selectable_value(&mut l.effect, e, e.label());
            }
        });
        if l.effect != OnboardEffect::Cycle {
            swatch(ui, &mut l.color, "Colour");
        }
    });
    row(ui, "Brightness", |ui| ui.add(Slider::new(&mut l.brightness, 0..=100).suffix("%")));
    if l.effect != OnboardEffect::Static {
        row(ui, "Speed", |ui| ui.add(Slider::new(&mut l.speed, 0..=100).suffix("%")));
    }
    if l != before {
        c.onboard = Some(l);
    }
    ui.add_space(4.0);
    let mut parts = vec!["the light effect above"];
    if c.pointer.is_some() {
        parts.push("this profile's DPI and polling rate");
    }
    if c.buttons.is_some() {
        parts.push("this profile's buttons and macros");
    }
    let what = match parts.as_slice() {
        [one] => one.to_string(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
        [] => String::new(),
    };
    ui.label(format!("Saves {what}."));
    ui.horizontal(|ui| {
        if primary(ui, "Save to mouse").clicked() {
            d.save_onboard();
            save = true;
        }
        if saved {
            ui.colored_label(ACCENT, "Saved to the mouse.");
        }
    });
    if let Some(v) = &st.firmware {
        ui.add_space(4.0);
        ui.label(soft(format!("Firmware {v}")));
    }
    save
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    fn recorded(events: Vec<egui::Event>) -> (Vec<(u8, u8)>, usize) {
        let mut ui = MacroUi { recording: true, shown: true, ..Default::default() };
        let mut input = egui::RawInput { events, ..Default::default() };
        ui.capture(&mut input);
        let keys = ui.captured.iter().map(|s| match s {
            Step::Keys { modifiers, keys, .. } => (*modifiers, keys[0]),
            _ => unreachable!(),
        });
        (keys.collect(), input.events.len())
    }

    #[test]
    fn records_shortcuts_the_toolkit_translates() {
        let ctrl = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
        let release = |modifiers| egui::Event::Key {
            key: egui::Key::V,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers,
        };
        let c = (1, keys::usage("C").unwrap());
        let v = (1, keys::usage("V").unwrap());
        let z = (1, keys::usage("Z").unwrap());
        assert_eq!(recorded(vec![egui::Event::Copy]).0, [c]);
        assert_eq!(recorded(vec![egui::Event::Paste("x".into()), release(ctrl)]).0, [v]);
        assert_eq!(recorded(vec![release(ctrl)]).0, [v]);
        assert_eq!(recorded(vec![release(egui::Modifiers::NONE)]).0, []);
        assert_eq!(recorded(vec![press(egui::Key::Z, ctrl)]), (vec![z], 0));
    }

    #[test]
    fn records_positions_not_characters() {
        let shift = egui::Modifiers { shift: true, ..Default::default() };
        let bang = egui::Event::Key {
            key: egui::Key::Exclamationmark,
            physical_key: Some(egui::Key::Num1),
            pressed: true,
            repeat: false,
            modifiers: shift,
        };
        assert_eq!(recorded(vec![bang]).0, [(2, keys::usage("1").unwrap())]);
    }

    #[test]
    fn stops_recording_when_the_editor_is_gone() {
        let mut ui = MacroUi { recording: true, ..Default::default() };
        let mut input = egui::RawInput { events: vec![egui::Event::Copy], ..Default::default() };
        ui.capture(&mut input);
        assert!(!ui.recording && ui.captured.is_empty() && input.events.len() == 1);
    }

    #[test]
    fn knows_the_keys_on_a_keyboard() {
        use egui::Key::*;
        for k in [A, Z, Num0, Num9, F1, F12, Space, Enter, Tab, Escape, Backspace, Delete, Insert, Home, End,
            PageUp, PageDown, ArrowLeft, ArrowRight, ArrowUp, ArrowDown, Minus, Equals, Comma, Period, Slash,
            Backslash, Semicolon, Quote, Backtick, OpenBracket, CloseBracket, CapsLock, NumLock,
            ScrollLock, PrintScreen]
        {
            assert!(usage_of(k).is_some(), "{k:?}");
        }
    }
}
