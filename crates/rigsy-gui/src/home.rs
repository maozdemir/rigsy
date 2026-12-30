use super::*;
use crate::ui::{icons::Icon, parts::*};
use rigsy_core::{
    engine,
    layout::Body,
    profile::Pointer,
    protocol::{
        dart::{DPI_MAX, DPI_MIN, DPI_STEP},
        headset::Setting,
        hidpp::DpiValue,
        Protocol,
    },
};

impl App {
    pub(super) fn home(&mut self, ui: &mut Ui, devices: &[Arc<Device>]) {
        let connected: Vec<_> = devices.iter().map(|d| (d, d.status()))
            .filter(|(_, status)| status.link == Link::Ready).collect();
        if connected.is_empty() {
            if devices.is_empty() {
                self.empty(ui);
            } else {
                info_note(ui, Severity::Info, "No devices are ready. The device list shows their status.");
            }
            return;
        }
        let panels: Vec<_> = connected.iter().map(|(d, st)| DevicePanel {
            name: d.name(),
            icon: device_icon(d),
            status: st.battery.map_or(DeviceStatus::Connected, |percent| {
                DeviceStatus::Battery(Battery { percent, charging: st.charging == Some(true) })
            }),
        }).collect();
        let sound = self.sound.status();
        let profile = &mut self.list[self.current];
        let selected = device_grid(ui, &panels, |index, controls| {
            let (device, status) = &connected[index];
            let before = profile.devices.get(&device.id).cloned().unwrap_or_default();
            let mut config = before.clone();
            controls.with_id((&profile.name, &device.id), |controls| {
                quick_controls(controls, &mut self.home_edits, &mut config, device, status, &sound);
            });
            if config != before {
                put_config(profile, &device.id, config);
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

fn quick_controls(
    rows: &mut QuickControls<'_>,
    edits: &mut RowEdit,
    config: &mut DeviceConfig,
    d: &Device,
    st: &Status,
    sound: &engine::Status,
) {
    if d.model.has_live_pointer() {
        live_dpi(rows, edits, config, d, st);
    } else if d.model.has_pointer_settings() {
        stage_dpi(rows, edits, config, st);
    }
    let audio_rows = if d.model.has_audio() {
        quick_audio(rows, edits, config, d, st, sound)
    } else {
        0
    };
    if d.model.has_lights() && audio_rows < 2 {
        quick_lights(rows, edits, config);
    }
}

fn quick_lights(rows: &mut QuickControls<'_>, edits: &mut RowEdit, config: &mut DeviceConfig) {
    rows.edit(edits, Row::new("Lighting"), &mut config.lighting, toggle_lights, light_label);
    let edit = |ui: &mut Ui, value: &mut Option<Lighting>| {
        if let Some(lights) = value {
            let percent = (lights.brightness * 100.0).round() as i32;
            if let Some(percent) = slider_value(ui, "Brightness", percent, 0..=100) {
                lights.brightness = percent as f32 / 100.0;
            }
        } else if button(ui, "Set brightness").on_hover_text("Use a solid effect").clicked() {
            *value = Some(default_lights());
        }
    };
    let row = Row {
        disabled_reason: config.lighting.as_ref()
            .filter(|lights| !lights.layers.iter().any(|layer| layer.enabled))
            .map(|_| "Turn on lighting first."),
        ..Row::new("Brightness")
    };
    rows.edit(edits, row, &mut config.lighting, edit, |value| {
        value.as_ref().map_or_else(|| "Set on device".into(), |lights| format!("{:.0}%", lights.brightness * 100.0))
    });
}

fn toggle_lights(ui: &mut Ui, value: &mut Option<Lighting>) {
    let Some(lights) = value else {
        let mut on = None;
        let options = [(None, "Set on device"), (Some(true), "On"), (Some(false), "Off")];
        if drop_down(ui, "Lighting", &mut on, &options).changed() {
            *value = on.map(|on| if on { default_lights() } else {
                Lighting { brightness: 0.0, ..Lighting::default() }
            });
        }
        return;
    };
    let has_effect = lights.layers.iter().any(|layer| layer.enabled);
    let mut on = lights.brightness > 0.0 && has_effect;
    if !switch(ui, "Lighting", &mut on).changed() {
        return;
    }
    let id = ui.make_persistent_id("last brightness");
    if on {
        if !has_effect {
            *lights = default_lights();
        }
        lights.brightness = ui.data(|data| data.get_temp::<f32>(id)).unwrap_or(1.0);
    } else {
        ui.data_mut(|data| data.insert_temp(id, lights.brightness));
        lights.brightness = 0.0;
    }
}

fn default_lights() -> Lighting {
    Lighting::single(Effect::preset("solid", &[Rgb(255, 180, 107)]).expect("solid preset"))
}

fn light_label(value: &Option<Lighting>) -> String {
    match value {
        None => "Set on device",
        Some(lights)
            if lights.brightness > 0.0 && lights.layers.iter().any(|layer| layer.enabled) =>
        {
            "On"
        }
        Some(_) => "Off",
    }
    .into()
}

fn stage_dpi(rows: &mut QuickControls<'_>, edits: &mut RowEdit, config: &mut DeviceConfig, st: &Status) {
    let stage = st.active_stage.map(usize::from)
        .or_else(|| config.pointer.as_ref().map(|p| p.active_stage)).unwrap_or(0);
    rows.with_id(stage, |rows| {
        rows.edit(edits, Row::new("DPI"), &mut config.pointer, |ui, pointer| {
            if let Some(p) = pointer {
                if let Some(slot) = p.stages.get_mut(stage).filter(|slot| slot.enabled) {
                    edit_stage_dpi(ui, &mut slot.dpi);
                } else {
                    ui.label("Stage is off");
                }
            } else if button(ui, "Set DPI").on_hover_text("Set DPI in this profile").clicked() {
                *pointer = Some(stored_pointer(st, stage));
            }
        }, |pointer| {
            pointer.as_ref().and_then(|p| p.stages.get(stage))
                .map_or_else(|| "Set on device".into(), |slot| format!("{} DPI", slot.dpi))
        });
    });
}

fn edit_stage_dpi(ui: &mut Ui, dpi: &mut u16) {
    let step = i32::from(DPI_STEP);
    let range = i32::from(DPI_MIN)..=i32::from(DPI_MAX);
    if let Some(value) = stepped_slider_value(ui, "DPI", i32::from(*dpi), range, step) {
        *dpi = ((((value + step / 2) / step) * step) as u16).clamp(DPI_MIN, DPI_MAX);
    }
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

fn live_dpi(rows: &mut QuickControls<'_>, edits: &mut RowEdit, config: &mut DeviceConfig, d: &Device, st: &Status) {
    let live = &st.live_pointer;
    let Some((current, choices)) = live.dpi.zip(live.choices.as_ref()) else { return };
    let mut values = vec![current];
    for choice in &choices.values {
        match *choice {
            DpiValue::Single(dpi) => values.push(dpi),
            DpiValue::Range { min, max, step } => values.extend((min..=max).step_by(usize::from(step.max(1)))),
        }
    }
    values.sort_unstable();
    values.dedup();
    let labels: Vec<_> = values.iter().map(|dpi| format!("{dpi} DPI")).collect();
    let options: Vec<_> = values.into_iter().zip(labels.iter().map(String::as_str)).collect();
    let mut prefs = config.live_pointer.unwrap_or_default();
    let old = prefs;
    let edit = |ui: &mut Ui, desired: &mut Option<u16>| {
        let mut dpi = current;
        if drop_down(ui, "DPI", &mut dpi, &options).changed() {
            if *desired == Some(dpi) {
                d.retry_live_pointer(rigsy_core::profile::LivePointer { dpi: Some(dpi), interval_ms: None });
            }
            *desired = Some(dpi);
        }
    };
    rows.edit(edits, Row::new("DPI"), &mut prefs.dpi, edit, |dpi| format!("{} DPI", dpi.unwrap_or(current)));
    if prefs != old {
        config.live_pointer = (prefs.dpi.is_some() || prefs.interval_ms.is_some()).then_some(prefs);
    }
}

fn quick_audio(
    rows: &mut QuickControls<'_>, edits: &mut RowEdit, config: &mut DeviceConfig,
    d: &Device, st: &Status, sound: &engine::Status,
) -> usize {
    let mut count = 0;
    if let Protocol::Universal(_) = d.model.protocol {
        use rigsy_core::protocol::universal::AudioField;
        let field = if d.model.is_headset() { AudioField::Sidetone } else { AudioField::BalanceOn };
        if let Some(value) = st.audio.as_ref().and_then(|audio| audio.value(field)) {
            rows.add(Row::new("Mic monitoring"), |ui| ui.label(on_off(&(value != 0))));
            count += 1;
        }
    } else if abilities(d.model.protocol).sidetone {
        quick_monitor(rows, edits, config, st);
        count += 1;
    }
    if let Some(muted) = st.mic_muted {
        quick_mute(rows, edits, d, st, muted);
        count += 1;
    }
    if sound::supports(d) {
        quick_surround(rows, edits, config, sound);
        count += 1;
    } else if let Some(on) = st.surround {
        rows.add(Row::new("Surround"), |ui| ui.label(on_off(&on)));
        count += 1;
    }
    count
}

fn quick_monitor(rows: &mut QuickControls<'_>, edits: &mut RowEdit, config: &mut DeviceConfig, st: &Status) {
    let mut prefs = config.headset.clone().unwrap_or_default();
    let old = prefs.sidetone;
    let edit = |ui: &mut Ui, setting: &mut Option<bool>| {
        let mut on = setting.or(st.sidetone).unwrap_or(false);
        if switch(ui, "Mic monitoring", &mut on).changed() {
            *setting = Some(on);
        }
    };
    rows.edit(edits, Row::new("Mic monitoring"), &mut prefs.sidetone, edit,
        |setting| on_off(&setting.or(st.sidetone).unwrap_or(false)));
    if prefs.sidetone != old {
        config.headset = (prefs != Default::default()).then_some(prefs);
    }
}

fn quick_mute(
    rows: &mut QuickControls<'_>,
    edits: &mut RowEdit,
    d: &Device,
    st: &Status,
    muted: bool,
) {
    let writable = !st.audio_write_locked
        && !matches!(d.model.protocol, Protocol::Universal(_))
        && (abilities(d.model.protocol).mute || d.model.protocol == Protocol::QuadCast2S);
    let label = |muted: &bool| if *muted { "Muted" } else { "Live" }.to_owned();
    let row = Row {
        description: if st.mic_attached == Some(false) {
            Some("The microphone is unplugged.")
        } else if !writable {
            Some("Change this on the device.")
        } else {
            None
        },
        ..Row::new("Microphone")
    };
    if writable {
        let mut next = muted;
        rows.edit(
            edits,
            row,
            &mut next,
            |ui, value| {
                drop_down(ui, "Microphone", value, &[(true, "Muted"), (false, "Live")]);
            },
            label,
        );
        if next != muted {
            d.set_headset(Setting::MicMuted(next));
        }
    } else {
        rows.add(row, |ui| ui.label(label(&muted)));
    }
}

fn quick_surround(
    rows: &mut QuickControls<'_>,
    edits: &mut RowEdit,
    config: &mut DeviceConfig,
    sound: &engine::Status,
) {
    let mut prefs = config.sound.clone().unwrap_or_default();
    let old = prefs.surround;
    let reason = match &sound.state {
        engine::State::Unavailable(reason) => Some(reason.as_ref()),
        _ => None,
    };
    let description =
        (sound.state == engine::State::InUse).then_some("Close NGENUITY to use the sound engine.");
    rows.edit(
        edits,
        Row {
            description,
            disabled_reason: reason,
            ..Row::new("Surround")
        },
        &mut prefs.surround,
        |ui, setting| {
            let mut on = setting.unwrap_or(false);
            if switch(ui, "Surround", &mut on).changed() {
                *setting = Some(on);
            }
        },
        |setting| on_off(&setting.unwrap_or(false)),
    );
    if prefs.surround != old {
        config.sound = (prefs != Default::default()).then_some(prefs);
    }
}
