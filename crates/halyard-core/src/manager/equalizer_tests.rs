use super::*;

#[derive(Debug, PartialEq, Eq)]
enum Event {
    Read,
    Write,
    Pause,
    Resume,
}

struct Usb(Sender<Event>);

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
        let shutdown = Arc::new(AtomicBool::new(false));
        let gate = Arc::new(Mutex::new(()));
        let eq = Arc::new(headset_eq::Control::new(
            (0x03f0, 0x02cc),
            shutdown.clone(),
            gate.clone(),
            Default::default(),
        ));
        eq.set(Some([1.0; 10]));
        let control = eq.clone();
        let model = catalog::by_slug(crate::engine::DEVICE).unwrap();
        let worker = thread::spawn(move || {
            let status = Arc::new(RwLock::new(Status::new(Link::Ready)));
            Worker::new(model, Box::new(Usb(usb)), status)
                .serve(rx, Some(&control), |_, cancelled, _| {
                    ready.send(()).unwrap();
                    if outcome == "shutdown" {
                        while !cancelled() {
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
            .send(Cmd::Headset(Setting::Sidetone(true)))
            .unwrap();
        assert_eq!(
            events.recv_timeout(Duration::from_millis(80)),
            Err(RecvTimeoutError::Timeout)
        );
        assert!(gate.try_lock().is_err());
        if outcome == "shutdown" {
            let now = Instant::now();
            shutdown.store(true, Ordering::Release);
            worker.join().unwrap();
            assert!(now.elapsed() < Duration::from_secs(3));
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
