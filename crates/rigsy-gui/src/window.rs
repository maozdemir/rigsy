use super::*;
use crate::ui::{icons::Icon, palette::Palette, parts::*};
use crate::{
    device_page::rail_state,
    home::{battery_low, device_icon},
};

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.stopping || ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        #[cfg(windows)]
        if let Some(desktop) = &mut self.desktop {
            if desktop.poll(self.settings.on_close, ctx) {
                return;
            }
        }
        let background = self.in_tray() || ctx.input(|i| i.viewport().visible() == Some(false));
        let logitech = || {
            self.manager
                .devices()
                .iter()
                .any(|d| !d.simulated && d.model.has_logitech_battery())
        };
        let shown = !background && (self.view == View::Profiles || logitech());
        self.running.watch(self.settings.follow_apps || shown);
        self.follow();
        if self
            .changed_at
            .is_some_and(|t| t.elapsed() > Duration::from_millis(600))
            && (background || !ctx.input(|i| i.pointer.any_down()))
        {
            self.commit();
        }
        self.poll_updates(ctx);
        if background {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        self.macro_ui.capture(input);
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.stopping || self.in_tray() || ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        self.history_shortcuts(&ctx);
        if self
            .notice
            .as_ref()
            .is_some_and(|(_, bad, t)| t.elapsed().as_secs() >= if *bad { 12 } else { 4 })
        {
            self.notice = None;
        }
        let devices = self.manager.devices();
        self.open_asked_page(&devices);
        egui::Panel::left("rail")
            .exact_size(280.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(Palette::of(ui).nav)
                    .inner_margin(10),
            )
            .show(ui, |ui| {
                ui.scope_builder(
                    egui::UiBuilder::new().accessibility_role(egui::Role::TabList),
                    |ui| {
                        ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
                            node.set_label("Navigation")
                        });
                        self.rail(ui, &devices);
                    },
                );
            });
        let shown = self.shown_device(&devices);
        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(ui.style()).inner_margin(0))
            .show(ui, |ui| self.page(ui, shown.as_ref(), &devices));
        #[cfg(windows)]
        self.close_question(&ctx);

        let moving = self.view == View::Device
            && shown.as_ref().is_some_and(|d| !d.status().frame.is_empty())
            && ctx.input(|i| i.focused);
        let busy = moving || self.changed_at.is_some() || !self.manager.ready();
        ctx.request_repaint_after(Duration::from_millis(if busy { 33 } else { 500 }));
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.shutdown();
    }
}

impl App {
    fn open_asked_page(&mut self, devices: &[Arc<Device>]) {
        let Some(asked) = self.open_page.take() else { return };
        let (page, section) = asked.split_once('/').unwrap_or((&asked, ""));
        match page {
            "profiles" => self.view = View::Profiles,
            "settings" => self.view = View::Settings,
            slug => match devices.iter().find(|d| d.model.slug == slug) {
                Some(device) => {
                    self.open(device);
                    let named = |tab: &(Tab, &str)| tab.1.to_lowercase().starts_with(section);
                    if let Some(tab) = Tab::of(device).into_iter().find(named) {
                        self.tab = tab.0;
                    }
                }
                // Devices appear a moment after the window.
                None if devices.is_empty() => self.open_page = Some(asked),
                None => {}
            },
        }
    }

    fn history_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let redo = egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::Z,
        );
        let undo = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Z);
        if ctx.input_mut(|i| i.consume_shortcut(&redo)) {
            self.step_history(false);
        } else if ctx.input_mut(|i| i.consume_shortcut(&undo)) {
            self.step_history(true);
        }
    }

    fn shown_device(&mut self, devices: &[Arc<Device>]) -> Option<Arc<Device>> {
        if self.view != View::Device {
            return None;
        }
        if let Some(device) = devices.iter().find(|d| Some(&d.id) == self.device.as_ref()) {
            return Some(device.clone());
        }
        let first = devices.first()?;
        self.open(first);
        Some(first.clone())
    }

    pub(super) fn open(&mut self, device: &Device) {
        self.view = View::Device;
        if self.device.as_ref() == Some(&device.id) {
            return;
        }
        self.device = Some(device.id.clone());
        self.light = LightUi::default();
        let tabs = Tab::of(device);
        if !tabs.iter().any(|(tab, _)| *tab == self.tab) {
            self.tab = tabs.first().map_or(Tab::Lighting, |tab| tab.0);
        }
    }

    fn rail(&mut self, ui: &mut Ui, devices: &[Arc<Device>]) {
        let available = (ui.available_height() - 108.0).max(48.0);
        egui::ScrollArea::vertical().max_height(available).auto_shrink([false, false])
            .show(ui, |ui| self.rail_devices(ui, devices));
        self.rail_link(ui, View::Profiles, "Profiles", Icon::Profiles);
        self.rail_link(ui, View::Settings, "Settings", Icon::Settings);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let (_, rect) = ui.allocate_space(vec2(16.0, 16.0));
            mark(ui.painter(), rect, Palette::of(ui).ink_soft);
            ui.label(egui::RichText::new("Rigsy, unofficial").weak().small());
        });
    }

    fn rail_link(&mut self, ui: &mut Ui, view: View, name: &str, icon: Icon) {
        if nav_entry(ui, self.view == view, name, icon, "", false).clicked() {
            self.view = view;
        }
    }

    fn rail_devices(&mut self, ui: &mut Ui, devices: &[Arc<Device>]) {
        self.rail_link(ui, View::Home, "Home", Icon::Home);
        for d in devices {
            let active = self.view == View::Device && self.device.as_ref() == Some(&d.id);
            let st = d.status();
            let response = ui.push_id(&d.id, |ui| {
                nav_entry(ui, active, d.name(), device_icon(d), &rail_state(&st), battery_low(&st))
            });
            if response.inner.clicked() {
                self.open(d);
            }
        }
        for d in self.manager.unrecognised() {
            nav_status(ui, &d.name, Icon::Plug, &format!("Unsupported ({:04x}:{:04x})", d.vid, d.pid));
        }
        if let Some(problem) = self.manager.problem() {
            info_note(ui, Severity::Error, &format!("USB access failed. {problem}"));
        }
    }
    fn page(&mut self, ui: &mut Ui, shown: Option<&Arc<Device>>, devices: &[Arc<Device>]) {
        let title = match self.view {
            View::Home => "Home",
            View::Device => shown.map_or("Device", |d| d.name()),
            View::Profiles => "Profiles",
            View::Settings => "Settings",
        };
        egui::ScrollArea::vertical()
            .id_salt((self.view, &self.device))
            .auto_shrink(false)
            .show(ui, |ui| {
                let (_, width) = page_width(ui.available_width());
                let inset = (ui.available_width() - width) / 2.0;
                let inner = ui.max_rect().shrink2(vec2(inset, 0.0));
                let mut page = ui.new_child(egui::UiBuilder::new().max_rect(inner));
                page.set_width(width);
                page.add_space(12.0);
                page_header(&mut page, title, |ui| self.header_actions(ui));
                scope_slot(&mut page);
                self.banners(&mut page);
                self.page_body(&mut page, shown, devices);
                page.add_space(16.0);
                ui.advance_cursor_after_rect(page.min_rect());
            });
    }

    fn page_body(&mut self, ui: &mut Ui, shown: Option<&Arc<Device>>, devices: &[Arc<Device>]) {
        let before = match self.view {
            View::Device | View::Home => vec![self.list[self.current].clone()],
            View::Profiles => self.list.clone(),
            View::Settings => Vec::new(),
        };
        let settings = self.settings.clone();
        let act = match self.view {
            View::Home => {
                self.home(ui, devices);
                None
            }
            View::Device => {
                if let Some(d) = shown {
                    self.device_page(ui, d);
                } else {
                    self.empty(ui);
                }
                None
            }
            View::Settings => {
                self.settings_page(ui);
                None
            }
            View::Profiles => {
                let running = self.running.names.lock().unwrap().clone();
                profiles::show(
                    ui,
                    &mut self.profiles_ui,
                    &mut self.list,
                    self.current,
                    &running,
                    &self.store,
                )
            }
        };
        self.notice_edits(&before);
        if self.settings != settings {
            self.settings_changed();
        }
        if let Some(action) = act {
            self.handle(action);
        }
    }

    fn header_actions(&mut self, ui: &mut Ui) {
        ui.allocate_ui_with_layout(
            // The picker and two icon buttons, so they end at the page edge.
            vec2(226.0, 32.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                let choices: Vec<_> = self
                    .list
                    .iter()
                    .enumerate()
                    .map(|(index, p)| (index, p.name.as_str()))
                    .collect();
                let mut picked = self.current;
                if drop_down(ui, "Profile", &mut picked, &choices).changed() {
                    self.choose(picked);
                }
                let can_undo = !self.undo.is_empty() || self.changed_at.is_some();
                if ui
                    .add_enabled_ui(can_undo, |ui| icon_button(ui, Icon::Undo, "Undo"))
                    .inner
                    .clicked()
                {
                    self.step_history(true);
                }
                if ui
                    .add_enabled_ui(!self.redo.is_empty(), |ui| {
                        icon_button(ui, Icon::Redo, "Redo")
                    })
                    .inner
                    .clicked()
                {
                    self.step_history(false);
                }
            },
        );
    }

    fn settings_changed(&mut self) {
        self.keep_settings();
        let restore = !self.settings.follow_apps && self.list[self.current].name != self.chosen;
        if let Some(i) = self.list.iter().position(|p| restore && p.name == self.chosen) {
            self.switch(i);
        }
    }

    fn banners(&mut self, ui: &mut Ui) {
        if let Some(problem) = &self.problem {
            info_note(ui, Severity::Error, &format!("Not applied. {problem}"));
        } else if let Some((message, bad, _)) = &self.notice {
            let severity = if *bad {
                Severity::Error
            } else {
                Severity::Info
            };
            if info_bar(ui, severity, message, None).dismissed {
                self.notice = None;
            }
        } else {
            let status = if self.changed_at.is_some() {
                "Saving"
            } else {
                "All changes saved"
            };
            ui.label(egui::RichText::new(status).weak().small());
        }
        if let Some(problem) = &self.settings_problem {
            info_note(ui, Severity::Warning, problem);
        }
        if let Some(updates) = &mut self.updates {
            updates.banner(ui);
        }
        if let Some(warning) = self.sound.status().output_warning {
            info_note(ui, Severity::Warning, warning);
        }
        #[cfg(windows)]
        self.startup_notice(ui);
    }

    fn in_tray(&self) -> bool {
        #[cfg(windows)]
        return self.desktop.as_ref().is_some_and(windows::Desktop::hidden);
        #[cfg(not(windows))]
        false
    }

    fn poll_updates(&mut self, ctx: &egui::Context) {
        let verified = self.updates.as_mut().and_then(updates::Updates::poll);
        #[cfg(windows)]
        if let Some(desktop) = &mut self.desktop {
            desktop.update_tooltip(
                self.updates
                    .as_ref()
                    .and_then(updates::Updates::available_release),
            );
        }
        if let Some(verified) = verified {
            let profile_saved = if self.list[self.current] == self.saved {
                self.store.save(&self.saved).is_ok()
            } else {
                self.commit();
                self.list[self.current] == self.saved
            };
            let saved = profile_saved
                && self.settings_problem.is_none()
                && self.store.save_settings(&self.settings).is_ok();
            if let Some(updates) = &mut self.updates {
                updates.queue_install(
                    verified,
                    saved,
                    &mut self.install_on_exit.lock().unwrap(),
                    ctx,
                );
            }
        }
    }

    fn notice_edits(&mut self, before: &[Profile]) {
        for old in before {
            let Some(i) = self.list.iter().position(|p| p.name == old.name) else {
                continue;
            };
            if self.list[i] == *old {
                continue;
            }
            if i == self.current {
                self.changed_at = Some(Instant::now());
                self.push();
            } else if let Err(e) = self.store.save(&self.list[i]) {
                self.say(format!("Not saved. {e}"), true);
            }
        }
    }
}
