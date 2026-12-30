use super::*;

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        self.macro_ui.capture(input);
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Ctrl+Shift+Z has to be tried first: Ctrl+Z also matches it.
        let redo = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z);
        let undo = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Z);
        if !ctx.egui_wants_keyboard_input() {
            if ctx.input_mut(|i| i.consume_shortcut(&redo)) {
                self.step_history(false);
            } else if ctx.input_mut(|i| i.consume_shortcut(&undo)) {
                self.step_history(true);
            }
        }
        if self.notice.as_ref().is_some_and(|(_, bad, t)| t.elapsed().as_secs() >= if *bad { 12 } else { 4 }) {
            self.notice = None;
        }
        let devices = self.manager.devices();
        self.running.wanted.store(
            self.settings.follow_apps || matches!(self.view, View::Profiles)
                || devices.iter().any(|d| !d.simulated && d.model.has_logitech_battery()),
            Ordering::Relaxed,
        );
        self.follow();

        let shown = self.device.as_ref().and_then(|id| devices.iter().find(|d| d.id == *id)).cloned();
        let shown = shown.or_else(|| {
            let first = devices.first().cloned()?;
            self.open(&first);
            Some(first)
        });
        let mut act = None;

        egui::Panel::left("rail")
            .exact_size(244.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(CHASSIS).inner_margin(14))
            .show(ui, |ui| self.rail(ui, &devices));
        egui::Panel::top("bar")
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::symmetric(22, 9)))
            .show(ui, |ui| {
                self.top_bar(ui);
                if let Some(updates) = &mut self.profiles_ui.updates {
                    updates.banner(ui);
                }
                if let Some(warning) = self.sound.status().output_warning {
                    ui.colored_label(WARN, warning);
                }
            });
        // The bar can switch or undo; everything after this is an edit.
        let before = match self.view {
            View::Device => vec![self.list[self.current].clone()],
            View::Profiles => self.list.clone(),
        };
        let settings = self.settings.clone();
        egui::CentralPanel::default().frame(egui::Frame::new().fill(PANEL)).show(ui, |ui| match self.view {
            View::Profiles => {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    egui::Frame::new().inner_margin(22).show(ui, |ui| {
                        let running = self.running.names.lock().unwrap().clone();
                        act = profiles::show(
                            ui, &mut self.profiles_ui, &mut self.list, self.current, &mut self.settings,
                            &running, &self.store,
                        );
                    });
                });
            }
            View::Device => match &shown {
                Some(d) => self.device_page(ui, d),
                None => self.empty(ui),
            },
        });

        self.notice_edits(&before);
        if self.settings != settings {
            self.keep_settings();
            if !self.settings.follow_apps && self.list[self.current].name != self.chosen {
                if let Some(i) = self.list.iter().position(|p| p.name == self.chosen) {
                    self.switch(i);
                }
            }
        }
        if self.changed_at.is_some_and(|t| t.elapsed() > Duration::from_millis(600))
            && !ctx.input(|i| i.pointer.any_down())
        {
            self.commit();
        }
        if let Some(a) = act {
            self.handle(a);
        }
        if !ctx.input(|i| i.viewport().close_requested()) {
            let verified = self.profiles_ui.updates.as_mut().and_then(updates::Updates::poll);
            if let Some(verified) = verified {
                let profile_saved = if self.list[self.current] == self.saved {
                    self.store.save(&self.saved).is_ok()
                } else {
                    self.commit();
                    self.list[self.current] == self.saved
                };
                let saved = profile_saved && self.store.save_settings(&self.settings).is_ok();
                if let Some(updates) = &mut self.profiles_ui.updates {
                    updates.queue_install(verified, saved, &mut self.install_on_exit.lock().unwrap(), &ctx);
                }
            }
        }

        // Lights animate at the hardware's frame rate; otherwise just keep
        // battery levels and hot-plugging fresh.
        let moving = matches!(self.view, View::Device)
            && shown.as_ref().is_some_and(|d| !d.status().frame.is_empty())
            && ctx.input(|i| i.focused);
        let busy = moving || self.changed_at.is_some() || !self.manager.ready();
        ctx.request_repaint_after(Duration::from_millis(if busy { 33 } else { 500 }));
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.profiles_ui.updates = None;
        self.commit();
        self.sound.restore(&self.saved, Duration::from_millis(750));
        self.manager.shutdown();
        self.sound.request_stop();
    }
}

impl App {
    /// Reacts to whatever this frame's widgets changed. `before` holds the
    /// profiles that were on screen.
    fn notice_edits(&mut self, before: &[Profile]) {
        for old in before {
            let Some(i) = self.list.iter().position(|p| p.name == old.name) else { continue };
            if self.list[i] == *old {
                continue;
            }
            if i == self.current {
                self.changed_at = Some(Instant::now());
                self.push();
            } else if let Err(e) = self.store.save(&self.list[i]) {
                // Only the app list of an idle profile can change.
                self.say(format!("Not saved. {e}"), true);
            }
        }
    }
}

