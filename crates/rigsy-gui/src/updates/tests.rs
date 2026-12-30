use super::*;
use rigsy_core::updater::Http;
use std::{
    io::{self, Read},
    sync::{Arc, Mutex},
};

struct FakeHttp(Arc<Mutex<Vec<String>>>);

impl Http for FakeHttp {
    fn get(&self, url: &str, _: Duration) -> io::Result<Box<dyn Read>> {
        self.0.lock().unwrap().push(url.to_owned());
        Err(io::Error::other("unreachable"))
    }
}

#[test]
fn demo_has_no_updater() {
    assert!(Updates::new(true, true, &egui::Context::default()).is_none());
}

#[test]
fn automatic_failure_stays_silent_but_manual_failure_is_shown() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let checks = Checks::start(FakeHttp(calls.clone()), true, Duration::ZERO, egui::Context::default());
    let mut updates = Updates::with_checks(checks);
    assert!(updates.check_status().is_none());
    for manual in [false, true] {
        if manual {
            updates.start_check();
            assert_eq!(updates.check_status(), Some("Checking…"));
        }
        let (was_manual, result) = updates.checks.result.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(was_manual, manual);
        updates.finish_check(was_manual, result);
        assert_eq!(updates.check_status(), manual.then_some("Could not check for updates."));
    }
    assert_eq!(
        calls.lock().unwrap().as_slice(),
        [
            "https://api.github.com/repos/maozdemir/rigsy/releases/latest",
            "https://api.github.com/repos/maozdemir/rigsy/releases/latest",
        ]
    );
}

#[test]
fn turning_checks_off_still_allows_check_now() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let checks = Checks::start(FakeHttp(calls.clone()), false, Duration::ZERO, egui::Context::default());
    let mut updates = Updates::with_checks(checks);
    assert!(matches!(
        updates.checks.result.recv_timeout(Duration::from_millis(100)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
    ));
    updates.start_check();
    let (manual, result) = updates.checks.result.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(manual);
    updates.finish_check(manual, result);
    assert_eq!(calls.lock().unwrap().len(), 1);
}

fn release(tag: &str) -> Option<Release> {
    struct Metadata(String);
    impl Http for Metadata {
        fn get(&self, _: &str, _: Duration) -> io::Result<Box<dyn Read>> {
            Ok(Box::new(io::Cursor::new(self.0.clone().into_bytes())))
        }
    }
    let data = format!(r#"{{"draft":false,"prerelease":false,"tag_name":"{tag}"}}"#);
    rigsy_core::updater::check(&Metadata(data), RUNNING).unwrap()
}

fn idle_updates() -> Updates {
    let (request, _) = std::sync::mpsc::channel();
    let (_, result) = std::sync::mpsc::channel();
    Updates::with_checks(Checks { request, result })
}

fn transfer() -> (Transfer, std::sync::mpsc::Sender<io::Result<Verified>>) {
    let (send, result) = std::sync::mpsc::channel();
    (Transfer { cancelled: Arc::default(), bytes: Arc::default(), size: 1, result }, send)
}

#[test]
fn manual_result_and_new_version_undo_hide() {
    let mut updates = idle_updates();
    updates.finish_check(false, Ok(release("v90.0.0")));
    updates.hidden = true;
    updates.finish_check(false, Ok(release("v90.0.0")));
    assert!(updates.hidden);
    updates.finish_check(true, Ok(release("v90.0.0")));
    assert!(!updates.hidden);
    updates.hidden = true;
    updates.finish_check(false, Ok(release("v91.0.0")));
    assert!(!updates.hidden);
}

#[test]
fn changed_or_withdrawn_release_cancels_download_and_keeps_its_error() {
    for next in [release("v91.0.0"), None] {
        let mut updates = idle_updates();
        updates.finish_check(false, Ok(release("v90.0.0")));
        let (task, send) = transfer();
        let cancelled = task.cancelled.clone();
        updates.transfer = Some(task);
        updates.finish_check(false, Ok(next));
        assert!(cancelled.load(Ordering::Relaxed));
        send.send(Err(io::Error::new(io::ErrorKind::InvalidData, "Checksum mismatch."))).unwrap();
        assert!(updates.poll().is_none());
        assert_eq!(updates.transfer_note.as_deref(), Some("Checksum mismatch."));
    }
}

#[test]
fn dropping_a_transfer_cancels_it() {
    let (task, _send) = transfer();
    let cancelled = task.cancelled.clone();
    drop(task);
    assert!(cancelled.load(Ordering::Relaxed));
}

#[test]
fn enable_and_disable_change_a_running_worker() {
    use std::time::SystemTime;

    let elapsed = Arc::new(AtomicU64::new(0));
    let clock = elapsed.clone();
    let checks = Checks::start_with_clock(
        FakeHttp(Arc::default()), true, Duration::ZERO, egui::Context::default(),
        move || SystemTime::UNIX_EPOCH + Duration::from_secs(clock.load(Ordering::Relaxed)),
    );
    assert!(!checks.result.recv_timeout(Duration::from_secs(2)).unwrap().0);
    checks.request.send(Request::Enable(false)).unwrap();
    elapsed.store(2 * 24 * 60 * 60, Ordering::Relaxed);
    // Wake the worker after moving time beyond its daily deadline.
    checks.request.send(Request::Enable(false)).unwrap();
    assert!(matches!(
        checks.result.recv_timeout(Duration::from_millis(100)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
    ));
    checks.request.send(Request::Enable(true)).unwrap();
    assert!(!checks.result.recv_timeout(Duration::from_secs(2)).unwrap().0);
}

#[test]
fn save_failure_keeps_the_window_open_and_offers_retry() {
    let mut updates = idle_updates();
    updates.finish_check(false, Ok(release("v90.0.0")));
    let ctx = egui::Context::default();
    let mut pending = None;
    for saved in [false, true] {
        let mut output = ctx.run_ui(Default::default(), |_| {
            updates.queue_install("verified installer", saved, &mut pending, &ctx);
        });
        let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
        assert_eq!(commands.iter().any(|command| matches!(command, egui::ViewportCommand::Close)), saved);
        output.textures_delta.clear();
        assert_eq!(pending, saved.then_some("verified installer"));
        if !saved {
            assert!(updates.retry);
            assert_eq!(
                updates.transfer_note.as_deref(),
                Some("Could not save your changes. Try again after saving."),
            );
        }
    }
}
