use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

use halyard_core::{autoswitch, engine::Engine, headset_eq::Status};

use super::*;

const DEFERRED: &str = "The equaliser setting is saved and will be applied when Halyard runs with the headset on.";

pub(super) fn headset_deadline() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

#[derive(Subcommand)]
pub(super) enum SoundCmd {
    /// Set surround for the Cloud III S in the active profile.
    Surround { setting: Switch },
    /// Set the headset's ten gains in dB (32 Hz to 16 kHz), or enter "flat".
    Equalizer {
        #[arg(required = true, num_args = 1..=10, allow_negative_numbers = true)]
        values: Vec<String>,
    },
}

pub(super) fn command(
    store: &Store,
    demo: bool,
    action: Option<SoundCmd>,
    connect: impl FnOnce() -> Manager,
) -> Result<()> {
    let mut p = active(store)?;
    match action {
        Some(SoundCmd::Surround { setting }) => {
            p.devices
                .entry(engine::DEVICE.into())
                .or_default()
                .sound
                .get_or_insert_with(Default::default)
                .surround = Some(setting.on());
            store.save(&p)?;
            say!("Saved to the {} profile.", p.name);
            say!("Sound processing needs the Halyard window or `halyard run` after this command exits.");
        }
        Some(SoundCmd::Equalizer { values }) => {
            let gains = parse_gains(&values)?;
            p.devices
                .entry(engine::DEVICE.into())
                .or_default()
                .headset
                .get_or_insert_with(Default::default)
                .equalizer = Some(gains);
            store.save(&p)?;
            say!("Saved to the {} profile.", p.name);
            if !cfg!(windows) && !demo {
                say!("The setting applies when Halyard runs with this headset on Windows.");
                return Ok(());
            }
            let deadline = headset_deadline();
            let m = connect();
            if let Some(d) = m.devices().into_iter().find(|d| d.id == engine::DEVICE) {
                d.set_headset_equalizer(Some(gains));
                wait_for_headset(&m, &d, deadline)?;
            } else {
                say!("{DEFERRED}");
            }
        }
        None => {
            say!("Sound engine: {}", engine::idle_state(demo));
            if let Some(sound) = p.devices.get(engine::DEVICE).and_then(|d| d.sound.as_ref()) {
                if sound.active() {
                    say!("The {} profile requests sound processing. Open Halyard or use `halyard run` to apply it.", p.name);
                }
            }
        }
    }
    Ok(())
}

fn parse_gains(values: &[String]) -> Result<[f32; 10]> {
    if values == ["flat"] {
        return Ok([0.0; 10]);
    }
    let values: &[String; 10] = values.try_into().map_err(|_| {
        anyhow::anyhow!("Enter ten headset EQ gains in frequency order or use flat.")
    })?;
    let mut gains = [0.0; 10];
    for (gain, value) in gains.iter_mut().zip(values) {
        *gain = value
            .parse()
            .with_context(|| format!("Invalid headset EQ gain \"{value}\"."))?;
    }
    Ok(gains)
}

pub(super) fn wait_for_profile(m: &Manager, profile: &Profile, deadline: Instant) -> Result<()> {
    let devices = m.devices();
    for (id, config) in &profile.devices {
        if config.headset.as_ref().is_some_and(|h| h.equalizer.is_some()) {
            if let Some(d) = devices.iter().find(|d| d.id == *id && d.headset_equalizer().is_some()) {
                wait_for_headset(m, d, deadline)?;
            } else {
                say!("{DEFERRED}");
            }
        }
    }
    Ok(())
}

fn wait_for_headset(m: &Manager, d: &Arc<Device>, deadline: Instant) -> Result<()> {
    wait_for_equalizer(|| {
        if let Link::Blocked(why) | Link::Failed(why) = d.status().link {
            bail!("The headset equaliser could not be applied. {why}");
        }
        if !m.devices().iter().any(|current| Arc::ptr_eq(current, d)) {
            bail!("The headset disconnected before the equaliser was applied.");
        }
        Ok(d.headset_equalizer().map(|(status, _)| status))
    }, saved_message(d), deadline)
}

fn wait_for_equalizer(
    mut poll: impl FnMut() -> Result<Option<Status>>,
    saved: &str,
    deadline: Instant,
) -> Result<()> {
    let mut waiting_for_headset = false;
    loop {
        let mut delay = Duration::from_millis(50);
        match poll()? {
            Some(Status::Saved) => {
                say!("{saved}");
                return Ok(());
            }
            Some(Status::Failed(why)) => bail!("{why}"),
            Some(Status::WaitingForHeadset) => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    say!("{DEFERRED}");
                    return Ok(());
                }
                delay = delay.min(remaining);
                if !waiting_for_headset {
                    say!("{}", halyard_core::headset_eq::WAKE_MESSAGE);
                    waiting_for_headset = true;
                }
            }
            Some(Status::Applying) => waiting_for_headset = false,
            _ => bail!("The headset equaliser is unavailable."),
        }
        thread::sleep(delay);
    }
}

fn saved_message(d: &Device) -> &'static str {
    if d.simulated {
        "Saved in the simulated headset."
    } else {
        "Saved in the headset."
    }
}

pub(super) fn run(m: Manager, store: &Store, follow: bool, demo: bool) -> Result<()> {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed))?;
    let mut sound = Engine::start(demo);
    let result = run_loop(&m, &sound, store, follow, &stop);
    m.begin_shutdown();
    sound.begin_shutdown();
    result
}

fn run_loop(
    m: &Manager,
    sound: &Engine,
    store: &Store,
    follow: bool,
    stop: &AtomicBool,
) -> Result<()> {
    let watcher = autoswitch::Watcher;
    let mut sound_state = engine::State::Off;
    let mut mic_waiting = false;
    let mut rejected_settings = Vec::new();
    let mut eq_statuses = BTreeMap::new();
    let mut showing: Option<Profile> = None;
    while !stop.load(Ordering::Relaxed) {
        // Reading from disk each round picks up edits made in the app.
        let mut want = active(store)?;
        if follow || store.settings().follow_apps {
            let (all, _) = store.load_all();
            if let Some(p) = autoswitch::choose(&all, &watcher.running()) {
                want = p.clone();
            }
        }
        if showing.as_ref() != Some(&want) {
            if showing.as_ref().map(|p| &p.name) != Some(&want.name) {
                say!("Applying {}.", want.name);
            }
            m.apply(&want);
            sound.apply(&want);
            showing = Some(want);
        }
        let status = sound.status();
        if status.state != sound_state {
            say!("Sound engine: {}", status.state);
            sound_state = status.state;
        }
        if status.mic_waiting && !mic_waiting {
            say!("Mic clean-up is waiting for the headset microphone.");
        }
        mic_waiting = status.mic_waiting;
        for setting in &status.rejected_settings {
            if !rejected_settings.contains(setting) {
                say!("{setting}");
            }
        }
        rejected_settings = status.rejected_settings;
        for _ in 0..20 {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            report_equalizers(m, &mut eq_statuses);
            thread::sleep(Duration::from_millis(100));
        }
    }
    Ok(())
}

fn report_equalizers(m: &Manager, previous: &mut BTreeMap<String, Status>) {
    let mut current = BTreeMap::new();
    for d in m.devices() {
        if let Some((status, _)) = d.headset_equalizer() {
            if previous.get(&d.id) != Some(&status) {
                match &status {
                    Status::Saved => say!("{}", saved_message(&d)),
                    Status::Failed(why) => say!("{why}"),
                    _ => {}
                }
            }
            current.insert(d.id.clone(), status);
        }
    }
    *previous = current;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unconfirmed_headset_defers_successfully() {
        let mut polls = 0;
        let result = wait_for_equalizer(
            || {
                polls += 1;
                anyhow::ensure!(polls <= 4, "wait did not expire");
                Ok(Some(Status::WaitingForHeadset))
            },
            "Saved in the simulated headset.",
            Instant::now() + Duration::from_millis(75),
        );
        assert!(result.is_ok(), "{result:?}");
    }
}
