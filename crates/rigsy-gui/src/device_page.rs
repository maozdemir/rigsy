use super::*;
use crate::home::put_config;
use crate::ui::{palette::Palette, parts::*};

impl App {
    pub(super) fn device_page(&mut self, ui: &mut Ui, d: &Arc<Device>) {
        let st = d.status();
        let mut config = self.list[self.current]
            .devices
            .get(&d.id)
            .cloned()
            .unwrap_or_default();
        let before = config.clone();
        self.device_notes(ui, d, &st, &config);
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
        let mut macros = self.list[self.current].macros.clone();
        let edit = self.device_section(ui, d, &st, &mut config, &mut macros);
        let profile = &mut self.list[self.current];
        if config != before {
            put_config(profile, &d.id, config);
        }
        profile.macros = macros;
        if let Some(edit) = edit {
            update_bindings(profile, &edit);
        }
    }

    fn device_notes(&self, ui: &mut Ui, d: &Device, st: &Status, config: &DeviceConfig) {
        ui.horizontal_wrapped(|ui| {
            ui.label(match st.link {
                Link::Ready => "Connected".into(),
                _ => rail_state(st),
            });
            if let Some(percent) = st.battery.filter(|_| st.link == Link::Ready) {
                battery_sign(
                    ui,
                    Battery {
                        percent,
                        charging: st.charging == Some(true),
                    },
                );
            }
            if self.tab == Tab::Audio && st.mic_muted == Some(true) {
                ui.label("Microphone muted");
            }
            let detail = stage_line(d, st, config, self.tab);
            if !detail.is_empty()
                && !matches!(self.tab, Tab::Battery | Tab::Audio)
                && st.link == Link::Ready
            {
                ui.label(egui::RichText::new(detail).weak());
            }
        });
        if st.link == Link::Asleep {
            info_note(ui, Severity::Info, "The device is off or out of range.");
        }
        if d.simulated {
            info_note(ui, Severity::Info, "Simulated device");
        }
        if d.model.has_live_pointer() {
            info_note(
                ui,
                Severity::Info,
                "Battery and DPI tested on real hardware",
            );
        } else if d.model.hardware_untested() {
            info_note(ui, Severity::Warning, "Not tested on real hardware");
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
        let height = (ui.ctx().viewport_rect().height() * 0.36).clamp(210.0, 390.0);
        egui::Frame::new()
            .fill(p.drawing_panel)
            .stroke(Stroke::new(1.0, p.line))
            .corner_radius(8)
            .inner_margin(20)
            .show(ui, |ui| {
                let (canvas, _) = ui
                    .allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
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
        } else if let Some((tab, label)) = tabs.first() {
            self.tab = *tab;
            section_heading(ui, label);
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
            Tab::Lighting => lighting::show(ui, &mut self.light, config, d.model.layout()),
            Tab::Sensitivity if d.model.has_live_pointer() => {
                live_pointer::show(ui, config, d, st, &self.list[self.current].name);
            }
            Tab::Battery => {
                ui.label(rail_state(st));
            }
            Tab::Sensitivity => {
                pointer::sensitivity(ui, config, st, d.model.slug.contains("wireless"))
            }
            Tab::Buttons => self.lit = pointer::buttons(ui, config, macros),
            Tab::Macros => return pointer::macros(ui, &mut self.macro_ui, macros),
            Tab::Memory => {
                let saved =
                    matches!(&self.save_wait, Some((id, n)) if *id == d.id && st.saves > *n);
                if pointer::onboard(ui, config, d, st, saved) {
                    self.save_wait = Some((d.id.clone(), st.saves));
                }
            }
            Tab::Audio => {
                if let Link::Blocked(why) | Link::Failed(why) = &st.link {
                    blocked(ui, &st.link, why);
                } else {
                    audio::show(ui, config, d, st);
                }
                sound::show(ui, config, d, &self.sound.status());
            }
            Tab::Equaliser => audio::equaliser(ui, config, d),
        }
        None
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
                (MacroEdit::Renamed(old, new), Binding::Macro(n)) if n == old => {
                    *slot = Binding::Macro(new.clone())
                }
                (MacroEdit::Deleted(old), Binding::Macro(n)) if n == old => {
                    *slot = button.default_binding()
                }
                _ => {}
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

fn stage_line(d: &Device, st: &Status, c: &DeviceConfig, tab: Tab) -> String {
    match tab {
        _ if st.link != Link::Ready => rail_state(st),
        Tab::Lighting => lighting::headline(c),
        Tab::Audio => match (st.battery, st.mic_muted) {
            (Some(b), Some(true)) => format!("Battery {b}%, microphone muted"),
            (Some(b), _) => format!("Battery {b}%"),
            (None, Some(true)) => "Microphone muted".into(),
            (None, _) => rail_state(st),
        },
        Tab::Equaliser => match c.headset.as_ref().and_then(|h| h.equalizer) {
            Some(curve) => curve_name(&curve).into(),
            None => "The headset's own curve".into(),
        },
        Tab::Battery => rail_state(st),
        Tab::Sensitivity if d.model.has_live_pointer() => st
            .live_pointer
            .dpi
            .map_or_else(|| rail_state(st), |dpi| format!("{dpi} DPI")),
        Tab::Sensitivity => match &c.pointer {
            Some(p) => {
                let i = st
                    .active_stage
                    .map_or(p.active_stage, usize::from)
                    .min(p.stages.len() - 1);
                format!("{} DPI", p.stages[i].dpi)
            }
            None => "Stored DPI".into(),
        },
        _ if d.model.has_pointer_settings() => String::new(),
        _ => "Connected".into(),
    }
}
