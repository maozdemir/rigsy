use eframe::egui;
use egui::{Id, ThemePreference, Ui};
use rigsy_core::profile::Theme;

use super::{icons::Icon, palette::Palette, parts::*, typography as ty};

/// Hidden demo entry point. This app owns sample values only.
pub struct Gallery {
    dpi: i32,
    old_dpi: i32,
    slider: SliderValue,
    undo: ChangedRow,
    report_rate: u16,
    appearance: Theme,
    lights: bool,
    sound: bool,
    more: bool,
    reduced_motion: bool,
    selected: usize,
    nav: NavMotion,
    dismissed: [bool; 3],
    message: String,
}

pub const PAGE_COUNT: usize = 3;

/// A device-free demo for photographing the shared controls:
/// `--gallery [light|dark] [page]`.
pub fn run(args: impl Iterator<Item = String>) -> anyhow::Result<()> {
    let (mut theme, mut page) = (ThemePreference::System, 1);
    for arg in args {
        match arg.as_str() {
            "light" => theme = ThemePreference::Light,
            "dark" => theme = ThemePreference::Dark,
            number => {
                page = number
                    .parse()
                    .ok()
                    .filter(|page| (1..=PAGE_COUNT).contains(page))
                    .ok_or_else(|| {
                        anyhow::anyhow!("gallery page must be from 1 to {}", PAGE_COUNT)
                    })?;
            }
        }
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Rigsy")
            .with_icon(crate::icon())
            .with_inner_size([1180.0, 800.0])
            .with_min_inner_size([420.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "rigsy-gallery",
        options,
        Box::new(move |cc| Ok(Box::new(Gallery::new(&cc.egui_ctx, theme, page)))),
    )
    .map_err(|e| anyhow::anyhow!("could not open a window: {e}"))
}
impl Gallery {
    pub fn new(ctx: &egui::Context, theme: ThemePreference, page: usize) -> Self {
        super::install(ctx);
        ctx.set_theme(theme);
        Self {
            dpi: 1600,
            old_dpi: 1200,
            slider: SliderValue::default(),
            undo: ChangedRow::default(),
            report_rate: 1000,
            appearance: match theme {
                ThemePreference::System => Theme::Follow,
                ThemePreference::Light => Theme::Light,
                ThemePreference::Dark => Theme::Dark,
            },
            lights: true,
            sound: false,
            more: true,
            reduced_motion: false,
            selected: page - 1,
            nav: NavMotion::default(),
            dismissed: [false; 3],
            message: String::new(),
        }
    }

    fn home(&mut self, ui: &mut Ui) {
        page_header(ui, "Home", crate::window::HEADER_ACTIONS_WIDTH, |ui| {
            crate::window::header_controls(ui, &[(0, "Default")], &mut 0, false, false);
        });
        section_heading(ui, "Devices");
        let panels = devices();
        if let Some(opened) = device_grid(ui, &panels, |index, controls| {
            if index == 0 {
                controls.add(Row::new("Lighting"), |ui| {
                    switch(ui, "Lighting", &mut self.lights)
                });
                controls.add(Row::new("DPI"), |ui| ui.label(format!("{}", self.dpi)));
            } else {
                controls.add(Row::new("Hear own voice"), |ui| {
                    switch(ui, "Hear own voice", &mut self.sound)
                });
            }
        }) {
            self.message = format!("{} selected", panels[opened].name);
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
                setting: None,
                title: "Pointer speed",
                icon: Some(Icon::Mouse),
                description: Some("Set how far the pointer moves when you move the mouse."),
                disabled_reason: None,
            },
            |ui| {
                if let Some(value) =
                    slider(ui, "Pointer speed", self.dpi, 200..=3200, &mut self.slider)
                {
                    self.old_dpi = std::mem::replace(&mut self.dpi, value);
                    self.undo.record(dpi_row, self.old_dpi.to_string(), now);
                }
            },
        );
        if self.undo.previous(dpi_row, now).is_some() && self.undo.show(ui, dpi_row, now) {
            self.dpi = self.old_dpi;
        }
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
    }

    fn appearance(&mut self, ui: &mut Ui) {
        page_header(ui, "Appearance", 0.0, |_| {});
        section_heading(ui, "Theme and motion");
        setting_row(ui, Row::new("Theme"), |ui| {
            let choices = crate::settings_page::THEMES;
            if drop_down(ui, "Theme", &mut self.appearance, &choices).changed() {
                ui.ctx().set_theme(match self.appearance {
                    Theme::Follow => ThemePreference::System,
                    Theme::Light => ThemePreference::Light,
                    Theme::Dark => ThemePreference::Dark,
                });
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
                Severity::Warning,
                "The device is off or out of range.",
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
            ui.label(ty::strong("1600 DPI", ty::LARGE_VALUE));
        });
    }
}

impl Gallery {
    pub(super) fn show(&mut self, ui: &mut Ui) -> (f32, f32) {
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
        let side = if ui.available_width() < 640.0 { 12 } else { 24 };
        egui::CentralPanel::default()
            .frame(
                egui::Frame::central_panel(ui.style())
                    .inner_margin(egui::Margin::symmetric(side, 8)),
            )
            .show(ui, |ui| {
                let page = egui::ScrollArea::vertical()
                    .id_salt(self.selected)
                    .auto_shrink(false)
                    .show(ui, |ui| match self.selected {
                        0 => {
                            self.home(ui);
                            self.settings(ui);
                        }
                        1 => {
                            self.appearance(ui);
                            self.notices(ui);
                            icons(ui);
                        }
                        _ => samples(ui),
                    });
                (page.content_size.y, page.inner_rect.height())
            })
            .inner
    }
}

impl eframe::App for Gallery {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.show(ui);
    }
}

fn devices() -> [DevicePanel<'static>; 2] {
    [
        DevicePanel {
            name: "Pulsefire Dart Wireless",
            icon: Icon::Mouse,
            status: DeviceStatus::Battery(Battery {
                percent: 82,
                charging: true,
            }),
        },
        DevicePanel {
            name: "QuadCast S",
            icon: Icon::Microphone,
            status: DeviceStatus::Usb,
        },
    ]
}

fn nav_items() -> [NavItem<'static>; PAGE_COUNT] {
    [
        NavItem {
            name: "Home",
            icon: Icon::Home,
            status: "",
        },
        NavItem {
            name: "Appearance",
            icon: Icon::Settings,
            status: "",
        },
        NavItem {
            name: "Control states",
            icon: Icon::Keyboard,
            status: "",
        },
    ]
}

fn samples(ui: &mut Ui) {
    page_header(ui, "Control states", 0.0, |_| {});
    for (label, state) in [
        ("Rest", State::Rest),
        ("Hover", State::Hover),
        ("Pressed", State::Pressed),
        ("Keyboard focus", State::Focused),
        ("Disabled", State::Disabled),
    ] {
        ui.push_id(label, |ui| {
            ui.add_space(8.0);
            ui.label(ty::strong(label, ty::SECTION));
            preview(ui, state, |ui| {
                ui.horizontal_wrapped(|ui| {
                    button(ui, "Rename");
                    main_button(ui, "Apply");
                    dangerous_button(ui, "Delete profile");
                    icon_button(ui, Icon::Undo, "Undo");
                    ui.label("Lighting");
                    switch(ui, "Lighting", &mut true);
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
                        slider(ui, "Brightness", 60, 0..=100, &mut SliderValue::default());
                    },
                );
            });
        });
    }
}

fn icons(ui: &mut Ui) {
    section_heading(ui, "Icons");
    ui.horizontal_wrapped(|ui| {
        for (icon, name) in Icon::ALL.into_iter().chain([(Icon::More, "More")]) {
            icon_button(ui, icon, name);
        }
    });
}
