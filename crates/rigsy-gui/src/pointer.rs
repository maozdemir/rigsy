//! Mouse sensitivity, button assignments, macros and on-board memory.

mod buttons;
mod macros;
mod memory;

pub use buttons::buttons;
pub use macros::{macros, MacroEdit, MacroUi};
pub use memory::onboard;

use eframe::egui::{DragValue, Ui};
use rigsy_core::{
    apps::Setting,
    manager::Status,
    profile::{DeviceConfig, Pointer, PointerFields},
    protocol::dart::{PollRate, DPI_MAX, DPI_MIN, DPI_STEP},
};

use crate::ui::parts::{
    button,
    device_controls::{colour_well, edit_on_release, name_control, number, setting, wide_setting},
    drop_down, main_button, section_heading, setting_row, slider_rail, switch, Row, SliderRail,
};

pub fn sensitivity(ui: &mut Ui, c: &mut DeviceConfig, st: &Status, wireless: bool) {
    section_heading(ui, "Sensitivity");
    let Some(pointer) = &mut c.pointer else {
        if setting_row(
            ui,
            Row {
                description: Some("The mouse is using its stored DPI and polling rate."),
                ..Row::new("Mouse settings").for_setting(Setting::Dpi)
            },
            |ui| main_button(ui, "Set DPI").clicked(),
        ) {
            c.pointer = Some(stored_pointer(st));
            c.pointer_fields = Some(PointerFields { dpi: true, ..Default::default() });
        }
        return;
    };
    let before = pointer.clone();
    let on = pointer.stages.iter().filter(|stage| stage.enabled).count();
    crate::ui::parts::own_setting_row(ui, Setting::Dpi, |ui| {
        for index in 0..pointer.stages.len() {
            ui.push_id(index, |ui| stage(ui, pointer, index, on));
        }
    });
    polling(ui, pointer, wireless);
    if setting(
        ui,
        "Stored settings",
        "Stop setting DPI and polling rate in this profile.",
        |ui| button(ui, "Leave to mouse").clicked(),
    ) {
        c.pointer = None;
        c.pointer_fields = None;
    } else {
        let edited = PointerFields {
            dpi: pointer.stages != before.stages || pointer.active_stage != before.active_stage,
            poll_rate: pointer.poll_rate != before.poll_rate,
            low_battery_warning: pointer.low_battery_warning != before.low_battery_warning,
        };
        c.mark_pointer_fields(edited);
    }
}

fn stored_pointer(st: &Status) -> Pointer {
    let mut p = Pointer::default();
    if let Some(stored) = st.stored_stages {
        for (s, (dpi, color)) in p.stages.iter_mut().zip(stored) {
            (s.dpi, s.color, s.enabled) = (dpi.clamp(DPI_MIN, DPI_MAX), color, true);
        }
    }
    if let Some(active) = st.active_stage {
        p.active_stage = usize::from(active);
    }
    p
}

fn stage(ui: &mut Ui, pointer: &mut Pointer, index: usize, on: usize) {
    let name = format!("DPI stage {}", index + 1);
    let active = pointer.active_stage == index;
    let stage = &mut pointer.stages[index];
    let lock = active || stage.enabled && on == 1;
    let description = if active {
        "In use. The active stage stays on."
    } else if lock {
        "At least one stage must stay on."
    } else if stage.enabled {
        "The DPI button cycles through enabled stages."
    } else {
        "Turn on this stage to change its DPI or colour."
    };
    let use_stage = wide_setting(
        ui,
        Row {
            description: Some(description),
            ..Row::new(&name)
        },
        |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!lock, |ui| switch(ui, &name, &mut stage.enabled));
                ui.add_enabled_ui(stage.enabled, |ui| {
                    colour_well(ui, &mut stage.color, &format!("{name} colour"));
                    stage.dpi =
                        stage_dpi(ui, stage.dpi, &format!("{name} value")).unwrap_or(stage.dpi);
                    ui.label("DPI");
                    ui.add_enabled_ui(!active, |ui| {
                        button(ui, if active { "In use" } else { "Use stage" }).clicked()
                    })
                    .inner
                })
                .inner
            })
            .inner
        },
    );
    if use_stage {
        pointer.active_stage = index;
    }
}

fn stage_dpi(ui: &mut Ui, saved: u16, name: &str) -> Option<u16> {
    let bounds = f64::from(DPI_MIN)..=f64::from(DPI_MAX);
    edit_on_release(ui, name, f64::from(saved), |ui, value| {
        let width = (ui.available_width() - 178.0).clamp(36.0, 155.0);
        let rail = slider_rail(
            ui,
            SliderRail::Logarithmic(width),
            value,
            bounds.clone(),
            f64::from(DPI_STEP),
        );
        name_control(ui, &rail, name);
        let field = ui.add(
            DragValue::new(value)
                .range(bounds)
                .clamp_existing_to_range(false)
                .speed(f64::from(DPI_STEP))
                .max_decimals(0)
                .update_while_editing(false),
        );
        name_control(ui, &field, &format!("{name} value"));
        (
            rail.changed() || field.changed(),
            rail.is_pointer_button_down_on() || field.dragged(),
        )
    })
    .map(|dpi| ((dpi / f64::from(DPI_STEP)).round() as u16 * DPI_STEP).clamp(DPI_MIN, DPI_MAX))
}

fn polling(ui: &mut Ui, pointer: &mut Pointer, wireless: bool) {
    let description = if wireless {
        "Set how often the mouse reports. Lower rates save battery."
    } else {
        "Set how often the mouse reports to the PC."
    };
    setting_row(
        ui,
        Row {
            description: Some(description),
            ..Row::new("Polling rate").for_setting(Setting::PollRate)
        },
        |ui| {
            let labels = PollRate::ALL.map(|rate| (rate, format!("{} Hz", rate.hz())));
            let options = labels
                .each_ref()
                .map(|(rate, label)| (*rate, label.as_str()));
            drop_down(ui, "Polling rate", &mut pointer.poll_rate, &options);
        },
    );
    if wireless {
        let value = setting_row(
            ui,
            Row {
                description: Some("Show the warning light below this charge level."),
                ..Row::new("Low battery light").for_setting(Setting::LowBatteryWarning)
            },
            |ui| {
                number(
                    ui,
                    "Low battery light",
                    f32::from(pointer.low_battery_warning),
                    5.0..=25.0,
                    1.0,
                    "%",
                )
            },
        );
        if let Some(value) = value {
            pointer.low_battery_warning = value as u8;
        }
    }
}
#[test]
fn opening_pointer_preserves_an_off_step_dpi() {
    let ctx = eframe::egui::Context::default();
    let mut result = None;
    ctx.run_ui(eframe::egui::RawInput::default(), |ui| {
        result = stage_dpi(ui, 1234, "Stage 1");
    }).textures_delta.clear();
    assert_eq!(result, None);
}
