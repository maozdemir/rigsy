use super::*;

#[test]
fn stop_returns_while_a_stalled_worker_is_still_running() {
    let (release, stalled) = mpsc::channel::<()>();
    let (finished, result) = mpsc::channel();
    let (desired, _) = mpsc::channel();
    let mut engine = Engine {
        desired,
        status: Arc::new(Mutex::new(Status::new(State::Off))),
        shutdown: Arc::new(AtomicBool::new(false)),
        thread: Some(thread::spawn(move || {
            let _ = stalled.recv_timeout(Duration::from_secs(2));
            let _ = finished.send(());
        })),
    };
    engine.stop();
    assert!(matches!(result.try_recv(), Err(mpsc::TryRecvError::Empty)));
    release.send(()).unwrap();
    result.recv_timeout(Duration::from_secs(1)).unwrap();
}
