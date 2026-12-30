use super::*;
use crate::ui::parts::*;
use rigsy_core::profile::Theme;

pub(crate) const THEMES: [(Theme, &str); 3] = [
    (Theme::Follow, "Same as Windows"),
    (Theme::Light, "Light"),
    (Theme::Dark, "Dark"),
];

pub(super) fn apply_theme(ctx: &egui::Context, theme: Theme) {
    ctx.set_theme(match theme {
        Theme::Follow => egui::ThemePreference::System,
        Theme::Light => egui::ThemePreference::Light,
        Theme::Dark => egui::ThemePreference::Dark,
    });
}

impl App {
    pub(super) fn settings_page(&mut self, ui: &mut Ui) {
        self.appearance(ui);
        #[cfg(windows)]
        if self.desktop.is_some() {
            section_heading(ui, "Startup and closing");
            self.windows_settings(ui);
        }

        section_heading(ui, "Updates");
        if let Some(updates) = &mut self.updates {
            updates.settings(
                ui,
                &mut self.settings.check_updates,
                &mut self.settings_edits,
            );
        } else {
            ui.weak("Updates are unavailable in demo mode.");
        }

        self.device_and_profile_settings(ui);

        section_heading(ui, "About");
        setting_row(
            ui,
            Row {
                description: Some("Unofficial"),
                ..Row::new("Rigsy")
            },
            |ui| {
                ui.hyperlink_to("Project website", "https://github.com/maozdemir/rigsy");
                ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
            },
        );
        setting_row(ui, Row::new("Licence"), |ui| {
            ui.label(env!("CARGO_PKG_LICENSE"))
        });
    }

    fn appearance(&mut self, ui: &mut Ui) {
        section_heading(ui, "Appearance");
        let theme = self.settings_edits.setting(
            ui,
            Row::new("Theme"),
            self.settings.theme,
            |ui, value| {
                drop_down(ui, "Theme", value, &THEMES);
            },
            |value| {
                THEMES
                    .iter()
                    .find(|(theme, _)| theme == value)
                    .map_or("", |(_, label)| label)
                    .to_string()
            },
        );
        if theme != self.settings.theme {
            apply_theme(ui.ctx(), theme);
            self.settings.theme = theme;
        }
    }

    fn device_and_profile_settings(&mut self, ui: &mut Ui) {
        section_heading(ui, "Device pictures");
        self.settings.device_pictures = self.settings_edits.setting(
            ui,
            Row {
                description: Some("Use pictures from the NGENUITY installed on this PC."),
                disabled_reason: self.pictures.unavailable_reason(),
                ..Row::new("Show device pictures")
            },
            self.settings.device_pictures,
            |ui, value| switch_value(ui, "Show device pictures", value),
            on_off,
        );

        section_heading(ui, "Profiles");
        self.settings.follow_apps = self.settings_edits.setting(
            ui,
            Row {
                description: Some("Uses a different profile while the app runs. To change only a few settings for an app, add it at the top of a device page."),
                ..Row::new("Switch when a listed app is running")
            },
            self.settings.follow_apps,
            |ui, value| switch_value(ui, "Switch when a listed app is running", value),
            on_off,
        );
    }
}
