use super::*;

impl App {
    // --------------------------------------------------------- chrome

    pub(super) fn rail(&mut self, ui: &mut Ui, devices: &[Arc<Device>]) {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
            mark(ui.painter(), r, ACCENT);
            ui.heading("Rigsy");
        });
        ui.label(soft("Unofficial control app for HyperX and Logitech devices").small());
        ui.add_space(12.0);

        for d in devices {
            let st = d.status();
            let on = matches!(self.view, View::Device) && self.device.as_ref() == Some(&d.id);
            let r = rail_row(ui, on, d.name(), |p, r, ink| {
                stage::glyph(p, r, d.model.layout().body, ink);
            }, &rail_state(&st));
            if let Some(b) = st.battery.filter(|_| st.link == Link::Ready) {
                widgets::battery(ui, pos2(r.rect.max.x - 36.0, r.rect.min.y + 27.0), b, st.charging == Some(true));
            }
            if r.clicked() {
                self.view = View::Device;
                if self.device.as_ref() != Some(&d.id) {
                    self.open(d);
                }
            }
        }
        for u in self.manager.unrecognised() {
            ui.label(soft(format!("{} isn't supported yet ({:04x}:{:04x})", u.name, u.vid, u.pid)).small());
        }
        if let Some(p) = self.manager.problem() {
            ui.colored_label(BAD, format!("USB access failed. {p}"));
        }

        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            let on = matches!(self.view, View::Profiles);
            let r = rail_row(ui, on, "Profiles", |p, r, ink| {
                for (i, w) in [20.0, 20.0, 12.0].iter().enumerate() {
                    let y = r.center().y - 6.0 + i as f32 * 6.0;
                    p.line_segment([pos2(r.min.x + 5.0, y), pos2(r.min.x + 5.0 + w, y)], Stroke::new(1.7, ink));
                }
            }, &format!("{} in use", self.list[self.current].name));
            if r.clicked() {
                self.view = View::Profiles;
            }
        });
    }

    pub(super) fn open(&mut self, d: &Device) {
        self.device = Some(d.id.clone());
        self.light = LightUi::default();
        let tabs = Tab::of(d);
        if !tabs.iter().any(|(t, _)| *t == self.tab) {
            self.tab = tabs.first().map_or(Tab::Lighting, |t| t.0);
        }
    }

    pub(super) fn top_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(soft("Profile"));
            let mut to = None;
            egui::ComboBox::from_id_salt("profile")
                .width(190.0)
                .selected_text(self.list[self.current].name.as_str())
                .show_ui(ui, |ui| {
                    for (i, p) in self.list.iter().enumerate() {
                        if ui.selectable_label(i == self.current, &p.name).clicked() && i != self.current {
                            to = Some(i);
                        }
                    }
                });
            if let Some(i) = to {
                self.choose(i);
            }
            let can_undo = !self.undo.is_empty() || self.changed_at.is_some();
            if ui.add_enabled(can_undo, egui::Button::new("Undo")).on_hover_text("Ctrl+Z").clicked() {
                self.step_history(true);
            }
            if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Redo")).on_hover_text("Ctrl+Shift+Z").clicked() {
                self.step_history(false);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(p) = &self.problem {
                    ui.colored_label(BAD, format!("Not applied. {p}"));
                } else if let Some((text, bad, _)) = &self.notice {
                    ui.colored_label(if *bad { BAD } else { ACCENT }, text);
                } else if self.changed_at.is_some() {
                    ui.label(soft("Saving…"));
                } else {
                    ui.label(soft("All changes saved"));
                }
            });
        });
    }

    // --------------------------------------------------------- device page

    pub(super) fn device_page(&mut self, ui: &mut Ui, d: &Arc<Device>) {
        let st = d.status();
        let tabs = Tab::of(d);
        let mut config =
            self.list[self.current].devices.get(&d.id).cloned().unwrap_or_default();
        let before = config.clone();

        // Stage
        let height = (ui.available_height() * 0.43).clamp(240.0, 430.0);
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        ui.painter().rect_filled(area, 0.0, STAGE);
        let p = ui.painter().clone();
        let head = egui::FontId::new(20.0, semibold());
        let name = p.text(area.min + vec2(22.0, 16.0), Align2::LEFT_TOP, d.name(), head, STAGE_TEXT);
        let line = stage_line(d, &st, &config, self.tab);
        p.text(pos2(name.max.x + 14.0, name.max.y - 3.0), Align2::LEFT_BOTTOM, line,
            egui::FontId::proportional(15.0), STAGE_SOFT);
        if d.simulated {
            p.text(pos2(area.max.x - 22.0, name.max.y - 3.0), Align2::RIGHT_BOTTOM, "Simulated device",
                egui::FontId::proportional(15.0), STAGE_SOFT);
        }
        let lights = self.tab == Tab::Lighting && d.model.has_lights();
        let none = BTreeSet::new();
        let view = Stage {
            layout: d.model.layout(),
            frame: &st.frame,
            picked: if lights { &self.light.picked } else { &none },
            pickable: lights && config.lighting.is_some(),
            painting: self.light.painting(&config),
            button: self.lit.filter(|_| self.tab == Tab::Buttons),
        };
        let canvas = Rect::from_min_max(area.min + vec2(40.0, 56.0), area.max - vec2(40.0, 20.0));
        let picture = self.pictures.texture(ui, d, &st, &self.settings, canvas);
        let touch = view.show(ui, canvas, picture);
        if let Some(t) = touch {
            let extend = ui.input(|i| i.modifiers.shift || i.modifiers.command);
            self.light.touch(&mut config, t, extend);
        }

        if d.model.has_live_pointer() {
            ui.label(soft("Battery and DPI tested on real hardware"));
        } else if d.model.hardware_untested() {
            ui.label(soft("Not tested on real hardware"));
        }
        if d.model.has_logitech_battery() && !d.simulated && self.running.ghub() {
            ui.label(soft("G HUB is running"));
        }
        if st.audio_write_locked && matches!(st.link, Link::Failed(_)) {
            if let Some(warning) = st.audio_warning {
                ui.colored_label(WARN, warning);
            }
        }
        self.pictures.colour_choice(ui, d, &mut self.settings);
        match &st.link {
            Link::Blocked(why) | Link::Failed(why) if !sound::supports(d) => {
                blocked(ui, &st.link, why);
                return;
            }
            _ => {}
        }

        // Tabs
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 4, bottom: 0 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 22.0;
                for (t, label) in &tabs {
                    if tab(ui, self.tab == *t, label).clicked() {
                        self.tab = *t;
                    }
                }
            });
        });
        let y = ui.cursor().min.y - 8.0;
        ui.painter().hline(area.x_range(), y, Stroke::new(1.0, LINE));

        let mut macros = self.list[self.current].macros.clone();
        let mut edit = None;
        let mut pointer_error = None;
        egui::ScrollArea::vertical().id_salt(self.tab as u8).auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(22, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                match self.tab {
                    Tab::Lighting => lighting::show(ui, &mut self.light, &mut config, d.model.layout()),
                    Tab::Sensitivity if d.model.has_live_pointer() => {
                        live_pointer::show(ui, &mut config, d, &st, &self.list[self.current].name);
                    }
                    Tab::Battery => {
                        ui.label(title(rail_state(&st)));
                    }
                    Tab::Sensitivity => {
                        pointer_error = pointer::scoped_sensitivity(
                            ui, &mut self.list[self.current], &mut config, d, &st,
                        ).err();
                    }
                    Tab::Buttons => self.lit = pointer::buttons(ui, &mut config, &macros),
                    Tab::Macros => edit = pointer::macros(ui, &mut self.macro_ui, &mut macros),
                    Tab::Memory => {
                        let saved = matches!(&self.save_wait, Some((id, n)) if *id == d.id && st.saves > *n);
                        if pointer::onboard(ui, &mut config, d, &st, saved) {
                            self.save_wait = Some((d.id.clone(), st.saves));
                        }
                    }
                    Tab::Audio => {
                        if let Link::Blocked(why) | Link::Failed(why) = &st.link {
                            blocked(ui, &st.link, why);
                        } else {
                            audio::show(ui, &mut config, d, &st);
                        }
                        sound::show(ui, &mut config, d, &self.sound.status());
                    }
                    Tab::Equaliser => audio::equaliser(ui, &mut config, d),
                }
            });
        });

        if let Some(error) = pointer_error {
            self.say(error.to_string(), true);
        }
        let profile = &mut self.list[self.current];
        if config != before {
            if config == DeviceConfig::default() {
                profile.devices.remove(&d.id);
            } else {
                profile.devices.insert(d.id.clone(), config);
            }
        }
        profile.macros = macros;
        if let Some(e) = edit {
            for b in profile.devices.values_mut().filter_map(|c| c.buttons.as_mut()) {
                for button in Button::ALL {
                    let slot = b.get_mut(button);
                    match (&e, &*slot) {
                        (MacroEdit::Renamed(old, new), Binding::Macro(n)) if n == old => {
                            *slot = Binding::Macro(new.clone());
                        }
                        (MacroEdit::Deleted(old), Binding::Macro(n)) if n == old => {
                            *slot = button.default_binding();
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    pub(super) fn empty(&self, ui: &mut Ui) {
        ui.add_space(ui.available_height() * 0.28);
        ui.vertical_centered(|ui| {
            ui.set_max_width(480.0);
            if !self.manager.ready() {
                ui.label(title("Looking for devices…"));
                return;
            }
            ui.heading("Plug in a HyperX or Logitech device");
            ui.label(soft("Keyboards, mice, headsets, microphones and lit mouse mats appear here within a few seconds. Run \"rigsy models\" to see every supported one."));
            ui.add_space(6.0);
            ui.label(soft("To look around without hardware, start it like this:"));
            // Barlow joins two hyphens into a dash, so this one is monospaced.
            ui.add(egui::Label::new(egui::RichText::new("rigsy-gui --demo").monospace()).selectable(true));
        });
    }
}

fn blocked(ui: &mut Ui, link: &Link, why: &str) {
    egui::Frame::new().inner_margin(22).show(ui, |ui| {
        if matches!(link, Link::Failed(_)) {
            ui.label(title("This device stopped responding"));
            ui.label(soft("Rigsy will try again in a few seconds. If that doesn't help, unplug it and plug it back in."));
        } else if cfg!(target_os = "linux") {
            ui.label(title("Linux isn't letting Rigsy open this device"));
            ui.label(soft("Run this once in a terminal, then unplug the device and plug it back in:"));
            let cmd = "rigsy udev-rules | sudo tee /etc/udev/rules.d/70-rigsy.rules && sudo udevadm control --reload";
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(egui::RichText::new(cmd).monospace().size(12.5)).selectable(true).wrap());
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(cmd.into());
                }
            });
        } else {
            ui.label(title("Rigsy can't open this device"));
            ui.label(soft("Another program may be using it. Close other device software; Rigsy keeps trying."));
        }
        ui.add_space(4.0);
        ui.label(soft(format!("Details: {why}")).small());
    });
}

fn rail_state(st: &Status) -> String {
    match &st.link {
        Link::Asleep => "Off or out of range".into(),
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
        Tab::Sensitivity if d.model.has_live_pointer() => {
            st.live_pointer.dpi.map_or_else(|| rail_state(st), |dpi| format!("{dpi} DPI"))
        }
        Tab::Sensitivity => match &c.pointer {
            Some(p) => {
                let i = st.active_stage.map_or(p.active_stage, usize::from).min(p.stages.len() - 1);
                format!("{} DPI", p.stages[i].dpi)
            }
            None => "Stored DPI".into(),
        },
        _ if d.model.has_pointer_settings() => String::new(),
        _ => "Connected".into(),
    }
}

fn rail_row(
    ui: &mut Ui,
    on: bool,
    name: &str,
    draw: impl FnOnce(&egui::Painter, Rect, Color32),
    detail: &str,
) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, on, format!("{name}, {detail}"))
    });
    let p = ui.painter();
    if on {
        p.rect_filled(rect, 6.0, WELL);
        p.rect_stroke(rect, 6.0, Stroke::new(1.0, ACCENT), StrokeKind::Inside);
    } else if r.hovered() {
        p.rect_filled(rect, 6.0, PANEL);
    }
    if r.has_focus() {
        p.rect_stroke(rect, 6.0, Stroke::new(2.0, ACCENT), StrokeKind::Inside);
    }
    let pic = Rect::from_min_size(rect.min + vec2(8.0, 9.0), vec2(30.0, 30.0));
    draw(p, pic, if on { ACCENT } else { INK });
    let x = pic.max.x + 9.0;
    let clip = p.with_clip_rect(rect);
    clip.text(pos2(x, rect.min.y + 6.0), Align2::LEFT_TOP, name, egui::FontId::new(15.0, medium()), INK);
    clip.text(pos2(x, rect.min.y + 25.0), Align2::LEFT_TOP, detail, egui::FontId::proportional(13.0), INK_SOFT);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn tab(ui: &mut Ui, on: bool, label: &str) -> egui::Response {
    let font = egui::FontId::new(16.0, if on { semibold() } else { medium() });
    let ink = if on { ACCENT } else { INK };
    let text = ui.painter().layout_no_wrap(label.into(), font, ink);
    let (rect, r) = ui.allocate_exact_size(vec2(text.size().x, 34.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, label));
    ui.painter().galley(pos2(rect.min.x, rect.min.y + 6.0), text, ink);
    if on || r.hovered() || r.has_focus() {
        let color = if on || r.has_focus() { ACCENT } else { LINE };
        ui.painter().hline(rect.x_range(), rect.max.y - 1.0, Stroke::new(3.0, color));
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

