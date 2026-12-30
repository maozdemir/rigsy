use super::*;
#[cfg(test)]
pub(crate) mod tests;
use crate::{
    lighting::{default_lights, lights_on, turn_on_lights},
    ui::{icons::Icon, parts::*},
};
use rigsy_core::{
    apps::Setting,
    engine,
    layout::Body,
    profile::Pointer,
    protocol::{
        dart::{DPI_MAX, DPI_MIN, DPI_STEP},
        hidpp::DpiValue,
        Protocol,
    },
};

impl App {
    pub(super) fn home(&mut self, ui: &mut Ui, devices: &[Arc<Device>]) {
        let connected: Vec<_> = devices
            .iter()
            .map(|d| (d, d.status()))
            .filter(|(_, status)| status.link == Link::Ready)
            .collect();
        if connected.is_empty() {
            if devices.is_empty() {
                self.empty(ui);
            } else {
                info_note(
                    ui,
                    Severity::Info,
                    "No devices are ready. The device list shows their status.",
                );
            }
            return;
        }
        let panels: Vec<_> = connected
            .iter()
            .map(|(d, st)| DevicePanel {
                name: d.name(),
                icon: device_icon(d),
                status: st.battery.map_or(DeviceStatus::Connected, |percent| {
                    DeviceStatus::Battery(Battery {
                        percent,
                        charging: st.charging == Some(true),
                    })
                }),
            })
            .collect();
        let sound = self.sound.status();
        let before = self.selected_profile();
        let selected = device_grid(ui, &panels, |index, controls| {
            let (device, status) = &connected[index];
            let mut config = before.devices.get(&device.id).cloned().unwrap_or_default();
            let action = controls.with_ui(|ui| {
                self.scope_rows(ui, &device.id, |app, ui| {
                    QuickControls::show(ui, |controls| controls.with_id((&before.name, &device.id), |controls| {
                        quick_controls(controls, &mut app.home_edits, &mut config, device, status, &sound);
                    }));
                }).1
            });
            let changed = before.devices.get(&device.id)
                .map_or(config != DeviceConfig::default(), |old| *old != config);
            if changed || action.is_some() {
                let mut edited = before.clone();
                if changed {
                    put_config(&mut edited, &device.id, config);
                }
                self.edit_scoped(&device.id, status, &before, edited, action);
            }
        });
        if let Some(index) = selected {
            self.open(connected[index].0);
        }
    }

    pub(super) fn empty(&self, ui: &mut Ui) {
        let (label, detail) = if !self.manager.ready() {
            (
                "Looking for devices",
                "Connected devices appear here in a few seconds.",
            )
        } else {
            ("Plug in a HyperX or Logitech device", "Run rigsy models to see the supported keyboards, mice, headsets, microphones and lit mouse mats.")
        };
        info_note(ui, Severity::Info, label);
        ui.label(detail);
        if self.manager.ready() {
            ui.label("To look around without hardware, use demo mode.");
            ui.add(
                egui::Label::new(egui::RichText::new("rigsy-gui --demo").monospace())
                    .selectable(true),
            );
        }
    }
}

pub(super) fn put_config(profile: &mut Profile, id: &str, config: DeviceConfig) {
    if config == DeviceConfig::default() {
        profile.devices.remove(id);
    } else {
        profile.devices.insert(id.into(), config);
    }
}

pub(super) fn device_icon(d: &Device) -> Icon {
    match d.model.layout().body {
        Body::Keyboard => Icon::Keyboard,
        Body::Mouse => Icon::Mouse,
        Body::Mat => Icon::MouseMat,
        Body::Microphone => Icon::Microphone,
        Body::Headset => Icon::Headset,
    }
}

pub(super) fn battery_low(st: &Status) -> bool {
    st.link == Link::Ready && (st.low_battery || st.battery.is_some_and(|percent| percent <= 15))
}

mod audio;
use audio::quick_audio;

fn quick_controls(
    rows: &mut QuickControls<'_>,
    edits: &mut RowEdit,
    config: &mut DeviceConfig,
    d: &Device,
    st: &Status,
    sound: &engine::Status,
) {
    let mut remaining = 3;
    if d.model.has_live_pointer() {
        live_dpi(rows, edits, config, st);
        remaining -= 1;
        if crate::live_pointer::quick_rate(rows, edits, config, &st.live_pointer) {
            remaining -= 1;
        }
    } else if d.model.has_pointer_settings() {
        stage_dpi(rows, edits, config, st);
        remaining -= 1;
    }
    if d.model.has_audio() {
        remaining -= quick_audio(rows, edits, config, d, st, sound, remaining);
    }
    if d.model.has_lights() && remaining >= 2 {
        quick_lights(rows, edits, config);
    }
}

fn quick_lights(rows: &mut QuickControls<'_>, edits: &mut RowEdit, config: &mut DeviceConfig) {
    rows.edit(
        edits,
        Row::new("Lighting").for_setting(Setting::Lighting),
        &mut config.lighting,
        toggle_lights,
        light_label,
    );
    let edit = |ui: &mut Ui, value: &mut Option<Lighting>| {
        if let Some(lights) = value {
            let percent = (lights.brightness * 100.0).round() as i32;
            if let Some(percent) = slider_value(ui, "Brightness", percent, 0..=100) {
                lights.brightness = percent as f32 / 100.0;
            }
        } else if button(ui, "Set brightness")
            .on_hover_text("Use a solid effect")
            .clicked()
        {
            *value = Some(default_lights());
        }
    };
    let row = Row {
        disabled_reason: config
            .lighting
            .as_ref()
            .filter(|lights| !lights_on(lights))
            .map(|_| "Turn on lighting first."),
        ..Row::new("Brightness").for_setting(Setting::Brightness)
    };
    rows.edit(edits, row, &mut config.lighting, edit, |value| {
        value.as_ref().map_or_else(
            || "Set on device".into(),
            |lights| format!("{:.0}%", lights.brightness * 100.0),
        )
    });
}

fn toggle_lights(ui: &mut Ui, value: &mut Option<Lighting>) {
    let Some(lights) = value else {
        let mut on = None;
        let options = [
            (None, "Set on device"),
            (Some(true), "On"),
            (Some(false), "Off"),
        ];
        if drop_down(ui, "Lighting", &mut on, &options).changed() {
            *value = on.map(|on| {
                if on {
                    default_lights()
                } else {
                    Lighting {
                        off: true,
                        ..Lighting::default()
                    }
                }
            });
        }
        return;
    };
    let mut on = lights_on(lights);
    if !switch(ui, "Lighting", &mut on).changed() {
        return;
    }
    if on {
        turn_on_lights(lights);
    } else {
        lights.off = true;
    }
}

fn light_label(value: &Option<Lighting>) -> String {
    match value {
        None => "Set on device",
        Some(lights) if lights_on(lights) => "On",
        Some(_) => "Off",
    }
    .into()
}

fn stage_dpi(
    rows: &mut QuickControls<'_>,
    edits: &mut RowEdit,
    config: &mut DeviceConfig,
    st: &Status,
) {
    let stage = st
        .active_stage
        .map(usize::from)
        .or_else(|| config.pointer.as_ref().map(|p| p.active_stage))
        .unwrap_or(0);
    let before = config.pointer.clone();
    rows.with_id(stage, |rows| {
        rows.edit_with_undo(
            edits,
            Row::new("DPI").for_setting(Setting::Dpi),
            &mut config.pointer,
            |ui, pointer| {
                if let Some(p) = pointer {
                    if let Some(slot) = p.stages.get_mut(stage) {
                        if let Some(dpi) = edit_stage_dpi(ui, slot.dpi) {
                            slot.dpi = dpi;
                            slot.enabled = true;
                            p.active_stage = stage;
                        }
                    } else {
                        ui.label("Stage unavailable");
                    }
                } else if button(ui, "Set DPI")
                    .on_hover_text("Set DPI in this profile")
                    .clicked()
                {
                    *pointer = Some(stored_pointer(st, stage));
                }
            },
            |pointer| {
                pointer
                    .as_ref()
                    .and_then(|p| p.stages.get(stage))
                    .map_or_else(
                        || "Set on device".into(),
                        |slot| format!("{} DPI", slot.dpi),
                    )
            },
        );
    });
    if let (Some(old), Some(new)) = (&before, &mut config.pointer) {
        if old != new && stage < new.stages.len() {
            // Undo gives the DPI back without moving the mouse to another stage.
            new.active_stage = stage;
            new.stages[stage].enabled = true;
        }
    }
    config.dpi_edited(before.as_ref());
}

fn edit_stage_dpi(ui: &mut Ui, dpi: u16) -> Option<u16> {
    let step = i32::from(DPI_STEP);
    let range = i32::from(DPI_MIN)..=i32::from(DPI_MAX);
    stepped_slider_value(ui, "DPI", i32::from(dpi), range, step)
        .map(|value| ((((value + step / 2) / step) * step) as u16).clamp(DPI_MIN, DPI_MAX))
        .filter(|&value| value != dpi)
}

fn stored_pointer(st: &Status, stage: usize) -> Pointer {
    let mut pointer = Pointer::default();
    if let Some(stored) = st.stored_stages {
        for (slot, (dpi, color)) in pointer.stages.iter_mut().zip(stored) {
            (slot.dpi, slot.color, slot.enabled) = (dpi.clamp(DPI_MIN, DPI_MAX), color, true);
        }
    }
    pointer.active_stage = stage.min(pointer.stages.len() - 1);
    pointer
}

fn live_dpi(
    rows: &mut QuickControls<'_>,
    edits: &mut RowEdit,
    config: &mut DeviceConfig,
    st: &Status,
) {
    let live = &st.live_pointer;
    let Some((current, choices)) = live.dpi.zip(live.choices.as_ref()) else {
        return;
    };
    let mut prefs = config.live_pointer.unwrap_or_default();
    let shown = prefs.dpi.unwrap_or(current);
    let mut values = vec![current, shown];
    for choice in &choices.values {
        match *choice {
            DpiValue::Single(dpi) => values.push(dpi),
            DpiValue::Range { min, max, step } => {
                values.extend((min..=max).step_by(usize::from(step.max(1))))
            }
        }
    }
    values.sort_unstable();
    values.dedup();
    let labels: Vec<_> = values.iter().map(|dpi| format!("{dpi} DPI")).collect();
    let options: Vec<_> = values
        .into_iter()
        .zip(labels.iter().map(String::as_str))
        .collect();
    let mut dpi = shown;
    rows.edit_with_undo(
        edits,
        Row::new("DPI").for_setting(Setting::LiveDpi),
        &mut dpi,
        |ui, dpi| {
            drop_down(ui, "DPI", dpi, &options);
        },
        |dpi| format!("{dpi} DPI"),
    );
    if dpi != shown {
        prefs.dpi = Some(dpi);
        config.live_pointer = Some(prefs);
    }
}
