use eframe::egui::Ui;
use rigsy_core::{
    apps::Setting,
    engine::{State, Status, DEVICE},
    manager::Device,
    profile::{DeviceConfig, MicCleanup, Room, SoundPrefs},
};

use crate::ui::parts::{
    button,
    device_controls::{disclosure, notice, number, setting},
    drop_down, main_button, section_heading, setting_row, switch, Row, Severity,
};

pub fn supports(device: &Device) -> bool {
    device.id == DEVICE && (cfg!(windows) || device.simulated)
}

pub fn show(ui: &mut Ui, config: &mut DeviceConfig, device: &Device, status: &Status) {
    if !supports(device) {
        return;
    }
    section_heading(ui, "Sound engine");
    let message = match &status.state {
        State::InUse => "Close NGENUITY to use the sound engine.".into(),
        state => state.to_string(),
    };
    let unavailable = match &status.state {
        State::Unavailable(why) => Some(why.as_ref()),
        _ => None,
    };
    engine_status(ui, status, &message);
    let old = config.sound.clone().unwrap_or_default();
    let mut prefs = old.clone();
    start_stop(ui, &mut prefs, status, unavailable, &message);
    controls(ui, &mut prefs, unavailable);
    reset(ui, &mut prefs, unavailable);
    routing(ui, &prefs, status, unavailable.is_none());
    #[cfg(windows)]
    if unavailable.is_none()
        && !prefs.paused
        && !device.simulated
        && (prefs.surround == Some(true) || prefs.mic_active())
    {
        settings_button(ui);
    }
    if prefs != old {
        config.sound = (prefs != SoundPrefs::default()).then_some(prefs);
    }
}

fn engine_status(ui: &mut Ui, status: &Status, message: &str) {
    match &status.state {
        State::Failed(_) => notice(ui, Severity::Error, message),
        State::InUse | State::Unavailable(_) => notice(ui, Severity::Warning, message),
        _ => {}
    }
    for warning in &status.rejected_settings {
        notice(ui, Severity::Warning, warning);
    }
    if let Some(warning) = status.output_warning {
        notice(ui, Severity::Warning, warning);
    }
    if status.mic_waiting {
        notice(
            ui,
            Severity::Warning,
            "Mic clean-up is waiting for the headset microphone.",
        );
    }
}

fn start_stop(
    ui: &mut Ui,
    prefs: &mut SoundPrefs,
    status: &Status,
    unavailable: Option<&str>,
    message: &str,
) {
    let running = prefs.active();
    let reason = unavailable
        .or((!running && status.state == State::InUse).then_some("Close NGENUITY first."));
    let row = Row::new("Engine status").for_setting(Setting::SoundEngine);
    let clicked = sound_row(ui, row, message, reason, |ui| {
        if running {
            button(ui, "Stop").clicked()
        } else {
            main_button(ui, "Start").clicked()
        }
    });
    if clicked {
        prefs.set_running(!running);
    }
}

fn controls(ui: &mut Ui, prefs: &mut SoundPrefs, reason: Option<&str>) {
    let SoundPrefs {
        surround: Some(surround),
        room: Some(room),
        distance: Some(distance),
        width: Some(width),
        eq: Some(eq),
        bass: Some(bass),
        mic_cleanup: Some(mut mic),
        ..
    } = prefs.effective()
    else {
        return;
    };

    surround_rows(ui, prefs, (surround, room, distance, width), reason);
    if let Some(value) = gain(
        ui,
        Setting::Bass,
        "Boost or reduce low frequencies.",
        bass,
        -6.0..=6.0,
        " dB",
        reason,
    ) {
        prefs.bass = Some(value);
    }
    equaliser(ui, prefs, eq, reason);
    sound_row(
        ui,
        Row::new("Mic clean-up").for_setting(Setting::MicCleanup),
        "Reduce background noise picked up by the microphone.",
        reason,
        |ui| {
            if drop_down(
                ui,
                "Mic clean-up",
                &mut mic,
                &MicCleanup::ALL.map(|value| (value, value.label())),
            )
            .changed()
            {
                prefs.mic_cleanup = Some(mic);
            }
        },
    );
}

fn reset(ui: &mut Ui, prefs: &mut SoundPrefs, reason: Option<&str>) {
    if sound_row(
        ui,
        Row::new("Reset sound engine"),
        "Restore all sound engine settings to their defaults.",
        reason,
        |ui| button(ui, "Reset").clicked(),
    ) {
        *prefs = SoundPrefs::default();
    }
}

fn surround_rows(
    ui: &mut Ui,
    prefs: &mut SoundPrefs,
    values: (bool, Room, f32, (f32, f32)),
    reason: Option<&str>,
) {
    let (mut surround, mut room, distance, width) = values;
    sound_row(
        ui,
        Row::new("Surround").for_setting(Setting::Surround),
        "Use spatial sound for games and chat.",
        reason,
        |ui| {
            if switch(ui, "Surround", &mut surround).changed() {
                prefs.surround = Some(surround);
            }
        },
    );
    disclosure(ui, "Surround settings", |ui| {
        room_row(ui, prefs, &mut room, reason);
        if let Some(value) = gain(
            ui,
            Setting::Distance,
            "Set the distance from the virtual speakers.",
            distance,
            0.1..=1.0,
            "",
            reason,
        ) {
            prefs.distance = Some(value);
        }
        widths(ui, prefs, width, reason);
    });
}

fn room_row(ui: &mut Ui, prefs: &mut SoundPrefs, room: &mut Room, reason: Option<&str>) {
    sound_row(
        ui,
        Row::new("Room").for_setting(Setting::Room),
        "",
        reason,
        |ui| {
            if drop_down(
                ui,
                "Room",
                room,
                &Room::ALL.map(|value| (value, value.label())),
            )
            .changed()
            {
                prefs.room = Some(*room);
            }
        },
    );
}

fn widths(ui: &mut Ui, prefs: &mut SoundPrefs, old: (f32, f32), reason: Option<&str>) {
    let front = gain(
        ui,
        Setting::FrontWidth,
        "Set how far apart the front speakers sound.",
        old.0,
        0.0..=1.0,
        "",
        reason,
    )
    .unwrap_or(old.0);
    let rear = gain(
        ui,
        Setting::RearWidth,
        "Set how far apart the rear speakers sound.",
        old.1,
        0.0..=1.0,
        "",
        reason,
    )
    .unwrap_or(old.1);
    if (front, rear) != old {
        prefs.width = Some((front, rear));
    }
}

fn equaliser(ui: &mut Ui, prefs: &mut SoundPrefs, eq: [f32; 10], reason: Option<&str>) {
    let status = if eq.iter().any(|gain| *gain != 0.0) {
        "On"
    } else {
        "Flat"
    };
    setting_row(
        ui,
        Row::new("Engine equaliser").for_setting(Setting::SoundEqualiser),
        |ui| ui.label(status),
    );
    disclosure(ui, "Equaliser bands", |ui| {
        let mut gains = eq;
        for (band, value) in gains.iter_mut().enumerate() {
            let name = format!("Band {}", band + 1);
            if let Some(next) = sound_row(
                ui,
                Row::new(&name),
                "Boost or reduce this frequency band.",
                reason,
                |ui| number(ui, &name, *value, -8.0..=8.0, 0.1, " dB"),
            ) {
                *value = next;
            }
        }
        if gains != eq {
            prefs.eq = Some(gains);
        }
    });
}

fn gain(
    ui: &mut Ui,
    setting: Setting,
    description: &str,
    value: f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
    reason: Option<&str>,
) -> Option<f32> {
    let name = setting.label();
    sound_row(
        ui,
        Row::new(name).for_setting(setting),
        description,
        reason,
        |ui| number(ui, name, value, range, 0.01, suffix),
    )
}

fn sound_row<R>(
    ui: &mut Ui,
    row: Row<'_>,
    text: &str,
    reason: Option<&str>,
    control: impl FnOnce(&mut Ui) -> R,
) -> R {
    setting_row(
        ui,
        Row {
            description: (!text.is_empty()).then_some(text),
            disabled_reason: reason,
            ..row
        },
        control,
    )
}

fn routing(ui: &mut Ui, prefs: &SoundPrefs, status: &Status, available: bool) {
    if !available || prefs.paused {
        return;
    }
    if prefs.active() {
        ui.weak("While the engine runs, Windows uses NGENUITY - 8 Channel Spatial as its default output. Rigsy restores the previous output afterwards. Select it in apps with their own output choice.");
    }
    if prefs.surround == Some(true) && status.spatial_output == Some(false) {
        notice(
            ui,
            Severity::Warning,
            "Windows does not show an active NGENUITY spatial output.",
        );
    }
    if prefs.mic_active() {
        ui.weak("With mic clean-up on, Windows uses NGENUITY - Microphone as its default microphone. Rigsy restores the previous microphone afterwards. Select it in apps with their own microphone choice.");
    }
}

#[cfg(windows)]
fn settings_button(ui: &mut Ui) {
    use std::{path::PathBuf, process::Command};

    let id = ui.scope_id().with("sound-settings-error");
    if setting(
        ui,
        "Windows sound",
        "Change your Windows playback or recording devices.",
        |ui| button(ui, "Open settings").clicked(),
    ) {
        let opened = std::env::var_os("WINDIR").is_some_and(|dir| {
            Command::new(PathBuf::from(dir).join("explorer.exe"))
                .arg("ms-settings:sound")
                .spawn()
                .is_ok()
        });
        ui.data_mut(|data| data.insert_temp(id, !opened));
    }
    if ui.data(|data| data.get_temp(id).unwrap_or(false)) {
        notice(ui, Severity::Error, "Can't open Windows sound settings.");
    }
}
#[test]
fn opening_sound_controls_preserves_off_step_gains() {
    let ctx = eframe::egui::Context::default();
    let mut prefs = SoundPrefs { bass: Some(1.3), eq: Some([1.3; 10]), ..Default::default() };
    let original = prefs.clone();
    ctx.run_ui(eframe::egui::RawInput::default(), |ui| controls(ui, &mut prefs, None))
        .textures_delta.clear();
    assert_eq!(prefs, original);
}
