use eframe::egui::Ui;
use rigsy_core::{
    manager::{Device, Link, Status},
    profile::{DeviceConfig, LivePointer},
    protocol::hidpp::DpiValue,
};

use crate::ui::parts::{
    button,
    device_controls::{edit_on_release, name_control, notice, setting},
    drop_down, section_heading, setting_row, slider_rail, Row, Severity, SliderRail,
};

pub fn show(ui: &mut Ui, config: &mut DeviceConfig, d: &Device, status: &Status, profile: &str) {
    section_heading(ui, "Sensitivity");
    let live = &status.live_pointer;
    for (i, notice_text) in [live.dpi_notice, live.rate_notice].into_iter().enumerate() {
        if let Some(text) = notice_text.filter(|_| i == 0 || live.dpi_notice != live.rate_notice) {
            notice(ui, Severity::Warning, text);
        }
    }
    let asleep = (status.link != Link::Ready).then_some("Wake the mouse to change its settings.");
    if let Some(text) = asleep {
        notice(ui, Severity::Info, text);
    }
    let mut desired = config.live_pointer.unwrap_or_default();
    let mut retry = LivePointer::default();
    if let Some(value) = update_dpi(ui, (&d.id, profile), live, desired.dpi, asleep) {
        if desired.dpi == Some(value) {
            retry.dpi = Some(value);
        }
        desired.dpi = Some(value);
    }
    if let Some(rate) = polling(
        ui,
        live.interval_ms,
        desired.interval_ms,
        live.intervals(),
        live.onboard == Some(true),
        asleep,
    ) {
        if desired.interval_ms == Some(rate) {
            retry.interval_ms = Some(rate);
        }
        desired.interval_ms = Some(rate);
    }
    let leave = asleep.is_none()
        && config.live_pointer.is_some()
        && setting(
            ui,
            "Mouse control",
            "Stop setting DPI and polling rate in this profile.",
            |ui| button(ui, "Leave to mouse").clicked(),
        );
    if leave {
        config.live_pointer = None;
    } else if desired != config.live_pointer.unwrap_or_default() {
        config.live_pointer = Some(desired);
    } else if retry != LivePointer::default() {
        d.retry_live_pointer(retry);
    }
}

fn update_dpi(
    ui: &mut Ui,
    id: (&str, &str),
    live: &rigsy_core::manager::LivePointerStatus,
    desired: Option<u16>,
    asleep: Option<&str>,
) -> Option<u16> {
    let values = dpi_values(
        live.choices
            .iter()
            .flat_map(|choices| choices.values.iter().copied()),
    );
    let dpi = desired.or(live.dpi)?;
    let unavailable = values
        .is_empty()
        .then_some("This mouse did not report its supported DPI values.");
    let row = Row {
        disabled_reason: asleep.or(unavailable),
        ..Row::new("DPI")
    };
    setting_row(ui, row, |ui| {
        ui.push_id(id, |ui| dpi_slider(ui, &values, dpi)).inner
    })
}

fn dpi_values(choices: impl IntoIterator<Item = DpiValue>) -> Vec<u16> {
    let mut values = Vec::new();
    for choice in choices {
        match choice {
            DpiValue::Single(dpi) => values.push(dpi),
            DpiValue::Range { min, max, step } => {
                values.extend((min..=max).step_by(usize::from(step.max(1))))
            }
        }
    }
    values.sort_unstable();
    values.dedup();
    values
}

fn polling(
    ui: &mut Ui,
    current: Option<u8>,
    configured: Option<u8>,
    intervals: impl Iterator<Item = u8>,
    onboard: bool,
    asleep: Option<&str>,
) -> Option<u8> {
    let intervals: Vec<_> = intervals.collect();
    let old = configured.or(current);
    let mut rate = old;
    let description = if onboard {
        "Set by the mouse."
    } else if configured.is_some() && current == configured {
        "Set by this profile."
    } else {
        "Reported by the mouse. Change it for this profile."
    };
    let why = if onboard {
        Some("The mouse is using its own memory.")
    } else {
        asleep.or(intervals
            .is_empty()
            .then_some("No polling rates are available."))
    };
    setting_row(
        ui,
        Row {
            description: Some(description),
            disabled_reason: why,
            setting: Some(rigsy_core::apps::Setting::LivePollRate),
            ..Row::new("Polling rate")
        },
        |ui| {
            if why.is_some() {
                ui.label(current.map_or_else(|| "Unavailable".into(), rate_label));
            } else {
                let labels: Vec<_> = intervals.iter().copied().map(rate_label).collect();
                let choices = rate_choices(&intervals, &labels, current.is_none());
                drop_down(ui, "Polling rate", &mut rate, &choices);
            }
        },
    );
    rate.filter(|&rate| Some(rate) != old)
}

fn rate_choices<'a>(
    intervals: &[u8],
    labels: &'a [String],
    unavailable: bool,
) -> Vec<(Option<u8>, &'a str)> {
    let mut choices: Vec<_> = intervals
        .iter()
        .zip(labels)
        .map(|(&ms, label)| (Some(ms), label.as_str()))
        .collect();
    if unavailable {
        choices.insert(0, (None, "Unavailable"));
    }
    choices
}

pub(super) fn quick_rate(
    rows: &mut crate::ui::parts::QuickControls<'_>,
    edits: &mut crate::ui::parts::RowEdit,
    config: &mut DeviceConfig,
    live: &rigsy_core::manager::LivePointerStatus,
) -> bool {
    let intervals: Vec<_> = live.intervals().collect();
    if intervals.is_empty() {
        return false;
    }
    let labels: Vec<_> = intervals.iter().copied().map(rate_label).collect();
    let options = rate_choices(&intervals, &labels, live.interval_ms.is_none());
    let mut prefs = config.live_pointer.unwrap_or_default();
    let old = prefs;
    rows.edit(
        edits,
        Row {
            setting: Some(rigsy_core::apps::Setting::LivePollRate),
            disabled_reason: (live.onboard == Some(true)).then_some("Set by the mouse."),
            ..Row::new("Polling rate")
        },
        &mut prefs.interval_ms,
        |ui, interval| {
            let mut shown = interval.or(live.interval_ms);
            if drop_down(ui, "Polling rate", &mut shown, &options).changed() {
                *interval = shown;
            }
        },
        |interval| interval.or(live.interval_ms).map_or_else(|| "Unavailable".into(), rate_label),
    );
    if prefs != old {
        config.live_pointer = Some(prefs);
    }
    true
}

fn dpi_slider(ui: &mut Ui, values: &[u16], dpi: u16) -> Option<u16> {
    let Some((closest, _)) = values
        .iter()
        .enumerate()
        .min_by_key(|(_, value)| value.abs_diff(dpi))
    else {
        ui.label(dpi.to_string());
        return None;
    };
    edit_on_release(ui, "Live DPI", closest, |ui, index| {
        let width = (ui.available_width() - 65.0).clamp(32.0, 180.0);
        let response = slider_rail(
            ui,
            SliderRail::Horizontal(width),
            index,
            0..=values.len() - 1,
            1.0,
        );
        let held = response.is_pointer_button_down_on();
        let value = if held || response.changed() {
            values[*index]
        } else {
            dpi
        };
        name_control(ui, &response, "DPI");
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_value(value.to_string()));
        ui.label(value.to_string());
        (response.changed(), held)
    })
    .map(|index| values[index])
    .filter(|&value| value != dpi)
}

fn rate_label(ms: u8) -> String {
    format!("{} Hz ({} ms)", 1000 / u16::from(ms.max(1)), ms)
}

#[test]
fn opening_live_pointer_preserves_an_off_step_dpi() {
    let ctx = eframe::egui::Context::default();
    let mut changed = None;
    ctx.run_ui(eframe::egui::RawInput::default(), |ui| {
        changed = dpi_slider(ui, &[1200, 1250], 1234);
    }).textures_delta.clear();
    assert_eq!(changed, None);
}
