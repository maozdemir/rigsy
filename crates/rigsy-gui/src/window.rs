use super::*;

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
        let hidden = self.in_tray();
        let background = hidden || ctx.input(|i| i.viewport().visible() == Some(false));
        // The mouse page says when G HUB runs too; nobody sees that in the tray.
        let logitech = || self.manager.devices().iter().any(|d| !d.simulated && d.model.has_logitech_battery());
        let shown = !background && (matches!(self.view, View::Profiles) || logitech());
        self.running.watch(self.settings.follow_apps || shown);
        self.follow();
        if self.changed_at.is_some_and(|t| t.elapsed() > Duration::from_millis(600))
            && (background || !ctx.input(|i| i.pointer.any_down()))
        {
            self.commit();
        }
        self.poll_updates(ctx);
        if background {
            // On Windows eframe drives App::logic directly for an invisible,
            // iconic HWND. The UI and renderer can stay asleep.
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
                if let Some(problem) = &self.settings_problem {
                    ui.colored_label(WARN, problem);
                }
                if let Some(updates) = &mut self.profiles_ui.updates {
                    updates.banner(ui);
                }
                if let Some(warning) = self.sound.status().output_warning {
                    ui.colored_label(WARN, warning);
                }
                #[cfg(windows)]
                self.startup_notice(ui);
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
                        self.general(ui);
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
        if let Some(a) = act {
            self.handle(a);
        }
        #[cfg(windows)]
        self.close_question(&ctx);

        // Lights animate at the hardware's frame rate; otherwise just keep
        // battery levels and hot-plugging fresh.
        let moving = matches!(self.view, View::Device)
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
    fn in_tray(&self) -> bool {
        #[cfg(windows)]
        return self.desktop.as_ref().is_some_and(windows::Desktop::hidden);
        #[cfg(not(windows))]
        false
    }

    fn poll_updates(&mut self, ctx: &egui::Context) {
        let verified = self.profiles_ui.updates.as_mut().and_then(updates::Updates::poll);
        #[cfg(windows)]
        if let Some(desktop) = &mut self.desktop {
            desktop.update_tooltip(self.profiles_ui.updates.as_ref().and_then(updates::Updates::available_release));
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
            if let Some(updates) = &mut self.profiles_ui.updates {
                updates.queue_install(verified, saved, &mut self.install_on_exit.lock().unwrap(), ctx);
            }
        }
    }

    fn general(&mut self, ui: &mut Ui) {
        ui.heading("General");
        #[cfg(windows)]
        self.windows_settings(ui);
        if let Some(updates) = &mut self.profiles_ui.updates {
            updates.settings(ui, &mut self.settings.check_updates);
        }
        pictures::show_toggle(ui, &mut self.settings, self.pictures.unavailable_reason());
        ui.add_space(12.0);
        ui.separator();
        ui.add_space(12.0);
    }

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

