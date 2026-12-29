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
        let status = eq.snapshot(true).0;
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
    let status = Arc::new(RwLock::new(Status::new(Link::Asleep)));
    let link = status.clone();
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
    assert_eq!(eq.snapshot(false).0, headset_eq::Status::WaitingForHeadset);
    link.write().unwrap().link = Link::Ready;
    applied_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    commands.send(Cmd::Stop).unwrap();
    worker.join().unwrap();
    assert_eq!(eq.snapshot(true).0, headset_eq::Status::Saved);
}

#[test]
fn another_halyard_pauses_idle_usb_and_a_pending_job_waits_cancellably() {
    for cancel in [false, true] {
        struct Busy(Arc<AtomicBool>);
        impl headset_eq::HubLock for Busy {
            type Lease<'a> = ();

            fn try_acquire(&self) -> Result<Option<()>, String> {
                Ok((!self.0.load(Ordering::Acquire)).then_some(()))
            }
        }
        let (usb, events) = mpsc::channel();
        let (commands, rx) = mpsc::channel();
        let (applied, applied_rx) = mpsc::channel();
        let gate = Arc::new(Mutex::new(()));
        let shutdown = Arc::new(OnceLock::new());
        let held = Arc::new(AtomicBool::new(true));
        let lock = Busy(held.clone());
        let eq = Arc::new(headset_eq::Control::new(
            (0x03f0, 0x02cc),
            shutdown.clone(),
            gate.clone(),
            Default::default(),
        ));
        let control = eq.clone();
        let model = catalog::by_slug(crate::engine::DEVICE).unwrap();
        let status = Arc::new(RwLock::new(Status::new(Link::Ready)));
        let link = status.clone();
        let worker = thread::spawn(move || {
            Worker::new(model, Box::new(Usb(usb, gate)), status)
                .serve(rx, Some(&control), &lock, |gains, _| {
                    applied.send(gains).unwrap();
                    Ok(())
                })
                .unwrap();
        });
        assert_eq!(
            events.recv_timeout(Duration::from_secs(1)),
            Ok(Event::Pause)
        );
        eq.set(Some([1.0; 10]));
        assert_eq!(
            applied_rx.recv_timeout(Duration::from_millis(1100)),
            Err(RecvTimeoutError::Timeout)
        );
        assert!(events.try_recv().is_err());
        assert_eq!(eq.snapshot(true).0, headset_eq::Status::Applying);
        let now = Instant::now();
        if cancel {
            shutdown.set(now).unwrap();
        }
        held.store(false, Ordering::Release);
        assert_eq!(
            events.recv_timeout(Duration::from_secs(1)),
            Ok(Event::Resume)
        );
        if cancel {
            worker.join().unwrap();
            assert!(now.elapsed() < Duration::from_secs(3));
            assert!(applied_rx.try_recv().is_err());
        } else {
            // It may have turned off during the foreign job. The prior Ready
            // observation must not authorize a write after the USB pause.
            let next = events.recv_timeout(Duration::from_secs(1)).unwrap();
            assert_ne!(next, Event::Pause);
            assert_eq!(link.read().unwrap().link, Link::Asleep);
            assert!(applied_rx.try_recv().is_err());
            link.write().unwrap().link = Link::Ready;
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
