use super::*;

#[test]
fn waits_for_the_output_without_spending_restarts() {
    let fake = FakeLink::default();
    fake.lock().unwrap().endpoints = Some(Endpoints::default());
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    worker.set(bass(2.0), now);
    for seconds in (3..=30).step_by(3) {
        worker.tick(now + Duration::from_secs(seconds));
        assert!(!matches!(worker.status.state, State::Failed(_)));
    }
    assert_eq!(launches(&fake), 0);
    fake.lock().unwrap().endpoints = None;
    worker.tick(now + Duration::from_secs(33));
    assert_eq!(launches(&fake), 1);
}

#[test]
fn missing_mic_keeps_playback_and_applies_cleanup_on_arrival() {
    let fake = FakeLink::default();
    fake.lock().unwrap().endpoints = Some(Endpoints {
        input: None,
        ..available_endpoints()
    });
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    worker.set(full(), now);
    assert!(matches!(worker.status.state, State::Running { .. }));
    assert!(called(&fake, Request::Bass(2.0)));
    assert!(!called(&fake, Request::MicModule(true)));
    assert!(worker.status.mic_waiting);
    fake.lock().unwrap().endpoints = None;
    worker.tick(now + Duration::from_secs(2));
    assert!(called(&fake, Request::Input("Mic".into())));
    assert!(called(&fake, Request::MicModule(true)));
    assert!(!worker.status.mic_waiting);
    assert_eq!(launches(&fake), 1);
}

#[test]
fn endpoint_refresh_updates_output_and_spatial_status() {
    let fake = FakeLink::default();
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    worker.set(full(), now);
    fake.lock().unwrap().endpoints = Some(Endpoints {
        output: Some("Renamed".into()),
        spatial: false,
        ..available_endpoints()
    });
    worker.tick(now + Duration::from_secs(2));
    assert_eq!(worker.status.spatial_output, Some(false));
    assert!(called(&fake, Request::Output("Renamed".into())));
    assert!(called(&fake, Request::ChatOutput("Renamed".into())));
    fake.lock().unwrap().endpoints = Some(Endpoints::default());
    worker.tick(now + Duration::from_secs(4));
    assert!(called(&fake, Request::Stop));
    assert_eq!(launches(&fake), 1);
    fake.lock().unwrap().endpoints = None;
    worker.tick(now + Duration::from_secs(7));
    assert_eq!(launches(&fake), 2);
}

#[test]
fn neutral_during_a_drag_keeps_the_child_until_the_grace_period_ends() {
    let fake = FakeLink::default();
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    worker.set(bass(2.0), now);
    worker.set(bass(0.0), now);
    assert!(called(&fake, Request::Bass(0.0)));
    worker.set(bass(-2.0), now + Duration::from_millis(500));
    worker.tick(now + Duration::from_secs(1));
    assert_eq!(launches(&fake), 1);
    assert!(!called(&fake, Request::Stop));
}

#[test]
fn changes_after_exhaustion_and_a_healthy_minute_refill_the_budget() {
    for healthy in [false, true] {
        let fake = FakeLink::default();
        let mut worker = TestWorker::new(fake.clone());
        let mut now = Instant::now();
        worker.set(bass(2.0), now);
        for delay in [2, 4, 8] {
            fake.lock().unwrap().crashed = true;
            now += Duration::from_secs(2);
            worker.tick(now);
            now += Duration::from_secs(delay);
            worker.tick(now);
        }
        assert_eq!(launches(&fake), 4);
        if healthy {
            for _ in 0..30 {
                now += Duration::from_secs(2);
                worker.tick(now);
            }
        }
        fake.lock().unwrap().crashed = true;
        now += Duration::from_secs(2);
        worker.tick(now);
        if !healthy {
            worker.tick(now + Duration::from_secs(30));
            assert_eq!(launches(&fake), 4);
            worker.set(bass(3.0), now + Duration::from_secs(30));
        } else {
            worker.tick(now + Duration::from_secs(2));
        }
        assert_eq!(launches(&fake), 5);
    }
}

#[test]
fn applying_a_profile_without_sound_sends_neutral_preferences() {
    let (desired, prefs) = std::sync::mpsc::channel();
    let engine = Engine {
        desired,
        status: Arc::new(Mutex::new(Status::new(State::Off))),
        thread: None,
        shutdown: Arc::new(AtomicBool::new(false)),
    };
    engine.apply(&Profile::new("Old"));
    let fake = FakeLink::default();
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    worker.set(full(), now);
    let Preference::Apply(want) = prefs.try_recv().unwrap();
    assert_eq!(want, SoundPrefs::neutral());
    worker.set(want, now);
    assert!(called(&fake, Request::Spatial(false)));
    assert!(called(&fake, Request::Eq([0.0; 10])));
    assert!(called(&fake, Request::Bass(0.0)));
    assert!(called(&fake, Request::MicSuppression(false)));
    worker.tick(now + Duration::from_secs(1));
    assert_eq!(worker.status.state, State::Off);
}

#[test]
fn queued_updates_coalesce_and_shutdown_discards_them() {
    let fake = FakeLink::default();
    let shutdown = Arc::new(AtomicBool::new(false));
    let mut worker = Worker::new(fake.clone(), shutdown.clone(), Instant::now);
    let (tx, rx) = mpsc::channel();
    tx.send(Preference::Apply(bass(2.0))).unwrap();
    tx.send(Preference::Apply(bass(3.0))).unwrap();
    worker.drain(Preference::Apply(bass(1.0)), &rx);
    assert_eq!(launches(&fake), 1);
    assert!(!called(&fake, Request::Bass(1.0)));
    assert!(!called(&fake, Request::Bass(2.0)));
    assert!(called(&fake, Request::Bass(3.0)));

    tx.send(Preference::Apply(bass(4.0))).unwrap();
    shutdown.store(true, Ordering::Release);
    worker.run(&rx);
    assert!(!called(&fake, Request::Bass(4.0)));
    assert!(called(&fake, Request::Stop));
    let mut stopped_worker = Worker::new(fake.clone(), shutdown, Instant::now);
    stopped_worker.run(&rx);
    assert_eq!(launches(&fake), 1);
}

#[test]
fn dropping_engine_sets_shutdown_and_discards_queued_changes() {
    let fake = FakeLink::default();
    let shutdown = Arc::new(AtomicBool::new(false));
    let stopping = shutdown.clone();
    let link = fake.clone();
    let (desired, prefs) = mpsc::channel();
    let (ready, started) = mpsc::channel();
    let thread = thread::spawn(move || {
        let mut worker = Worker::new(link, stopping.clone(), Instant::now);
        worker.set(bass(2.0));
        ready.send(()).unwrap();
        let until = Instant::now() + Duration::from_secs(2);
        while !stopping.load(Ordering::Acquire) && Instant::now() < until {
            thread::sleep(Duration::from_millis(1));
        }
        worker.run(&prefs);
    });
    let engine = Engine {
        desired,
        status: Arc::new(Mutex::new(Status::new(State::Off))),
        thread: Some(thread),
        shutdown: shutdown.clone(),
    };
    started.recv().unwrap();
    engine.desired.send(Preference::Apply(bass(4.0))).unwrap();
    let dropping = Instant::now();
    drop(engine);
    assert!(dropping.elapsed() < Duration::from_secs(3));
    assert!(shutdown.load(Ordering::Acquire));
    assert!(called(&fake, Request::Bass(2.0)));
    assert!(!called(&fake, Request::Bass(4.0)));
    assert!(called(&fake, Request::Stop));
}

#[test]
fn engine_can_stop_before_its_owner_drops_it() {
    let fake = FakeLink::default();
    let link = fake.clone();
    let shutdown = Arc::new(AtomicBool::new(false));
    let stopping = shutdown.clone();
    let (desired, prefs) = mpsc::channel();
    let (ready, started) = mpsc::channel();
    let (finished, stopped) = mpsc::channel();
    let thread = thread::spawn(move || {
        let mut worker = Worker::new(link, stopping, Instant::now);
        worker.set(bass(2.0));
        ready.send(()).unwrap();
        worker.run(&prefs);
        finished.send(()).unwrap();
    });
    let engine = Engine {
        desired,
        status: Arc::new(Mutex::new(Status::new(State::Off))),
        thread: Some(thread),
        shutdown,
    };
    started.recv_timeout(Duration::from_secs(1)).unwrap();
    engine.request_stop();
    let result = stopped.recv_timeout(Duration::from_millis(500));
    drop(engine);
    result.unwrap();
    assert!(called(&fake, Request::Stop));
}

#[test]
fn failed_link_checks_ownership_before_the_scheduled_scan() {
    let fake = FakeLink::default();
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    worker.set(bass(2.0), now);
    {
        let mut fake = fake.lock().unwrap();
        fake.events.clear();
        fake.broken = true;
        fake.busy = true;
    }
    worker.tick(now + Duration::from_secs(2));
    assert!(called(&fake, Request::Version));
    assert_eq!(worker.status.state, State::InUse);
}

#[test]
fn immediate_restart_after_stop_sees_no_previous_child() {
    let fake = FakeLink::default();
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    worker.set(bass(2.0), now);
    worker.set(bass(0.0), now);
    worker.tick(now + Duration::from_secs(1));
    worker.set(bass(2.0), now + Duration::from_secs(1));
    assert!(fake.lock().unwrap().events.windows(4).any(|events| events
        == [
            Event::Call(Request::Stop),
            Event::Close,
            Event::Wait,
            Event::Launch,
        ]));
}

#[test]
fn shutdown_during_start_sends_stop_without_applying_more_settings() {
    let fake = FakeLink::default();
    let shutdown = Arc::new(AtomicBool::new(false));
    fake.lock().unwrap().shutdown_after = Some((Request::Start, shutdown.clone()));
    let mut worker = Worker::new(fake.clone(), shutdown, Instant::now);
    worker.set(full());
    assert_eq!(
        fake.lock().unwrap().events,
        [
            Event::Launch,
            Event::Greeting,
            Event::Subscribe,
            Event::Call(Request::Start),
            Event::Call(Request::Stop),
            Event::Close,
            Event::Wait,
        ]
    );
}

#[test]
fn start_and_device_commands_get_the_long_reply_timeout() {
    let fake = FakeLink::default();
    let mut worker = TestWorker::new(fake.clone());
    worker.set(full(), Instant::now());
    let fake = fake.lock().unwrap();
    for (request, timeout) in &fake.timeouts {
        let long = matches!(
            request,
            Request::Start
                | Request::PlaybackMode
                | Request::Output(_)
                | Request::ChatOutput(_)
                | Request::Input(_)
        );
        assert_eq!(
            *timeout,
            Duration::from_secs(if long { 30 } else { 2 }),
            "{request:?}"
        );
    }
}

#[test]
fn required_startup_rejections_stop_the_child() {
    for rejected in [
        Request::Start,
        Request::PlaybackMode,
        Request::Output("Speakers".into()),
    ] {
        let fake = FakeLink::default();
        fake.lock().unwrap().rejected = Some(rejected);
        let mut worker = TestWorker::new(fake.clone());
        worker.set(full(), Instant::now());
        assert!(matches!(worker.status.state, State::Failed(_)));
        assert!(called(&fake, Request::Stop));
        assert!(!called(&fake, Request::Bass(2.0)));
    }
}

/// NGENUITY is not installed: every way to reach the engine is a test failure.
struct NotInstalled;

impl Launcher for NotInstalled {
    fn available(&self) -> Result<(), String> {
        Err("Install NGENUITY.".into())
    }
    fn in_use(&self) -> Result<bool, String> {
        panic!("looked for a running engine")
    }
    fn endpoints(&mut self) -> Result<Endpoints, String> {
        panic!("looked for audio devices")
    }
    fn launch(&mut self) -> Result<Box<dyn Child>, String> {
        panic!("launched an engine")
    }
}

#[test]
fn nothing_starts_without_ngenuity() {
    let now = Rc::new(Cell::new(Instant::now()));
    let clock = now.clone();
    let mut worker = Worker::new(NotInstalled, Arc::new(AtomicBool::new(false)), move || {
        clock.get()
    });
    for want in [full(), SoundPrefs::neutral(), full()] {
        worker.set(want);
        for _ in 0..20 {
            now.set(now.get() + Duration::from_secs(5));
            worker.tick();
        }
        assert_eq!(
            worker.status.state,
            State::Unavailable("Install NGENUITY.".into())
        );
    }
}

#[cfg(windows)]
#[test]
fn a_missing_install_is_named_and_cannot_launch() {
    let mut missing = process::Windows::without_install();
    assert!(missing
        .available()
        .unwrap_err()
        .contains("Install NGENUITY"));
    assert!(missing.launch().is_err());
}

#[test]
fn restore_stops_the_engine_without_applying_everywhere() {
    check_restore(false);
    check_restore(true);
}

fn check_restore(running: bool) {
    let fake = FakeLink::default();
    let (desired, prefs) = mpsc::channel();
    let shutdown = Arc::new(AtomicBool::new(false));
    let link = fake.clone();
    let stopping = shutdown.clone();
    let (ready, started) = mpsc::channel();
    let thread = thread::spawn(move || {
        let mut worker = Worker::new(link, stopping, Instant::now);
        if running {
            worker.set(bass(2.0));
        }
        ready.send(()).unwrap();
        worker.run(&prefs);
    });
    let engine = Engine {
        desired,
        status: Arc::new(Mutex::new(Status::new(State::Off))),
        thread: Some(thread),
        shutdown,
    };
    let mut everywhere = Profile::new("Everywhere");
    everywhere.devices.entry(DEVICE.into()).or_default().sound = Some(bass(1.0));
    started.recv_timeout(Duration::from_secs(2)).unwrap();
    engine.restore(&everywhere, Duration::from_secs(2));
    drop(engine);
    assert!(!called(&fake, Request::Bass(1.0)));
    assert_eq!(launches(&fake), usize::from(running));
    assert_eq!(called(&fake, Request::Stop), running);
}

#[test]
fn rejected_setting_keeps_running_and_is_retried_only_if_changed() {
    let fake = FakeLink::default();
    fake.lock().unwrap().rejected = Some(Request::Bass(2.0));
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    worker.set(bass(2.0), now);
    assert!(matches!(worker.status.state, State::Running { .. }));
    assert!(called(&fake, Request::Eq([0.0; 10])));
    assert_eq!(
        worker.status.rejected_settings,
        [Arc::from("The engine refused the bass setting.")]
    );
    fake.lock().unwrap().events.clear();
    worker.set(
        SoundPrefs {
            surround: Some(true),
            ..bass(2.0)
        },
        now,
    );
    assert!(!called(&fake, Request::Bass(2.0)));
    worker.set(bass(3.0), now);
    assert!(called(&fake, Request::Bass(3.0)));
    assert!(worker.status.rejected_settings.is_empty());
}
