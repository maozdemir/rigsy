use super::*;

#[derive(Debug, PartialEq, Eq)]
enum Event {
    Read,
    Write,
    Pause,
    Resume,
}

struct Usb(Sender<Event>, Arc<Mutex<()>>);

impl Transport for Usb {
    fn send(&mut self, _: &Report) -> Result<(), TransportError> {
        self.0.send(Event::Write).unwrap();
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        self.0.send(Event::Read).unwrap();
        Ok(None)
    }

    fn pause(&mut self) {
        self.0.send(Event::Pause).unwrap();
    }

    fn resume(&mut self) -> Result<(), TransportError> {
        assert!(
            self.1.try_lock().is_err(),
            "resume ran outside the scan gate"
        );
        self.0.send(Event::Resume).unwrap();
        Ok(())
    }
}

struct LocalHub(Mutex<()>);

impl headset_eq::HubLock for LocalHub {
    type Lease<'a> = std::sync::MutexGuard<'a, ()>;

    fn try_acquire(&self) -> Result<Option<Self::Lease<'_>>, String> {
        Ok(self.0.try_lock().ok())
    }
}

#[test]
fn scans_do_not_trigger_ownership_checks_or_reopen_usb() {
    let (usb, events) = mpsc::channel();
    let (commands, rx) = mpsc::channel();
    let gate = Arc::new(Mutex::new(()));
    let eq = headset_eq::Control::new((0, 0), Default::default(), gate.clone(), Default::default());
    let model = catalog::by_slug(crate::engine::DEVICE).unwrap();
    let hub = LocalHub(Mutex::new(()));
    let seen = thread::scope(|s| {
        let scan = gate.lock().unwrap();
        let probe = hub.0.lock().unwrap();
        let worker = s.spawn(|| {
            let status = Arc::new(RwLock::new(Status::new(Link::Ready)));
            Worker::new(model, Box::new(Usb(usb, gate.clone())), status)
                .serve(rx, Some(&eq), &hub, |_, _| panic!("unexpected job"))
        });
        // Model a scan at startup, then repeated scans through the same gate.
        thread::sleep(Duration::from_millis(100));
        drop(probe);
        drop(scan);
        for _ in 0..10 {
            let _scan = gate.lock().unwrap();
            let _probe = hub.0.lock().unwrap();
            thread::sleep(Duration::from_millis(10));
        }
        thread::sleep(Duration::from_millis(400));
        commands.send(Cmd::Stop).unwrap();
        worker.join().unwrap().unwrap();
        events.try_iter().collect::<Vec<_>>()
    });
    assert!(seen.contains(&Event::Read));
    assert!(!seen.contains(&Event::Pause) && !seen.contains(&Event::Resume));
}

#[test]
fn one_busy_check_does_not_pause_an_idle_worker() {
    struct OneCollision(Mutex<usize>);
    impl headset_eq::HubLock for OneCollision {
        type Lease<'a> = ();

        fn try_acquire(&self) -> Result<Option<()>, String> {
            let mut checks = self.0.lock().unwrap();
            *checks += 1;
            Ok((*checks != 1).then_some(()))
        }
    }
    let (usb, events) = mpsc::channel();
    let (commands, rx) = mpsc::channel();
    let gate = Arc::new(Mutex::new(()));
    let eq = headset_eq::Control::new((0, 0), Default::default(), gate.clone(), Default::default());
    let model = catalog::by_slug(crate::engine::DEVICE).unwrap();
    let lock = OneCollision(Mutex::new(0));
    thread::scope(|s| {
        let worker = s.spawn(|| {
            let status = Arc::new(RwLock::new(Status::new(Link::Ready)));
            Worker::new(model, Box::new(Usb(usb, gate)), status)
                .serve(rx, Some(&eq), &lock, |_, _| panic!("unexpected job"))
        });
        thread::sleep(Duration::from_millis(625));
        commands.send(Cmd::Stop).unwrap();
        worker.join().unwrap().unwrap();
    });
    let seen = events.try_iter().collect::<Vec<_>>();
    assert!(seen.contains(&Event::Read));
    assert!(!seen.contains(&Event::Pause) && !seen.contains(&Event::Resume));
    // Up to three checks, plus the second look after the collision.
    assert!((3..=4).contains(&*lock.0.lock().unwrap()));
}

#[test]
fn two_workers_can_poll_idly_but_their_jobs_cannot_overlap() {
    let hub = Arc::new(LocalHub(Mutex::new(())));
    let (started, jobs) = mpsc::channel();
    let model = catalog::by_slug(crate::engine::DEVICE).unwrap();
    let spawn = |id| {
        let (usb, events) = mpsc::channel();
        let (commands, rx) = mpsc::channel();
        let gate = Arc::new(Mutex::new(()));
        let eq = Arc::new(headset_eq::Control::new((0, 0), Default::default(), gate.clone(), Default::default()));
        eq.set_link_confirmed(true);
        let status = Arc::new(RwLock::new(Status::new(Link::Ready)));
        let control = eq.clone();
        let hub = hub.clone();
        let started = started.clone();
        let (finish, release) = mpsc::channel();
        let worker = thread::spawn(move || {
            Worker::new(model, Box::new(Usb(usb, gate)), status)
                .serve(rx, Some(&control), &*hub, |_, _| {
                    started.send(id).unwrap();
                    release.recv_timeout(Duration::from_secs(5)).unwrap();
                    Ok(())
                })
                .unwrap();
        });
        (eq, events, commands, finish, worker)
    };
    let (first, first_events, first_commands, finish_first, first_worker) = spawn(1);
    let (second, second_events, second_commands, finish_second, second_worker) = spawn(2);
    thread::sleep(Duration::from_millis(900));
    for events in [&first_events, &second_events] {
        let seen = events.try_iter().collect::<Vec<_>>();
        assert!(seen.contains(&Event::Read));
        assert!(!seen.contains(&Event::Pause) && !seen.contains(&Event::Resume));
    }

    first.set(Some([1.0; 10]));
    assert_eq!(jobs.recv_timeout(Duration::from_secs(2)), Ok(1));
    second.set(Some([2.0; 10]));
    while second_events.recv_timeout(Duration::from_secs(1)).unwrap() != Event::Pause {}
    assert_eq!(jobs.recv_timeout(Duration::from_millis(1200)), Err(RecvTimeoutError::Timeout));
    finish_first.send(()).unwrap();
    assert_eq!(second_events.recv_timeout(Duration::from_secs(1)), Ok(Event::Resume));
    while second_events.recv_timeout(Duration::from_secs(1)).unwrap() != Event::Read {}
    second.set_link_confirmed(true);
    assert_eq!(jobs.recv_timeout(Duration::from_secs(1)), Ok(2));
    finish_second.send(()).unwrap();
    first_commands.send(Cmd::Stop).unwrap();
    second_commands.send(Cmd::Stop).unwrap();
    first_worker.join().unwrap();
    second_worker.join().unwrap();
}

struct FirstReply {
    ready: Instant,
    replies: std::vec::IntoIter<Vec<u8>>,
}

impl FirstReply {
    fn new(ready: Instant) -> Self {
        Self {
            ready,
            replies: vec![
                vec![0x0d, 0, 0, 0, 12, 1],
                vec![0x0c, 2, 3, 1, 0, 0x06, 85, 0],
            ].into_iter(),
        }
    }
}

impl Transport for FirstReply {
    fn send(&mut self, _: &Report) -> Result<(), TransportError> {
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        Ok((Instant::now() >= self.ready).then(|| self.replies.next()).flatten())
    }
}

#[test]
fn settle_waits_for_a_slow_first_headset_reply() {
    let shared = Arc::new(Shared::default());
    let (stop, _) = mpsc::channel();
    let manager = Manager { shared: shared.clone(), stop, scanner: None };
    let model = catalog::by_slug(crate::engine::DEVICE).unwrap();
    let eq = Arc::new(headset_eq::Control::new(
        model.usb_ids[0], shared.shutdown.clone(), shared.scan_gate.clone(), Default::default(),
    ));
    let device = Device::spawn(
        model.slug.into(),
        model,
        "fake:slow".into(),
        Ok(Box::new(FirstReply::new(Instant::now() + Duration::from_millis(600)))),
        Some(eq.clone()),
    );
    shared.devices.lock().unwrap().push(device.clone());
    shared.scanned.store(true, Ordering::Release);
    manager.settle();
    let status = device.status();
    assert_eq!(status.link, Link::Ready);
    assert_eq!(status.battery, Some(85));
    assert!(eq.link_confirmed());
}

#[test]
fn a_mutex_error_disables_only_the_equalizer() {
    struct AccessDenied;
    impl headset_eq::HubLock for AccessDenied {
        type Lease<'a> = ();

        fn try_acquire(&self) -> Result<Option<()>, String> {
            Err("Access denied".into())
        }
    }
    let (commands, rx) = mpsc::channel();
    let eq = headset_eq::Control::new((0, 0), Default::default(), Default::default(), Default::default());
    eq.set(Some([1.0; 10]));
    let model = catalog::by_slug(crate::engine::DEVICE).unwrap();
    let status = Arc::new(RwLock::new(Status::new(Link::Ready)));
    let mut worker = Worker::new(model, Box::new(FirstReply::new(Instant::now())), status.clone());
    thread::scope(|s| {
        let worker = s.spawn(|| worker.serve(rx, Some(&eq), &AccessDenied, |_, _| panic!("unexpected job")));
        let deadline = Instant::now() + Duration::from_secs(1);
        while status.read().unwrap().battery.is_none() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        let _ = commands.send(Cmd::Stop);
        worker.join().unwrap().unwrap();
    });
    assert_eq!(status.read().unwrap().battery, Some(85));
    assert!(matches!(eq.snapshot().0, headset_eq::Status::Failed(why) if why.contains("Access denied")));
}

#[test]
fn a_free_idle_check_resets_the_hub_wait_timer() {
    let (usb, events) = mpsc::channel();
    let (commands, rx) = mpsc::channel();
    let gate = Arc::new(Mutex::new(()));
    let eq = headset_eq::Control::new((0, 0), Default::default(), gate.clone(), Default::default());
    eq.set(Some([1.0; 10]));
    let busy_since = Instant::now() + Duration::from_secs(2);
    eq.wait_for_hub(busy_since);
    let model = catalog::by_slug(crate::engine::DEVICE).unwrap();
    thread::scope(|s| {
        let worker = s.spawn(|| {
            let status = Arc::new(RwLock::new(Status::new(Link::Asleep)));
            Worker::new(model, Box::new(Usb(usb, gate)), status)
                .serve(rx, Some(&eq), &headset_eq::IdleHubLock, |_, _| panic!("unexpected job"))
        });
        assert_eq!(events.recv_timeout(Duration::from_secs(1)), Ok(Event::Read));
        eq.wait_for_hub(busy_since + Duration::from_secs(30));
        commands.send(Cmd::Stop).unwrap();
        worker.join().unwrap().unwrap();
    });
    assert_eq!(eq.snapshot().0, headset_eq::Status::WaitingForHeadset);
}

#[test]
fn usb_is_quiet_until_the_job_releases_it_even_on_error_panic_and_shutdown() {
    for outcome in ["success", "error", "panic", "shutdown"] {
        let (usb, events) = mpsc::channel();
        let (commands, rx) = mpsc::channel();
        let (ready, running) = mpsc::channel();
        let (end, release) = mpsc::channel();
        let shutdown = Arc::new(OnceLock::new());
        let gate = Arc::new(Mutex::new(()));
        let eq = Arc::new(headset_eq::Control::new(
            (0x03f0, 0x02cc),
            shutdown.clone(),
            gate.clone(),
            Default::default(),
        ));
        eq.set_link_confirmed(true);
        eq.set(Some([1.0; 10]));
        let control = eq.clone();
        let resume_gate = gate.clone();
        let model = catalog::by_slug(crate::engine::DEVICE).unwrap();
        let worker = thread::spawn(move || {
            let status = Arc::new(RwLock::new(Status::new(Link::Ready)));
            Worker::new(model, Box::new(Usb(usb, resume_gate)), status)
                .serve(rx, Some(&control), &headset_eq::IdleHubLock, |_, job| {
                    ready.send(()).unwrap();
                    if outcome == "shutdown" {
                        while !(job.cancelled)() {
                            thread::sleep(Duration::from_millis(5));
                        }
                        return Err("cancelled".into());
                    }
                    release.recv_timeout(Duration::from_secs(2)).unwrap();
                    match outcome {
                        "panic" => panic!("fake hub panicked"),
                        "error" => Err("fake hub error".into()),
                        _ => Ok(()),
                    }
                })
                .unwrap();
        });
        running.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(events.try_iter().last(), Some(Event::Pause));
        commands
            .send(Cmd::Headset(Setting::MicMuted(true)))
            .unwrap();
        assert_eq!(
            events.recv_timeout(Duration::from_millis(80)),
            Err(RecvTimeoutError::Timeout)
        );
        assert!(gate.try_lock().is_err());
        if outcome == "shutdown" {
            let now = Instant::now();
            shutdown.set(now).unwrap();
            worker.join().unwrap();
            assert!(now.elapsed() < Duration::from_secs(3));
            assert_eq!(
                events.try_iter().collect::<Vec<_>>(),
                [Event::Resume, Event::Write]
            );
        } else {
            end.send(()).unwrap();
            // Fresh polling and queries resume even if the hub panicked.
            assert_eq!(
                events.recv_timeout(Duration::from_secs(1)),
                Ok(Event::Resume)
            );
            let mut seen = Vec::new();
            while !(seen.contains(&Event::Read) && seen.contains(&Event::Write)) {
                seen.push(events.recv_timeout(Duration::from_secs(1)).unwrap());
            }
            commands.send(Cmd::Stop).unwrap();
            worker.join().unwrap();
        }
        assert!(gate.try_lock().is_ok());
        let status = eq.snapshot().0;
        assert!(match outcome {
            "success" => status == headset_eq::Status::Saved,
            _ => matches!(status, headset_eq::Status::Failed(_)),
        });
    }
}

#[test]
fn pending_eq_waits_for_the_headset_to_wake() {
    let (usb, events) = mpsc::channel();
    let (commands, rx) = mpsc::channel();
    let gate = Arc::new(Mutex::new(()));
    let eq = Arc::new(headset_eq::Control::new(
        (0x03f0, 0x02cc),
        Default::default(),
        gate.clone(),
        Default::default(),
    ));
    eq.set(Some([1.0; 10]));
    let control = eq.clone();
    let status = Arc::new(RwLock::new(Status::new(Link::Ready)));
    let model = catalog::by_slug(crate::engine::DEVICE).unwrap();
    let (applied, applied_rx) = mpsc::channel();
    let worker = thread::spawn(move || {
        Worker::new(model, Box::new(Usb(usb, gate)), status)
            .serve(rx, Some(&control), &headset_eq::IdleHubLock, |_, _| {
                applied.send(()).unwrap();
                Ok(())
            })
            .unwrap();
    });
    assert_eq!(
        applied_rx.recv_timeout(Duration::from_millis(1250)),
        Err(RecvTimeoutError::Timeout)
    );
    assert!(!events.try_iter().any(|event| event == Event::Pause));
    assert_eq!(eq.snapshot().0, headset_eq::Status::WaitingForHeadset);
    eq.set_link_confirmed(true);
    applied_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    commands.send(Cmd::Stop).unwrap();
    worker.join().unwrap();
    assert_eq!(eq.snapshot().0, headset_eq::Status::Saved);
}

#[test]
fn another_halyard_pauses_idle_usb_and_a_pending_job_waits_cancellably() {
    for cancel in [false, true] {
        let (usb, events) = mpsc::channel();
        let (commands, rx) = mpsc::channel();
        let (applied, applied_rx) = mpsc::channel();
        let gate = Arc::new(Mutex::new(()));
        let shutdown = Arc::new(OnceLock::new());
        let hub = Arc::new(LocalHub(Mutex::new(())));
        let foreign_job = hub.0.lock().unwrap();
        let lock = hub.clone();
        let eq = Arc::new(headset_eq::Control::new(
            (0x03f0, 0x02cc),
            shutdown.clone(),
            gate.clone(),
            Default::default(),
        ));
        let control = eq.clone();
        let model = catalog::by_slug(crate::engine::DEVICE).unwrap();
        eq.set_link_confirmed(true);
        let status = Arc::new(RwLock::new(Status::new(Link::Ready)));
        let link = status.clone();
        let worker = thread::spawn(move || {
            Worker::new(model, Box::new(Usb(usb, gate)), status)
                .serve(rx, Some(&control), &*lock, |gains, _| {
                    applied.send(gains).unwrap();
                    Ok(())
                })
                .unwrap();
        });
        while events.recv_timeout(Duration::from_secs(1)).unwrap() != Event::Pause {}
        eq.set(Some([1.0; 10]));
        assert_eq!(
            applied_rx.recv_timeout(Duration::from_millis(1100)),
            Err(RecvTimeoutError::Timeout)
        );
        assert!(events.try_recv().is_err());
        assert_eq!(eq.snapshot().0, headset_eq::Status::Applying);
        let now = Instant::now();
        drop(foreign_job);
        if cancel {
            shutdown.set(now).unwrap();
        }
        if cancel {
            worker.join().unwrap();
            assert!(now.elapsed() < Duration::from_secs(3));
            assert!(applied_rx.try_recv().is_err());
        } else {
            assert_eq!(
                events.recv_timeout(Duration::from_secs(1)),
                Ok(Event::Resume)
            );
            // It may have turned off during the foreign job. The prior Ready
            // observation must not authorize a write after the USB pause.
            let next = events.recv_timeout(Duration::from_secs(1)).unwrap();
            assert_ne!(next, Event::Pause);
            assert_eq!(link.read().unwrap().link, Link::Ready);
            assert!(!eq.link_confirmed());
            assert!(applied_rx.try_recv().is_err());
            eq.set_link_confirmed(true);
            assert_eq!(
                applied_rx.recv_timeout(Duration::from_secs(1)),
                Ok([1.0; 10])
            );
            commands.send(Cmd::Stop).unwrap();
            worker.join().unwrap();
        }
    }
}

#[test]
fn reconnect_keeps_the_saved_eq_for_the_same_path() {
    let shared = Shared::default();
    let model = catalog::by_slug(crate::engine::DEVICE).unwrap();
    let path = "sim:reconnecting-headset";
    let gains = [1.0; 10];
    let mut config = DeviceConfig::default();
    config
        .headset
        .get_or_insert_with(Default::default)
        .equalizer = Some(gains);
    shared
        .profile
        .lock()
        .unwrap()
        .devices
        .insert(model.slug.into(), config);
    let connect = || {
        add(
            &shared,
            model,
            path.into(),
            model.usb_ids[0],
            Ok(Box::new(Sim::new(model.protocol))),
        );
        shared.devices.lock().unwrap()[0].clone()
    };
    let first = connect();
    let deadline = Instant::now() + Duration::from_secs(3);
    while first.headset_equalizer().unwrap().0 != headset_eq::Status::Saved {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    }
    first.stop();
    shared.devices.lock().unwrap().clear();
    let replacement = connect();
    assert_eq!(
        replacement.headset_equalizer(),
        Some((headset_eq::Status::Saved, Some(gains)))
    );
    replacement.stop();
}
