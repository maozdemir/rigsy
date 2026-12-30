use crate::{theme::soft, widgets::toggle, App};
use eframe::egui::{self, Ui};
use rigsy_core::profile::OnClose;

impl App {
    pub(super) fn windows_settings(&mut self, ui: &mut Ui) {
        let Some(desktop) = &mut self.desktop else {
            return;
        };
        desktop.refresh_startup();
        let mut enabled = desktop.startup.enabled();
        let startup = ui
            .add_enabled_ui(desktop.startup.available(), |ui| {
                toggle(ui, &mut enabled, "Launch at startup")
            })
            .inner;
        if desktop.startup.disabled_by_windows() {
            ui.label(soft("Turned off in Windows settings"));
        }
        if startup.changed() {
            self.change_startup(enabled);
        }
        ui.horizontal(|ui| {
            ui.label("When I press X");
            egui::ComboBox::from_id_salt("on_close")
                .selected_text(close_label(self.settings.on_close))
                .show_ui(ui, |ui| {
                    for choice in [OnClose::Ask, OnClose::Tray, OnClose::Quit] {
                        ui.selectable_value(
                            &mut self.settings.on_close,
                            choice,
                            close_label(choice),
                        );
                    }
                });
        });
    }

    fn change_startup(&mut self, enabled: bool) {
        if let Some(desktop) = &mut self.desktop {
            match desktop.change_startup(&mut self.settings, enabled) {
                Ok(()) => self.keep_settings(),
                Err(e) => self.say(format!("Could not change launch at startup. {e}"), true),
            }
        }
    }

    pub(super) fn startup_notice(&mut self, ui: &mut Ui) {
        let Some(desktop) = &mut self.desktop else {
            return;
        };
        if !desktop.startup.notice {
            return;
        }
        let mut turn_off = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(soft("Rigsy now starts with Windows"));
            turn_off = ui.small_button("Turn off").clicked();
            if ui.small_button("Dismiss").clicked() {
                desktop.startup.notice = false;
            }
        });
        if turn_off {
            self.change_startup(false);
        }
    }

    pub(super) fn close_question(&mut self, ctx: &egui::Context) {
        let Some(desktop) = self.desktop.as_ref().filter(|desktop| desktop.asking) else {
            return;
        };
        let tray_ready = desktop.tray_ready();
        let mut answer = None;
        let mut cancel = false;
        let response = egui::Modal::new(egui::Id::unique("rigsy_keep_running")).show(ctx, |ui| {
            ui.heading("Keep Rigsy running?");
            ui.label(soft("You can change this in Settings."));
            if !tray_ready {
                ui.label("The tray icon is unavailable.");
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(tray_ready, egui::Button::new(close_label(OnClose::Tray)))
                    .clicked()
                {
                    answer = Some(OnClose::Tray);
                }
                if ui.button("Quit").clicked() {
                    answer = Some(OnClose::Quit);
                }
                cancel = ui.button("Cancel").clicked();
            });
        });
        if let Some(answer) = answer {
            let desktop = self
                .desktop
                .as_mut()
                .expect("close question belongs to the desktop");
            if answer == OnClose::Tray && !desktop.hide() {
                return;
            }
            desktop.asking = false;
            self.settings.on_close = answer;
            self.keep_settings();
            if answer == OnClose::Quit {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        } else if cancel || response.should_close() {
            if let Some(desktop) = &mut self.desktop {
                desktop.asking = false;
            }
        }
    }
}

fn close_label(choice: OnClose) -> &'static str {
    match choice {
        OnClose::Ask => "Ask",
        OnClose::Tray => "Keep running in the tray",
        OnClose::Quit => "Quit",
    }
}
