use crate::{ui::parts::*, App};
use eframe::egui::{self, Ui};
use rigsy_core::profile::OnClose;

impl App {
    pub(super) fn windows_settings(&mut self, ui: &mut Ui) {
        let Some(desktop) = &mut self.desktop else {
            return;
        };
        desktop.refresh_startup();
        let enabled = desktop.startup.enabled();
        let row = Row {
            description: desktop
                .startup
                .disabled_by_windows()
                .then_some("Turned off in Windows settings"),
            disabled_reason: (!desktop.startup.available())
                .then_some("Startup settings are unavailable."),
            ..Row::new("Launch at startup")
        };
        let next = self.settings_edits.setting(
            ui,
            row,
            enabled,
            |ui, value| switch_value(ui, "Launch at startup", value),
            on_off,
        );
        if next != enabled {
            self.change_startup(next);
        }
        let choices = [OnClose::Ask, OnClose::Tray, OnClose::Quit]
            .map(|choice| (choice, close_label(choice)));
        self.settings.on_close = self.settings_edits.setting(
            ui,
            Row::new("When you close the window"),
            self.settings.on_close,
            |ui, value| {
                drop_down(ui, "When you close the window", value, &choices);
            },
            |value| close_label(*value).into(),
        );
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
        let Some(desktop) = self.desktop.as_mut().filter(|d| d.startup.notice) else {
            return;
        };
        let result = info_bar(
            ui,
            Severity::Info,
            "Rigsy now starts with Windows",
            Some("Turn off"),
        );
        if result.dismissed {
            desktop.startup.notice = false;
        }
        if result.action {
            self.change_startup(false);
        }
    }

    pub(super) fn close_question(&mut self, ctx: &egui::Context) {
        let Some(desktop) = self.desktop.as_ref().filter(|desktop| desktop.asking) else {
            return;
        };
        let response = egui::Modal::new(egui::Id::unique("rigsy_keep_running"))
            .show(ctx, |ui| close_prompt(ui, desktop.tray_ready()));
        if let Some(answer) = response.inner.filter(|answer| *answer != OnClose::Ask) {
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
        } else if response.inner.is_some() || response.should_close() {
            if let Some(desktop) = &mut self.desktop {
                desktop.asking = false;
            }
        }
    }
}

fn close_prompt(ui: &mut Ui, tray_ready: bool) -> Option<OnClose> {
    ui.heading("Keep Rigsy running when you close the window?");
    ui.label("You can change this in Settings.");
    if !tray_ready {
        info_note(ui, Severity::Warning, "The tray icon is unavailable.");
    }
    ui.horizontal(|ui| {
        let keep = ui
            .add_enabled_ui(tray_ready, |ui| main_button(ui, "Keep in tray"))
            .inner
            .clicked();
        let quit = button(ui, "Quit").clicked();
        let cancel = button(ui, "Cancel").clicked();
        if keep {
            Some(OnClose::Tray)
        } else if quit {
            Some(OnClose::Quit)
        } else if cancel {
            Some(OnClose::Ask)
        } else {
            None
        }
    })
    .inner
}

fn close_label(choice: OnClose) -> &'static str {
    match choice {
        OnClose::Ask => "Ask",
        OnClose::Tray => "Keep in tray",
        OnClose::Quit => "Quit",
    }
}
