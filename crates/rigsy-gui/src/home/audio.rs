use super::*;

pub(super) fn quick_audio(
    rows: &mut QuickControls<'_>,
    edits: &mut RowEdit,
    config: &mut DeviceConfig,
    d: &Device,
    st: &Status,
    sound: &engine::Status,
    limit: usize,
) -> usize {
    let mut count = 0;
    if let Protocol::Universal(_) = d.model.protocol {
        use rigsy_core::protocol::universal::AudioField;
        let field = if d.model.is_headset() {
            AudioField::Sidetone
        } else {
            AudioField::BalanceOn
        };
        if let Some(value) = st.audio.as_ref().and_then(|audio| audio.value(field)) {
            rows.add(Row::new("Mic monitoring"), |ui| {
                ui.label(on_off(&(value != 0)))
            });
            count += 1;
        }
    } else if abilities(d.model.protocol).sidetone {
        quick_monitor(rows, edits, config, st);
        count += 1;
    }
    if let Some(muted) = config.headset.as_ref().and_then(|prefs| prefs.mic_muted).or(st.mic_muted) {
        if let Some(next) = quick_mute(rows, edits, d, st, muted) {
            config.headset.get_or_insert_with(Default::default).mic_muted = Some(next);
        }
        count += 1;
    }
    if count == limit {
        return count;
    }
    if sound::supports(d) {
        quick_sound_engine(rows, edits, config, sound);
        count += 1;
    } else if let Some(on) = st.surround {
        rows.add(Row::new("Surround"), |ui| ui.label(on_off(&on)));
        count += 1;
    }
    count
}

fn quick_monitor(
    rows: &mut QuickControls<'_>,
    edits: &mut RowEdit,
    config: &mut DeviceConfig,
    st: &Status,
) {
    let mut prefs = config.headset.clone().unwrap_or_default();
    let shown = prefs.sidetone.or(st.sidetone).unwrap_or(false);
    let mut on = shown;
    rows.edit_with_undo(
        edits,
        Row::new("Mic monitoring").for_setting(Setting::Sidetone),
        &mut on,
        |ui, value| { switch(ui, "Mic monitoring", value); },
        on_off,
    );
    if on != shown {
        prefs.sidetone = Some(on);
        config.headset = Some(prefs);
    }
}

fn quick_mute(
    rows: &mut QuickControls<'_>,
    edits: &mut RowEdit,
    d: &Device,
    st: &Status,
    muted: bool,
) -> Option<bool> {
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
        ..Row::new("Microphone").for_setting(Setting::MicMute)
    };
    if writable {
        let mut next = muted;
        rows.edit_with_undo(
            edits,
            row,
            &mut next,
            |ui, value| {
                drop_down(ui, "Microphone", value, &[(true, "Muted"), (false, "Live")]);
            },
            label,
        );
        (next != muted).then_some(next)
    } else {
        rows.add(row, |ui| ui.label(label(&muted)));
        None
    }
}

fn quick_sound_engine(
    rows: &mut QuickControls<'_>,
    edits: &mut RowEdit,
    config: &mut DeviceConfig,
    sound: &engine::Status,
) {
    let mut prefs = config.sound.clone().unwrap_or_default();
    let reason = match &sound.state {
        engine::State::Unavailable(reason) => Some(reason.as_ref()),
        engine::State::InUse if !prefs.active() => Some("Close NGENUITY first."),
        _ => None,
    };
    let old = prefs.clone();
    rows.edit_with_undo(
        edits,
        Row {
            disabled_reason: reason,
            ..Row::new("Sound engine").for_setting(Setting::SoundEngine)
        },
        &mut prefs,
        |ui, prefs| {
            let mut on = prefs.active();
            if switch(ui, "Sound engine", &mut on).changed() {
                prefs.set_running(on);
            }
        },
        |prefs| on_off(&prefs.active()),
    );
    if prefs != old {
        config.sound = (prefs != Default::default()).then_some(prefs);
    }
}
