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
    updates.start_check();
    let (manual, result) = updates.checks.result.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(manual);
    updates.finish_check(manual, result);
    assert_eq!(calls.lock().unwrap().len(), 1);
}
