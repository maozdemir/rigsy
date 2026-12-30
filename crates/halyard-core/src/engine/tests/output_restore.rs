use super::*;
use crate::engine::output::Output;
use std::{fs, path::Path};

const ORIGINAL: [&str; 3] = ["speakers", "monitor", "call speakers"];
const VIRTUAL: [&str; 3] = ["spatial", "spatial", "chat"];

pub(super) struct FakeAudio {
    pub(super) path: PathBuf,
    defaults: [&'static str; 3],
    inactive: Option<&'static str>,
    headset: bool,
    fail: bool,
    writes: Vec<(usize, String)>,
}

impl FakeAudio {
    pub(super) fn switch_to_virtual(&mut self) {
        self.defaults = VIRTUAL;
    }
}

impl OutputAudio for FakeLink {
    fn default_output(&self, role: usize) -> Result<Option<Output>, String> {
        let fake = self.lock().unwrap();
        let id = fake.output.as_ref().unwrap().defaults[role];
        let name = match id {
            "spatial" => "NGENUITY - 8 Channel Spatial (HyperX Virtual Audio Device)",
            "chat" => "NGENUITY - Chat (HyperX Virtual Audio Device)",
            _ => id,
        };
        Ok(Some(Output {
            id: id.into(),
            name: name.into(),
        }))
    }

    fn headset_output(&mut self) -> Result<Option<String>, String> {
        Ok(self
            .lock()
            .unwrap()
            .output
            .as_ref()
            .unwrap()
            .headset
            .then(|| "headset".into()))
    }

    fn active_output(&self, id: &str) -> Result<bool, String> {
        Ok(self.lock().unwrap().output.as_ref().unwrap().inactive != Some(id))
    }

    fn set_default_output(&self, role: usize, id: &str) -> Result<(), String> {
        let mut fake = self.lock().unwrap();
        assert!(!fake.owned && !fake.busy);
        let out = fake.output.as_mut().unwrap();
        out.writes.push((role, id.into()));
        if out.fail && role == 0 {
            return Err("Access denied".into());
        }
        Ok(())
    }
}

fn fixture() -> (tempfile::TempDir, FakeLink, PathBuf) {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let path = dir.path().join("output.toml");
    let fake = FakeLink::default();
    fake.lock().unwrap().output = Some(FakeAudio {
        path: path.clone(),
        defaults: ORIGINAL,
        inactive: None,
        headset: true,
        fail: false,
        writes: Vec::new(),
    });
    (dir, fake, path)
}

fn set_audio(fake: &FakeLink, set: impl FnOnce(&mut FakeAudio)) {
    set(fake.lock().unwrap().output.as_mut().unwrap());
}

fn assert_restored(fake: &FakeLink, path: &Path, expected: &[(usize, &str)]) {
    assert_eq!(
        fake.lock().unwrap().output.as_ref().unwrap().writes,
        expected
            .iter()
            .map(|&(role, id)| (role, id.to_owned()))
            .collect::<Vec<_>>()
    );
    assert!(!path.exists());
}

#[test]
fn restores_after_stop_failed_start_crash_and_close() {
    for exit in ["stop", "start failed", "output failed", "crash", "close"] {
        let (_dir, fake, path) = fixture();
        let mut worker = TestWorker::new(fake.clone());
        let now = Instant::now();
        fake.lock().unwrap().rejected = match exit {
            "start failed" => Some(Request::Start),
            "output failed" => Some(Request::Output("Speakers".into())),
            _ => None,
        };
        worker.set(bass(2.0), now);
        match exit {
            "stop" => {
                assert!(path.is_file());
                // The engine restored this default itself, and the user chose another.
                set_audio(&fake, |out| {
                    out.defaults = ["speakers", "new speakers", "chat"]
                });
                worker.set(SoundPrefs::neutral(), now);
                worker.tick(now + Duration::from_secs(1));
                assert_restored(&fake, &path, &[(2, "call speakers")]);
                continue;
            }
            "crash" => {
                fake.lock().unwrap().crashed = true;
                worker.tick(now + Duration::from_secs(2));
            }
            "close" => {
                let (tx, rx) = mpsc::channel();
                drop(tx);
                worker.run(&rx);
            }
            _ => assert!(matches!(worker.status.state, State::Failed(_))),
        }
        assert_restored(
            &fake,
            &path,
            &[(0, ORIGINAL[0]), (1, ORIGINAL[1]), (2, ORIGINAL[2])],
        );
    }
}

#[test]
fn remembers_headset_instead_of_virtual_and_falls_back_if_saved_output_disappears() {
    let (_dir, fake, path) = fixture();
    set_audio(&fake, |out| out.defaults[0] = "spatial");
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    worker.set(bass(2.0), now);
    assert!(fs::read_to_string(&path).unwrap().contains("headset"));
    set_audio(&fake, |out| out.inactive = Some("monitor"));
    worker.set(SoundPrefs::neutral(), now);
    worker.tick(now + Duration::from_secs(1));
    assert_restored(
        &fake,
        &path,
        &[(0, "headset"), (1, "headset"), (2, ORIGINAL[2])],
    );
}

#[test]
fn recovers_on_startup_without_a_headset_and_waits_for_another_engine() {
    for busy in [false, true] {
        let (_dir, fake, path) = fixture();
        fs::write(&path, "ids = [\"speakers\", \"\", \"call speakers\"]\n").unwrap();
        {
            let mut fake = fake.lock().unwrap();
            fake.busy = busy;
            fake.endpoints = Some(Endpoints::default());
            let out = fake.output.as_mut().unwrap();
            out.defaults = ["spatial", "monitor", "chat"];
            out.headset = false;
        }
        let mut worker = TestWorker::new(fake.clone());
        if busy {
            assert!(path.is_file());
            assert!(fake
                .lock()
                .unwrap()
                .output
                .as_ref()
                .unwrap()
                .writes
                .is_empty());
            fake.lock().unwrap().busy = false;
            let later = worker.now.get() + Duration::from_secs(6);
            worker.tick(later);
        }
        assert_restored(&fake, &path, &[(0, ORIGINAL[0]), (2, ORIGINAL[2])]);
    }
}

#[test]
fn set_failure_keeps_journal_and_does_not_skip_other_roles_or_hold_up_closing() {
    let (_dir, fake, path) = fixture();
    set_audio(&fake, |out| out.fail = true);
    let mut worker = TestWorker::new(fake.clone());
    worker.set(bass(2.0), Instant::now());
    let (tx, rx) = mpsc::channel();
    drop(tx);
    worker.run(&rx);
    assert!(path.is_file());
    assert_eq!(
        fake.lock().unwrap().output.as_ref().unwrap().writes,
        [(0, ORIGINAL[0].into()), (1, ORIGINAL[1].into()), (2, ORIGINAL[2].into())],
    );
    assert_eq!(
        worker.status.output_warning,
        Some("Choose your headset in Windows sound settings.")
    );
}

#[test]
fn start_recovers_then_refreshes_only_roles_that_succeeded() {
    let (_dir, fake, path) = fixture();
    fs::write(&path, "ids = ['old speakers', 'monitor', 'call speakers']").unwrap();
    set_audio(&fake, |out| {
        out.defaults = ["spatial", "new monitor", "chat"];
        out.fail = true;
    });
    let mut worker = TestWorker::new(fake.clone());
    worker.set(bass(2.0), Instant::now());
    let contents = fs::read_to_string(&path).unwrap();
    assert!(contents.contains("old speakers"));
    assert!(contents.contains("new monitor"));
    assert!(matches!(worker.status.state, State::Running { .. }));
}

#[test]
fn corrupt_journal_uses_headset_and_is_removed_on_success() {
    let (_dir, fake, path) = fixture();
    fs::write(&path, "corrupt").unwrap();
    set_audio(&fake, FakeAudio::switch_to_virtual);
    let worker = TestWorker::new(fake.clone());
    assert_restored(&fake, &path, &[(0, "headset"), (1, "headset"), (2, "headset")]);
    assert!(worker.status.output_warning.is_none());
}

#[test]
fn failed_restore_retries_and_clears_warning_when_audio_is_back() {
    for removed in [false, true] {
        let (_dir, fake, path) = fixture();
        fs::write(&path, "ids = ['speakers', 'monitor', 'call speakers']").unwrap();
        set_audio(&fake, |out| {
            out.switch_to_virtual();
            out.fail = true;
        });
        let mut worker = TestWorker::new(fake.clone());
        assert!(worker.status.output_warning.is_some());
        if removed {
            fs::remove_file(&path).unwrap();
        } else {
            set_audio(&fake, |out| out.defaults = ORIGINAL);
        }
        worker.tick(Instant::now() + Duration::from_secs(6));
        assert!(worker.status.output_warning.is_none());
        assert!(!path.exists());
    }
}

#[test]
fn numbered_virtual_output_is_recognized() {
    assert!(output::is_virtual("Chat (2- HyperX Virtual Audio Device)"));
    assert!(output::is_virtual("Chat (12- HyperX Virtual Audio Device)"));
    assert!(!output::is_virtual("Chat (USB- HyperX Virtual Audio Device)"));
}

#[test]
fn shutdown_rechecks_engine_before_restoring() {
    for remaining in [2, usize::MAX] {
        let (_dir, fake, path) = fixture();
        let shutdown = Arc::new(AtomicBool::new(false));
        let mut worker = Worker::new(fake.clone(), shutdown.clone(), Instant::now);
        worker.set(bass(2.0));
        fake.lock().unwrap().busy_checks = Cell::new(remaining);
        shutdown.store(true, Ordering::Release);
        let start = Instant::now();
        worker.run(&mpsc::channel().1);
        assert!(start.elapsed() >= Duration::from_millis(100));
        assert!(start.elapsed() < Duration::from_secs(1));
        if remaining == 2 {
            assert_restored(&fake, &path, &[(0, ORIGINAL[0]), (1, ORIGINAL[1]), (2, ORIGINAL[2])]);
        } else {
            assert!(path.is_file());
        }
    }
}

#[test]
fn shutdown_during_a_failed_update_has_one_restore_retry_window() {
    let (_dir, fake, path) = fixture();
    let shutdown = Arc::new(AtomicBool::new(false));
    let mut worker = Worker::new(fake.clone(), shutdown.clone(), Instant::now);
    worker.set(bass(2.0));
    {
        let mut fake = fake.lock().unwrap();
        fake.busy_checks.set(usize::MAX);
        fake.shutdown_after = Some((Request::Bass(3.0), shutdown));
        fake.broken = true;
    }
    worker.set(bass(3.0));
    worker.run(&mpsc::channel().1);
    let checks = usize::MAX - fake.lock().unwrap().busy_checks.get();
    assert!(checks <= 11, "shutdown checked engine ownership {checks} times");
    assert!(path.is_file());
}

#[test]
fn stop_keeps_the_journal_while_another_engine_runs() {
    let (_dir, fake, path) = fixture();
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    worker.set(bass(2.0), now);
    fake.lock().unwrap().busy = true;
    worker.set(SoundPrefs::neutral(), now);
    worker.tick(now + Duration::from_secs(1));
    assert!(path.is_file());
    assert!(fake
        .lock()
        .unwrap()
        .output
        .as_ref()
        .unwrap()
        .writes
        .is_empty());
    fake.lock().unwrap().busy = false;
    worker.tick(now + Duration::from_secs(6));
    assert_restored(
        &fake,
        &path,
        &[(0, ORIGINAL[0]), (1, ORIGINAL[1]), (2, ORIGINAL[2])],
    );
}
