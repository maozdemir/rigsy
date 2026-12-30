use eframe::egui;
use egui::{Id, ThemePreference, Ui};

use super::{icons::Icon, palette::Palette, parts::*, typography as ty};

/// Hidden demo entry point. This app owns sample values only.
pub struct Gallery {
    dpi: i32,
    old_dpi: i32,
    slider: SliderValue,
    undo: ChangedRow,
    report_rate: u16,
    appearance: ThemePreference,
    lights: bool,
    sound: bool,
    more: bool,
    reduced_motion: bool,
    selected: usize,
    nav: NavMotion,
    dismissed: [bool; 3],
    message: String,
}

impl Gallery {
    pub fn new(ctx: &egui::Context, theme: ThemePreference) -> Self {
        super::install(ctx);
        ctx.set_theme(theme);
        Self {
            dpi: 1600,
            old_dpi: 1200,
            slider: SliderValue::default(),
            undo: ChangedRow::default(),
            report_rate: 1000,
            appearance: theme,
            lights: true,
            sound: false,
            more: true,
            reduced_motion: false,
            selected: 0,
            nav: NavMotion::default(),
            dismissed: [false; 3],
            message: String::new(),
        }
    }

    fn home(&mut self, ui: &mut Ui) {
        page_header(ui, "Home", |ui| {
            if main_button(ui, "New profile").clicked() {
                self.message = "New profile selected".into();
            }
            if icon_button(ui, Icon::More, "More actions").clicked() {
                self.message = "More actions selected".into();
            }
        });
        section_heading(ui, "Devices");
        if device_panel(
            ui,
            "Pulsefire Dart Wireless",
            Icon::Mouse,
            DeviceStatus::Battery(Battery {
                percent: 82,
                charging: true,
            }),
            |controls| {
                controls.add(|ui| switch(ui, "Mouse lighting", &mut self.lights));
                controls.add(|ui| button(ui, "Sensitivity"));
                controls.add(|ui| button(ui, "On-board memory"));
            },
        ) {
            self.message = "Pulsefire Dart Wireless selected".into();
        }
        if device_panel(
            ui,
            "QuadCast S",
            Icon::Microphone,
            DeviceStatus::Usb,
            |controls| {
                controls.add(|ui| switch(ui, "Microphone monitoring", &mut self.sound));
            },
        ) {
            self.message = "QuadCast S selected".into();
        }
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
    }

    fn settings(&mut self, ui: &mut Ui) {
        section_heading(ui, "Sensitivity");
        let dpi_row = ui.make_persistent_id("dpi");
        let now = ui.input(|input| input.time);
        setting_row(
            ui,
            Row {
                title: "Pointer speed",
                icon: Some(Icon::Mouse),
                description: Some("Set how far the pointer moves when you move the mouse."),
                disabled_reason: None,
            },
            |ui| {
                if self.undo.show(ui, dpi_row, now) {
                    self.dpi = self.old_dpi;
                }
                if let Some(value) =
                    slider(ui, "Pointer speed", self.dpi, 200..=3200, &mut self.slider)
                {
                    self.old_dpi = std::mem::replace(&mut self.dpi, value);
                    self.undo.record(dpi_row, self.old_dpi.to_string(), now);
                }
            },
        );
        setting_row(
            ui,
            Row {
                title: "Report rate",
                description: Some("How often the mouse sends its position."),
                ..Row::new("Report rate")
            },
            |ui| {
                drop_down(
                    ui,
                    "Report rate",
                    &mut self.report_rate,
                    &[(125, "125 Hz"), (500, "500 Hz"), (1000, "1000 Hz")],
                );
            },
        );
        expander(
            ui,
            "On-board memory",
            Some(Icon::Memory),
            &mut self.more,
            |ui| {
                setting_row(
                    ui,
                    Row {
                        disabled_reason: Some(
                            "Connect the mouse by USB to save to on-board memory.",
                        ),
                        ..Row::new("Save to mouse")
                    },
                    |ui| button(ui, "Save"),
                );
            },
        );
        section_heading(ui, "Appearance");
        setting_row(ui, Row::new("Theme"), |ui| {
            let choices = [
                (ThemePreference::System, "Follow system"),
                (ThemePreference::Light, "Light"),
                (ThemePreference::Dark, "Dark"),
            ];
            if drop_down(ui, "Theme", &mut self.appearance, &choices).changed() {
                ui.ctx().set_theme(self.appearance);
            }
        });
        setting_row(ui, Row::new("Reduce motion"), |ui| {
            switch(ui, "Reduce motion", &mut self.reduced_motion);
        });
    }

    fn notices(&mut self, ui: &mut Ui) {
        section_heading(ui, "Device messages");
        for (index, (severity, text, action)) in [
            (
                Severity::Info,
                "The active profile is saved on this computer.",
                None,
            ),
            (
                Severity::Warning,
                "The mouse battery is low.",
                Some("Battery"),
            ),
            (
                Severity::Error,
                "Rigsy could not save to on-board memory.",
                Some("Try again"),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if !self.dismissed[index] {
                let result = info_bar(ui, severity, text, action);
                self.dismissed[index] = result.dismissed;
                if result.action {
                    self.message = format!("{} selected", action.unwrap_or_default());
                }
            }
        }
        if button(ui, "Show messages").clicked() {
            self.dismissed.fill(false);
        }
        ui.horizontal_wrapped(|ui| {
            battery_sign(
                ui,
                Battery {
                    percent: 19,
                    charging: false,
                },
            );
            connection_text(ui, Connection::Wireless);
            connection_text(ui, Connection::Disconnected);
            ui.label(ty::strong("1600 DPI", ty::LARGE_VALUE));
        });
    }
}

impl Gallery {
    pub(super) fn show(&mut self, ui: &mut Ui) {
        let navigation_width = if ui.available_width() < 600.0 {
            152.0
        } else {
            200.0
        };
        egui::Panel::left("gallery-navigation")
            .exact_size(navigation_width)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(Palette::of(ui).nav).inner_margin(8))
            .show(ui, |ui| {
                navigation(
                    ui,
                    Id::unique("main"),
                    &nav_items(),
                    &mut self.selected,
                    &mut self.nav,
                    self.reduced_motion,
                );
            });
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    self.home(ui);
                    self.settings(ui);
                    self.notices(ui);
                    samples(ui);
                });
        });
    }
}

impl eframe::App for Gallery {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.show(ui);
    }
}

fn nav_items() -> [NavItem<'static>; 3] {
    [
        NavItem {
            name: "Home",
            icon: Icon::Home,
            status: "",
        },
        NavItem {
            name: "Devices",
            icon: Icon::Keyboard,
            status: "2",
        },
        NavItem {
            name: "Profiles",
            icon: Icon::Profiles,
            status: "Default",
        },
    ]
}

fn samples(ui: &mut Ui) {
    section_heading(ui, "Control states");
    for (label, state) in [
        ("Rest", State::Rest),
        ("Hover", State::Hover),
        ("Pressed", State::Pressed),
        ("Keyboard focus", State::Focused),
        ("Disabled", State::Disabled),
    ] {
        ui.push_id(label, |ui| {
            section_heading(ui, label);
            preview(ui, state, |ui| {
                ui.horizontal_wrapped(|ui| {
                    button(ui, "Rename");
                    main_button(ui, "Apply");
                    dangerous_button(ui, "Delete profile");
                    icon_button(ui, Icon::Undo, "Undo");
                    switch(ui, "Lighting enabled", &mut true);
                    switch(ui, "Microphone monitoring", &mut false);
                    drop_down(ui, "Lighting effect", &mut 0, &[(0, "Wave"), (1, "Ripple")]);
                    segmented(ui, "Playback", &mut 0, &[(0, "Once"), (1, "Repeat")]);
                });
                setting_row(
                    ui,
                    Row {
                        description: Some("Set the brightness of the device lighting."),
                        disabled_reason: (state == State::Disabled)
                            .then_some("Connect the keyboard to change its lighting."),
                        ..Row::new("Brightness")
                    },
                    |ui| {
                        let mut changed = ChangedRow::default();
                        let id = Id::unique("brightness");
                        changed.record(id, "80", 0.0);
                        changed.show(ui, id, 0.0);
                        slider(ui, "Brightness", 60, 0..=100, &mut SliderValue::default());
                    },
                );
                expander(ui, "Equaliser", Some(Icon::Sound), &mut false, |_| {});
                device_panel(
                    ui,
                    "Alloy Origins",
                    Icon::Keyboard,
                    DeviceStatus::Usb,
                    |controls| {
                        controls.add(|ui| button(ui, "Lighting"));
                    },
                );
                info_bar(
                    ui,
                    Severity::Info,
                    "The Default profile is active.",
                    Some("Profiles"),
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(200.0, 36.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        navigation(
                            ui,
                            Id::unique("sample-navigation"),
                            &nav_items()[..1],
                            &mut 0,
                            &mut NavMotion::default(),
                            true,
                        );
                    },
                );
            });
        });
    }
    section_heading(ui, "Icons");
    ui.horizontal_wrapped(|ui| {
        for (icon, name) in Icon::ALL.into_iter().chain([(Icon::More, "More")]) {
            icon_button(ui, icon, name);
        }
    });
}
