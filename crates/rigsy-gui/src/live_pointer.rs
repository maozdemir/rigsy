use eframe::egui::{self, Slider, Ui};
use rigsy_core::{
    manager::{Device, Link, Status},
    profile::{DeviceConfig, LivePointer},
    protocol::hidpp::DpiValue,
};

use crate::{theme::*, widgets::row};

pub fn show(ui: &mut Ui, config: &mut DeviceConfig, d: &Device, status: &Status, profile: &str) {
    let live = &status.live_pointer;
    if live.onboard == Some(true) {
        ui.label(soft("The mouse is using its own memory. You can change its DPI here, but not its polling rate."));
    }
    for (i, notice) in [live.dpi_notice, live.rate_notice].into_iter().enumerate() {
        if let Some(notice) = notice.filter(|_| i == 0 || live.dpi_notice != live.rate_notice) {
            ui.colored_label(WARN, notice);
        }
    }
    if status.link != Link::Ready {
        ui.label(soft("Wake the mouse to change its settings."));
        return;
    }

    let mut desired = config.live_pointer.unwrap_or_default();
    let mut retry = LivePointer::default();
    if let Some(choices) = &live.choices {
        let mut values = Vec::new();
        for choice in &choices.values {
            match *choice {
                DpiValue::Single(dpi) => values.push(dpi),
                DpiValue::Range { min, max, step } => {
                    values.extend((min..=max).step_by(usize::from(step)))
                }
            }
        }
        values.sort_unstable();
        values.dedup();
        if let Some(dpi) = live.dpi {
            if let Some(value) = dpi_slider(ui, (&d.id, profile), &values, dpi) {
                if desired.dpi == Some(value) {
                    retry.dpi = Some(value);
                }
                desired.dpi = Some(value);
            }
        }
    }
    row(ui, "Polling rate", |ui| {
        // Tested on a G502 X: the mouse keeps its own rate in this mode.
        if live.onboard == Some(true) {
            let rate = live.interval_ms.map_or_else(|| "Unavailable".into(), rate_label);
            ui.label(format!("{rate}, set by the mouse"));
            return;
        }
        let mut rate = live.interval_ms;
        egui::ComboBox::from_id_salt("live rate")
            .selected_text(rate.map_or_else(|| "Unavailable".into(), rate_label))
            .show_ui(ui, |ui| {
                for ms in live.intervals() {
                    ui.selectable_value(&mut rate, Some(ms), rate_label(ms));
                }
            });
        if rate != live.interval_ms {
            if desired.interval_ms == rate {
                retry.interval_ms = rate;
            }
            desired.interval_ms = rate;
        }
    });

    if config.live_pointer.is_some() && ui.button("Leave to mouse").clicked() {
        config.live_pointer = None;
    } else if desired != config.live_pointer.unwrap_or_default() {
        config.live_pointer = Some(desired);
    } else if retry != LivePointer::default() {
        d.retry_live_pointer(retry);
    }
}

fn dpi_slider(ui: &mut Ui, key: (&str, &str), values: &[u16], dpi: u16) -> Option<u16> {
    let closest = values
        .iter()
        .enumerate()
        .min_by_key(|(_, v)| v.abs_diff(dpi))?
        .0;
    let drag_id = ui.make_persistent_id(("live dpi", key));
    let draft = ui.data(|data| data.get_temp::<usize>(drag_id));
    let mut index = draft.unwrap_or(closest).min(values.len() - 1);
    let response = row(ui, "DPI", |ui| {
        ui.spacing_mut().slider_width = 270.0;
        let response = ui.add(Slider::new(&mut index, 0..=values.len() - 1).show_value(false));
        ui.label(
            if response.dragged() || response.drag_stopped() || response.changed() {
                values[index].to_string()
            } else {
                dpi.to_string()
            },
        );
        response
    });
    if response.dragged() {
        ui.data_mut(|data| data.insert_temp(drag_id, index));
        return None;
    }
    ui.data_mut(|data| data.remove::<usize>(drag_id));
    let released = response.drag_stopped()
        && draft.is_some()
        && ui.input(|input| input.pointer.button_released(egui::PointerButton::Primary));
    ((released || response.changed()) && values[index] != dpi).then_some(values[index])
}

fn rate_label(ms: u8) -> String {
    format!("{} Hz ({} ms)", 1000 / u16::from(ms.max(1)), ms)
}
