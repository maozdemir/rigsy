use super::*;
use crate::home::put_config;
use rigsy_core::{
    apps::{self, Scope, Setting, SettingValue},
    layout::{Body, Layout},
};

use crate::ui::{palette::Palette, parts::*};

#[cfg(test)]
mod tests;

impl App {
    pub(super) fn device_page(&mut self, ui: &mut Ui, d: &Arc<Device>) {
        let st = d.status();
        let before = self.selected_profile();
        let mut profile = before.clone();
        let old = before.devices.get(&d.id).cloned().unwrap_or_default();
        let mut config = old.clone();
        self.device_notes(ui, d, &st);
        self.drawing(ui, d, &st, &mut config);
        self.pictures.colour_choice(ui, d, &mut self.settings);
        match &st.link {
            Link::Blocked(why) | Link::Failed(why) if !sound::supports(d) => {
                blocked(ui, &st.link, why);
                return;
            }
            _ => {}
        }
        self.device_tabs(ui, d);
        let (edit, action) = self.scope_rows(ui, &d.id, |app, ui| {
            app.device_section(ui, d, &st, &mut config, &mut profile.macros)
        });
        if config != old {
            put_config(&mut profile, &d.id, config);
        }
        if let Some(edit) = &edit {
            update_bindings(&mut profile, edit);
        }
        if let (None, false, Some(MacroEdit::Renamed(old, new))) = (&action, self.has_app_scope(), &edit)
        {
            self.rename_everywhere_macro(&profile, old, new);
        } else {
            self.edit_scoped(&d.id, &st, &before, profile, action);
        }
    }

    fn rename_everywhere_macro(&mut self, edited: &Profile, old: &str, new: &str) {
        if let Some(app) = app_with_own_macro(&self.list[self.current], new) {
            self.rejected_edit = Some(format!(
                "{app} has its own macro called {new}. Choose another name."
            ));
            return;
        }
        let mut next = self.list[self.current].clone();
        rename_app_bindings(&mut next, old, new);
        match apps::set_for(&mut next, &Scope::Everywhere, edited) {
            Ok(()) => {
                self.commit();
                self.list[self.current] = next;
                self.push();
                self.commit();
            }
            Err(error) => self.rejected_edit = Some(error.to_string()),
        }
    }

    pub(super) fn device_status_line(&self, ui: &mut Ui, d: &Device) {
        let fallback = DeviceConfig::default();
        let profile = self.selected_profile();
        let config = profile
            .devices
            .get(&d.id)
            .unwrap_or(&fallback);
        status_line(ui, d, &d.status(), config);
    }

    fn device_notes(&self, ui: &mut Ui, d: &Device, st: &Status) {
        if st.link == Link::Asleep {
            info_note(ui, Severity::Warning, "The device is off or out of range.");
        }
        if d.model.has_logitech_battery() && !d.simulated && self.running.ghub() {
            info_note(ui, Severity::Warning, "G HUB is running");
        }
        if let Some(warning) = st
            .audio_warning
            .filter(|_| st.audio_write_locked && matches!(st.link, Link::Failed(_)))
        {
            info_note(ui, Severity::Warning, warning);
        }
    }

    fn drawing(&mut self, ui: &mut Ui, d: &Device, st: &Status, config: &mut DeviceConfig) {
        let p = Palette::of(ui);
        drawing_frame(p).show(ui, |ui| {
            let height = drawing_height(d.model.layout(), ui.available_width());
            let (canvas, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
            let lights = self.tab == Tab::Lighting && d.model.has_lights();
            let none = BTreeSet::new();
            let view = Stage {
                layout: d.model.layout(),
                frame: &st.frame,
                picked: if lights { &self.light.picked } else { &none },
                pickable: lights && config.lighting.is_some(),
                painting: self.light.painting(config),
                button: self.lit.filter(|_| self.tab == Tab::Buttons),
            };
            let picture = self.pictures.texture(ui, d, st, &self.settings, canvas);
            if let Some(touch) = view.show(ui, canvas, picture) {
                let extend = ui.input(|i| i.modifiers.shift || i.modifiers.command);
                self.light.touch(config, touch, extend);
            }
        });
    }

    fn device_tabs(&mut self, ui: &mut Ui, d: &Device) {
        let tabs = Tab::of(d);
        if tabs.len() > 1 {
            let mut selected = self.tab;
            tab_list(ui, "Device sections", &mut selected, &tabs);
            self.tab = selected;
        } else if let Some((tab, _)) = tabs.first() {
            self.tab = *tab;
        }
    }

    fn device_section(
        &mut self,
        ui: &mut Ui,
        d: &Device,
        st: &Status,
        config: &mut DeviceConfig,
        macros: &mut Vec<rigsy_core::protocol::dart::Macro>,
    ) -> Option<MacroEdit> {
        match self.tab {
            Tab::Lighting => own_setting_row(ui, Setting::Lighting, |ui| {
                lighting::show(ui, &mut self.light, config, d.model.layout())
            }),
            Tab::Sensitivity if d.model.has_live_pointer() => {
                live_pointer::show(ui, config, d, st, &self.list[self.current].name);
            }
            Tab::Battery => {
                ui.label(rail_state(st));
            }
            Tab::Sensitivity => {
                pointer::sensitivity(ui, config, st, d.model.slug.contains("wireless"))
            }
            Tab::Buttons => self.lit = own_setting_row(ui, Setting::Buttons, |ui| pointer::buttons(ui, config, macros)),
            Tab::Macros => return own_setting_row(ui, Setting::Macros, |ui| pointer::macros(ui, &mut self.macro_ui, macros)),
            Tab::Memory => self.memory_controls(ui, d, st),
            Tab::Audio => {
                if let Link::Blocked(why) | Link::Failed(why) = &st.link {
                    blocked(ui, &st.link, why);
                } else {
                    audio::show(ui, config, d, st);
                }
                sound::show(ui, config, d, &self.sound.status());
            }
            Tab::Equaliser => own_setting_row(ui, Setting::Equaliser, |ui| audio::equaliser(ui, config, d)),
        }
        None
    }

    fn memory_controls(&mut self, ui: &mut Ui, d: &Device, st: &Status) {
        let saved = matches!(&self.save_wait, Some((id, n)) if *id == d.id && st.saves > *n);
        let app = self.has_app_scope();
        let profile = &mut self.list[self.current];
        let mut config = profile.devices.get(&d.id).cloned().unwrap_or_default();
        let old = config.clone();
        if pointer::onboard(ui, &mut config, st, saved, app) {
            d.save_onboard();
            self.save_wait = Some((d.id.clone(), st.saves));
        }
        if old != config {
            put_config(profile, &d.id, config);
        }
    }
}

fn update_bindings(profile: &mut Profile, edit: &MacroEdit) {
    for bindings in profile
        .devices
        .values_mut()
        .filter_map(|c| c.buttons.as_mut())
    {
        for button in Button::ALL {
            let slot = bindings.get_mut(button);
            match (edit, &*slot) {
                (MacroEdit::Renamed(old, new), Binding::Macro(name)) if name == old => {
                    *slot = Binding::Macro(new.clone());
                }
                (MacroEdit::Deleted(old), Binding::Macro(name)) if name == old => {
                    *slot = button.default_binding();
                }
                _ => {}
            }
        }
    }
}

fn app_with_own_macro<'a>(profile: &'a Profile, name: &str) -> Option<&'a str> {
    let mut apps = profile.app_settings.iter();
    apps.find(|app| app.macros.iter().flatten().any(|item| item.name == name))
        .map(|app| app.name.as_str())
}

fn rename_app_bindings(profile: &mut Profile, old: &str, new: &str) {
    let binding = |name: &str| {
        SettingValue::try_from(Binding::Macro(name.into())).expect("bindings are TOML values")
    };
    let old_binding = binding(old);
    let new_binding = binding(new);
    for app in &mut profile.app_settings {
        if app.hidden_macros.remove(old) {
            app.hidden_macros.insert(new.into());
            continue;
        }
        if app.macros.iter().flatten().any(|item| item.name == old) {
            continue;
        }
        for patch in app.devices.values_mut() {
            let Some(buttons) = patch
                .get_mut(Setting::Buttons.key())
                .and_then(SettingValue::as_table_mut)
            else {
                continue;
            };
            for (_, binding) in buttons.iter_mut() {
                if *binding == old_binding {
                    *binding = new_binding.clone();
                }
            }
        }
    }
}

fn blocked(ui: &mut Ui, link: &Link, why: &str) {
    let message = if matches!(link, Link::Failed(_)) {
        "This device stopped responding. Rigsy will try again in a few seconds. If that doesn't help, unplug it and plug it back in."
    } else if cfg!(target_os = "linux") {
        "Linux isn't letting Rigsy open this device. Run this once in a terminal, then unplug the device and plug it back in."
    } else {
        "Rigsy can't open this device. Close other device software. Rigsy keeps trying."
    };
    info_note(ui, Severity::Warning, message);
    if matches!(link, Link::Blocked(_)) && cfg!(target_os = "linux") {
        let cmd = "rigsy udev-rules | sudo tee /etc/udev/rules.d/70-rigsy.rules && sudo udevadm control --reload";
        ui.add(
            egui::Label::new(egui::RichText::new(cmd).monospace())
                .selectable(true)
                .wrap(),
        );
        if button(ui, "Copy").clicked() {
            ui.ctx().copy_text(cmd.into());
        }
    }
    ui.label(egui::RichText::new(why).weak());
}

pub(super) fn rail_state(st: &Status) -> String {
    match &st.link {
        Link::Asleep => "Asleep".into(),
        Link::Blocked(_) => "Needs permission".into(),
        Link::Failed(_) => "Not responding".into(),
        Link::Ready => match st.battery {
            Some(b) if st.charging == Some(true) => format!("{b}%, charging"),
            Some(b) => format!("{b}%"),
            None => "Connected".into(),
        },
    }
}

pub(crate) fn status_line(ui: &mut Ui, d: &Device, st: &Status, config: &DeviceConfig) {
    let mut items = vec![if st.link == Link::Ready {
        "Connected".into()
    } else {
        rail_state(st)
    }];
    if let Some(battery) = st.battery {
        items.push(if st.charging == Some(true) {
            format!("{battery}%, charging")
        } else {
            format!("{battery}%")
        });
    }
    if let Some(detail) = device_detail(d, st, config) {
        items.push(detail);
    }
    items.push(
        if d.simulated {
            "Simulated device"
        } else if d.model.tested || d.model.has_live_pointer() {
            "Tested"
        } else {
            "Not tested on real hardware"
        }
        .into(),
    );
    let font = egui::FontId::proportional(crate::ui::typography::SECONDARY);
    let dot = ui.fonts_mut(|fonts| fonts.has_glyph(&font, '·'));
    let line = items.join(if dot { " · " } else { " | " });
    ui.add(
        egui::Label::new(
            egui::RichText::new(&line)
                .font(font)
                .color(Palette::of(ui).ink_soft),
        )
        .truncate(),
    )
    .on_hover_text(line);
}

fn device_detail(d: &Device, st: &Status, config: &DeviceConfig) -> Option<String> {
    if d.model.has_live_pointer() {
        return st.live_pointer.dpi.map(|dpi| format!("{dpi} DPI"));
    }
    if d.model.has_pointer_settings() {
        let dpi = if let Some(pointer) = &config.pointer {
            let i = st.active_stage.map_or(pointer.active_stage, usize::from);
            pointer.stages.get(i).map(|stage| stage.dpi)
        } else {
            st.stored_stages.as_ref().and_then(|stages| {
                let i = usize::from(st.active_stage?);
                stages.get(i).map(|(dpi, _)| *dpi)
            })
        };
        return Some(dpi.map_or_else(|| "Stored DPI".into(), |dpi| format!("{dpi} DPI")));
    }
    d.model.has_lights().then(|| lighting::headline(config))
}

pub(crate) fn drawing_frame(p: Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.drawing_panel)
        .stroke(Stroke::new(1.0, p.line))
        .corner_radius(8)
        .inner_margin(12)
}

pub(crate) fn drawing_height(layout: &Layout, width: f32) -> f32 {
    let max_height = match layout.body {
        Body::Keyboard | Body::Mat => 340.0,
        _ => 174.0,
    };
    let area = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(width, max_height));
    crate::stage::body_size(layout, area).y
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Lighting,
    Sensitivity,
    Buttons,
    Macros,
    Memory,
    Audio,
    Equaliser,
    Battery,
}

impl Tab {
    pub(super) fn of(d: &Device) -> Vec<(Tab, &'static str)> {
        let mut t = Vec::new();
        if d.model.has_lights() {
            t.push((Tab::Lighting, "Lighting"));
        }
        if d.model.has_live_pointer() {
            t.push((Tab::Sensitivity, "Sensitivity"));
        } else if d.model.has_logitech_battery() {
            t.push((Tab::Battery, "Battery"));
        }
        if d.model.has_pointer_settings() {
            t.extend([
                (Tab::Sensitivity, "Sensitivity"),
                (Tab::Buttons, "Buttons"),
                (Tab::Macros, "Macros"),
                (Tab::Memory, "On-board memory"),
            ]);
        }
        if d.model.has_audio() {
            let label = if d.model.is_headset() {
                "Audio"
            } else {
                "Microphone"
            };
            t.push((Tab::Audio, label));
            if abilities(d.model.protocol).equalizer {
                t.push((Tab::Equaliser, "Equaliser"));
            }
        }
        t
    }
}
