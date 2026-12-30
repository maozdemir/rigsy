use super::*;
use crate::engine::output::{DefaultEndpoint, Direction};
use std::{fs, path::Path};

const ORIGINAL: [&str; 3] = ["speakers", "monitor", "call speakers"];
const VIRTUAL: [&str; 3] = ["spatial", "spatial", "chat"];
const ORIGINAL_MICS: [&str; 3] = ["desk mic", "webcam mic", "call mic"];
const VIRTUAL_MIC: &str = "NGENUITY - Microphone (HyperX Virtual Audio Device)";

pub(super) struct FakeAudio {
    pub(super) path: PathBuf,
    pub(super) capture: FakeDefaults,
    pub(super) render: FakeDefaults,
}

impl FakeAudio {
    fn defaults(&self, direction: Direction) -> &FakeDefaults {
        match direction {
            Direction::Render => &self.render,
            Direction::Capture => &self.capture,
        }
    }

    fn defaults_mut(&mut self, direction: Direction) -> &mut FakeDefaults {
        match direction {
            Direction::Render => &mut self.render,
            Direction::Capture => &mut self.capture,
        }
    }
}

pub(super) struct FakeDefaults {
    defaults: [&'static str; 3],
    inactive: Option<&'static str>,
    headset: bool,
    fail: bool,
    writes: Vec<(usize, String)>,
}

impl FakeDefaults {
    pub(super) fn switch_to_virtual(&mut self) {
        self.defaults = VIRTUAL;
    }

    pub(super) fn switch_to_virtual_mic(&mut self) {
        self.defaults = [VIRTUAL_MIC; 3];
    }
}

impl DefaultAudio for FakeLink {
    fn default_endpoint(
        &self,
        direction: Direction,
        role: usize,
    ) -> Result<Option<DefaultEndpoint>, String> {
        let fake = self.lock().unwrap();
        let id = fake.output.as_ref().unwrap().defaults(direction).defaults[role];
        let name = match id {
            "" => return Ok(None),
            "unreadable" => return Err("No friendly name".into()),
            "spatial" => "NGENUITY - 8 Channel Spatial (HyperX Virtual Audio Device)",
            "chat" => "NGENUITY - Chat (HyperX Virtual Audio Device)",
            _ => id,
        };
        Ok(Some(DefaultEndpoint {
            id: id.into(),
            name: name.into(),
        }))
    }

    fn headset_endpoint(&mut self, direction: Direction) -> Result<Option<String>, String> {
        let id = match direction {
            Direction::Render => "headset",
            Direction::Capture => "headset mic",
        };
        Ok(self
            .lock()
            .unwrap()
            .output
            .as_ref()
            .unwrap()
            .defaults(direction)
            .headset
            .then(|| id.into()))
    }

    fn active_endpoint(&self, direction: Direction, id: &str) -> Result<bool, String> {
        let fake = self.lock().unwrap();
        Ok(fake.output.as_ref().unwrap().defaults(direction).inactive != Some(id))
    }

    fn set_default_endpoint(&self, direction: Direction, role: usize, id: &str) -> Result<(), String> {
        let mut fake = self.lock().unwrap();
        // Only the microphone may change while Rigsy's own engine runs.
        assert!(!fake.busy && (!fake.owned || matches!(direction, Direction::Capture)));
        let out = fake.output.as_mut().unwrap().defaults_mut(direction);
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
        capture: fake_defaults(ORIGINAL_MICS),
        render: fake_defaults(ORIGINAL),
    });
    (dir, fake, path)
}

fn fake_defaults(defaults: [&'static str; 3]) -> FakeDefaults {
    FakeDefaults {
        defaults,
        inactive: None,
        headset: true,
        fail: false,
        writes: Vec::new(),
    }
}

fn set_audio(fake: &FakeLink, set: impl FnOnce(&mut FakeDefaults)) {
    set(&mut fake.lock().unwrap().output.as_mut().unwrap().render);
}

fn set_mics(fake: &FakeLink, set: impl FnOnce(&mut FakeDefaults)) {
    set(&mut fake.lock().unwrap().output.as_mut().unwrap().capture);
}

fn assert_mics(fake: &FakeLink, expected: &[(usize, &str)]) {
    set_mics(fake, |mics| {
        assert_eq!(
            mics.writes,
            expected
                .iter()
                .map(|&(role, id)| (role, id.into()))
                .collect::<Vec<_>>()
        );
    });
}

fn assert_restored(fake: &FakeLink, path: &Path, expected: &[(usize, &str)]) {
    assert_eq!(
        fake.lock().unwrap().output.as_ref().unwrap().render.writes,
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
            let out = &mut fake.output.as_mut().unwrap().render;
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
                .render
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
        fake.lock().unwrap().output.as_ref().unwrap().render.writes,
        [(0, ORIGINAL[0].into()), (1, ORIGINAL[1].into()), (2, ORIGINAL[2].into())],
    );
    assert_eq!(
        worker.status.output_warning,
        Some("Choose your headset as the output in Windows sound settings.")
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
    set_audio(&fake, FakeDefaults::switch_to_virtual);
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
        .render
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

#[test]
fn remembers_and_restores_microphones_for_all_roles() {
    let (_dir, fake, path) = fixture();
    set_mics(&fake, |mics| mics.defaults[0] = VIRTUAL_MIC);
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    worker.set(full(), now);
    let saved = fs::read_to_string(&path).unwrap();
    for id in ["headset mic", ORIGINAL_MICS[1], ORIGINAL_MICS[2]] {
        assert!(saved.contains(id), "missing microphone {id} in {saved}");
    }
    set_mics(&fake, |mics| {
        mics.defaults[1] = "user's mic";
        mics.inactive = Some(ORIGINAL_MICS[2]);
    });
    worker.set(SoundPrefs::neutral(), now);
    // Back at once, before the engine stops; Windows then reports the real microphones.
    assert_mics(&fake, &[(0, "headset mic"), (2, "headset mic")]);
    set_mics(&fake, |mics| mics.defaults = ["headset mic", "user's mic", "headset mic"]);
    worker.tick(now + Duration::from_secs(1));
    assert_mics(&fake, &[(0, "headset mic"), (2, "headset mic")]);
    assert!(!path.exists());
}

#[test]
fn takes_the_old_journal_only_once_its_engine_is_gone() {
    let (dir, fake, _) = fixture();
    let path = dir.path().join("new/engine/output.toml");
    let old = dir.path().join("old/engine/output.toml");
    let journal = "ids = ['speakers', 'monitor', 'call speakers']";
    fs::create_dir_all(old.parent().unwrap()).unwrap();
    fs::write(&old, journal).unwrap();
    {
        let mut fake = fake.lock().unwrap();
        fake.output.as_mut().unwrap().path = path.clone();
        fake.legacy_journal = Some(old.clone());
        fake.busy = true;
    }
    set_audio(&fake, FakeDefaults::switch_to_virtual);

    let mut worker = TestWorker::new(fake.clone());
    // Halyard may still be running and needs its file to restore the sound itself.
    assert_eq!(fs::read_to_string(&old).unwrap(), journal);
    assert!(!path.exists());
    set_audio(&fake, |out| assert!(out.writes.is_empty()));
    fake.lock().unwrap().busy = false;
    worker.tick(Instant::now() + Duration::from_secs(6));
    assert_restored(&fake, &path, &[(0, ORIGINAL[0]), (1, ORIGINAL[1]), (2, ORIGINAL[2])]);
    assert!(!old.exists());
}

#[test]
fn startup_prefers_the_current_journal() {
    let (dir, fake, path) = fixture();
    let old = dir.path().join("old-output.toml");
    fs::write(&old, "older journal").unwrap();
    fs::write(&path, "ids = ['speakers', 'monitor', 'call speakers']").unwrap();
    fake.lock().unwrap().legacy_journal = Some(old.clone());
    set_audio(&fake, FakeDefaults::switch_to_virtual);

    TestWorker::new(fake.clone());
    assert_restored(&fake, &path, &[(0, ORIGINAL[0]), (1, ORIGINAL[1]), (2, ORIGINAL[2])]);
    assert_eq!(fs::read_to_string(old).unwrap(), "older journal");
}

#[test]
fn a_legacy_journal_recovers_outputs_and_uses_the_headset_microphone() {
    let (_dir, fake, path) = fixture();
    fs::write(&path, "ids = ['speakers', 'monitor', 'call speakers']").unwrap();
    set_audio(&fake, FakeDefaults::switch_to_virtual);
    set_mics(&fake, FakeDefaults::switch_to_virtual_mic);
    let worker = TestWorker::new(fake.clone());
    assert_restored(
        &fake,
        &path,
        &[(0, ORIGINAL[0]), (1, ORIGINAL[1]), (2, ORIGINAL[2])],
    );
    assert_mics(
        &fake,
        &[(0, "headset mic"), (1, "headset mic"), (2, "headset mic")],
    );
    assert!(worker.status.output_warning.is_none());
}

#[test]
fn retries_only_the_failed_role_after_recovering_both_directions() {
    for capture_fails in [true, false] {
        let (_dir, fake, path) = fixture();
        fs::write(
            &path,
            "ids = ['speakers', 'monitor', 'call speakers']\n\
             inputs = ['desk mic', 'webcam mic', 'call mic']",
        )
        .unwrap();
        set_audio(&fake, |out| {
            out.switch_to_virtual();
            out.fail = !capture_fails;
        });
        set_mics(&fake, |mics| {
            mics.switch_to_virtual_mic();
            mics.fail = capture_fails;
        });
        let mut worker = TestWorker::new(fake.clone());
        assert!(path.is_file());
        let device = if capture_fails { "microphone" } else { "output" };
        assert_eq!(
            worker.status.output_warning.unwrap(),
            format!("Choose your headset as the {device} in Windows sound settings.")
        );
        assert_mics(
            &fake,
            &[(0, ORIGINAL_MICS[0]), (1, ORIGINAL_MICS[1]), (2, ORIGINAL_MICS[2])],
        );
        set_audio(&fake, |out| {
            assert_eq!(out.writes.len(), 3);
            if capture_fails {
                out.defaults = ORIGINAL;
            } else {
                out.defaults[1..].copy_from_slice(&ORIGINAL[1..]);
            }
            out.fail = false;
        });
        set_mics(&fake, |mics| {
            if capture_fails {
                mics.defaults[1..].copy_from_slice(&ORIGINAL_MICS[1..]);
            } else {
                mics.defaults = ORIGINAL_MICS;
            }
            mics.fail = false;
        });
        worker.tick(Instant::now() + Duration::from_secs(6));
        assert!(worker.status.output_warning.is_none());
        assert!(!path.exists());
        set_audio(&fake, |out| {
            assert_eq!(out.writes.len(), if capture_fails { 3 } else { 4 });
        });
        set_mics(&fake, |mics| {
            assert_eq!(mics.writes.len(), if capture_fails { 4 } else { 3 });
        });
    }
}

#[test]
fn starts_without_a_headset_microphone_or_a_default_input() {
    let (_dir, fake, path) = fixture();
    fake.lock().unwrap().endpoints = Some(Endpoints {
        input: None,
        ..available_endpoints()
    });
    set_mics(&fake, |mics| {
        mics.defaults = ["", "webcam mic", ""];
        mics.headset = false;
    });
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    worker.set(full(), now);
    assert!(matches!(worker.status.state, State::Running { .. }));
    assert!(worker.status.mic_waiting);
    assert!(fs::read_to_string(&path).unwrap().contains("webcam mic"));
    worker.set(SoundPrefs::neutral(), now);
    worker.tick(now + Duration::from_secs(1));
    assert_mics(&fake, &[]);
    assert!(!path.exists());
}

#[test]
fn an_unreadable_microphone_does_not_block_starting() {
    let (_dir, fake, path) = fixture();
    set_mics(&fake, |mics| mics.defaults[0] = "unreadable");
    let mut worker = TestWorker::new(fake.clone());
    worker.set(bass(2.0), Instant::now());
    assert!(matches!(worker.status.state, State::Running { .. }));
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains(ORIGINAL[0]) && saved.contains(ORIGINAL_MICS[1]));
}

#[test]
fn turning_only_mic_cleanup_off_restores_the_microphone_and_keeps_the_engine() {
    let (_dir, fake, path) = fixture();
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    worker.set(full(), now);
    set_mics(&fake, FakeDefaults::switch_to_virtual_mic);
    let without_cleanup = SoundPrefs {
        mic_cleanup: Some(MicCleanup::Off),
        ..full()
    };
    worker.set(without_cleanup, now);
    assert!(matches!(worker.status.state, State::Running { .. }));
    assert_mics(
        &fake,
        &[(0, ORIGINAL_MICS[0]), (1, ORIGINAL_MICS[1]), (2, ORIGINAL_MICS[2])],
    );
    set_audio(&fake, |out| assert!(out.writes.is_empty()));
    assert!(path.is_file());

    // The engine only takes the default again if it is told the microphone again.
    fake.lock().unwrap().events.clear();
    worker.set(full(), now);
    assert!(called(&fake, Request::Input("Mic".into())));
}

fn surround_only() -> SoundPrefs {
    SoundPrefs {
        mic_cleanup: Some(MicCleanup::Off),
        ..full()
    }
}

#[test]
fn cleanup_restores_the_microphone_used_just_before_it_was_turned_on() {
    let (_dir, fake, _path) = fixture();
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    worker.set(surround_only(), now);
    set_mics(&fake, |mics| mics.defaults[0] = "new mic");
    worker.set(full(), now);
    set_mics(&fake, FakeDefaults::switch_to_virtual_mic);
    worker.set(surround_only(), now);
    assert_mics(
        &fake,
        &[(0, "new mic"), (1, ORIGINAL_MICS[1]), (2, ORIGINAL_MICS[2])],
    );
}

#[test]
fn cleanup_off_restores_the_microphone_after_the_headset_microphone_disappeared() {
    let (_dir, fake, _path) = fixture();
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    worker.set(full(), now);
    set_mics(&fake, FakeDefaults::switch_to_virtual_mic);
    fake.lock().unwrap().endpoints = Some(Endpoints {
        input: None,
        ..available_endpoints()
    });
    worker.tick(now + Duration::from_secs(2));
    worker.set(surround_only(), now + Duration::from_secs(2));
    assert_mics(
        &fake,
        &[(0, ORIGINAL_MICS[0]), (1, ORIGINAL_MICS[1]), (2, ORIGINAL_MICS[2])],
    );
}

#[test]
fn turning_cleanup_back_on_after_a_failed_restore_clears_the_warning() {
    let (_dir, fake, _path) = fixture();
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    worker.set(full(), now);
    set_mics(&fake, |mics| {
        mics.switch_to_virtual_mic();
        mics.fail = true;
    });
    worker.set(surround_only(), now);
    assert!(worker.status.output_warning.is_some());
    fake.lock().unwrap().events.clear();
    worker.set(full(), now);
    assert!(worker.status.output_warning.is_none());
    assert!(called(&fake, Request::Input("Mic".into())));
}
