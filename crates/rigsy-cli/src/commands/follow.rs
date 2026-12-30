use super::*;

pub(crate) fn run(mut m: Manager, store: &Store, follow: bool, demo: bool) -> Result<()> {
    #[cfg(windows)]
    let stop = console::install()?;
    #[cfg(not(windows))]
    let flag = Arc::new(AtomicBool::new(false));
    #[cfg(not(windows))]
    let stop = {
        let signal = flag.clone();
        ctrlc::set_handler(move || signal.store(true, Ordering::Release))?;
        flag.as_ref()
    };
    let sound = Engine::start(demo);
    let mut selected = Profile::default();
    let result = run_profiles(&m, store, follow, &sound, stop, &mut selected);
    thread::scope(|scope| {
        scope.spawn(move || m.shutdown());
        sound.restore(&selected, Duration::from_millis(750));
        sound.request_stop();
        drop(sound);
    });
    #[cfg(windows)]
    console::finish();
    result
}

fn run_profiles(
    m: &Manager,
    store: &Store,
    follow: bool,
    sound: &Engine,
    stop: &AtomicBool,
    selected: &mut Profile,
) -> Result<()> {
    // Returning on a closed pipe lets run finish restoring the output.
    macro_rules! report {
        ($($t:tt)*) => {
            if writeln!(std::io::stdout(), $($t)*).is_err() {
                return Ok(());
            }
        };
    }
    let running_apps = autoswitch::Watcher;
    let start = std::time::Instant::now();
    let mut foreground = rigsy_core::apps::watch_foreground(start);
    let mut controller = rigsy_core::apps::Controller::default();
    let mut next_reload = Duration::ZERO;
    let mut sound_state = engine::State::Off;
    let mut mic_waiting = false;
    let mut rejected_settings = Vec::new();
    let mut output_warning = None;
    let mut profile_warnings = Vec::new();
    let mut showing: Option<Profile> = None;
    while !stop.load(Ordering::Acquire) {
        if start.elapsed() >= next_reload {
            *selected = active(store)?;
            if follow || store.settings().follow_apps {
                let (all, _) = store.load_all();
                if let Some(p) = autoswitch::choose(&all, &running_apps.running()) {
                    *selected = p.clone();
                }
            }
            let warnings = rigsy_core::apps::warnings(selected);
            for warning in &warnings {
                if !profile_warnings.contains(warning) {
                    eprintln!("{warning}");
                }
            }
            profile_warnings = warnings;
            next_reload = start.elapsed() + Duration::from_secs(2);
        }
        for event in foreground.drain() {
            controller.observe(selected, event.foreground, event.at);
        }
        let want = controller
            .effective_profile(selected, start.elapsed())
            .map_err(anyhow::Error::msg)?;
        m.apply_scoped(selected, &want);
        if showing.as_ref().map(|p| &p.name) != Some(&want.name) {
            report!("Applying {}.", want.name);
        }
        if let Some(change) = rigsy_core::apps::Transition::between(showing.as_ref(), want.clone())
        {
            if change.slow {
                report!("Sound may pause for a moment.");
            }
            sound.apply(&change.profile);
        }
        showing = Some(want);
        let status = sound.status();
        if status.state != sound_state {
            report!("Sound engine: {}", status.state);
            sound_state = status.state;
        }
        if status.mic_waiting && !mic_waiting {
            report!("Mic clean-up is waiting for the headset microphone.");
        }
        mic_waiting = status.mic_waiting;
        for setting in &status.rejected_settings {
            if !rejected_settings.contains(setting) {
                report!("{setting}");
            }
        }
        rejected_settings = status.rejected_settings;
        if let Some(warning) = status
            .output_warning
            .filter(|warning| Some(*warning) != output_warning)
        {
            report!("{warning}");
        }
        output_warning = status.output_warning;
        thread::sleep(Duration::from_millis(25));
    }
    Ok(())
}
