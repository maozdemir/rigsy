use std::{
    cell::Cell,
    ops::{Deref, DerefMut},
    rc::Rc,
    sync::{Arc, Mutex},
};

use super::*;
use crate::profile::{MicCleanup, Room};

struct TestWorker {
    worker: Worker<FakeLink>,
    now: Rc<Cell<Instant>>,
}

impl TestWorker {
    fn new(fake: FakeLink) -> Self {
        let now = Rc::new(Cell::new(Instant::now()));
        let clock = now.clone();
        let worker = Worker::new(fake, Arc::new(AtomicBool::new(false)), move || clock.get());
        Self { worker, now }
    }

    fn set(&mut self, want: SoundPrefs, now: Instant) {
        self.now.set(now);
        self.worker.set(want);
    }

    fn tick(&mut self, now: Instant) {
        self.now.set(now);
        self.worker.tick();
    }
}

impl Deref for TestWorker {
    type Target = Worker<FakeLink>;

    fn deref(&self) -> &Self::Target {
        &self.worker
    }
}

impl DerefMut for TestWorker {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.worker
    }
}

fn full() -> SoundPrefs {
    SoundPrefs {
        surround: Some(true),
        room: Some(Room::MidFieldB),
        distance: Some(0.4),
        width: Some((0.6, 0.8)),
        eq: Some([1.0; 10]),
        bass: Some(2.0),
        mic_cleanup: Some(MicCleanup::High),
    }
}

#[derive(Debug, PartialEq)]
enum Event {
    Launch,
    Greeting,
    Subscribe,
    Call(Request),
    Close,
    Wait,
}

#[derive(Default)]
struct Fake {
    events: Vec<Event>,
    legacy_journal: Option<PathBuf>,
    busy: bool,
    busy_checks: Cell<usize>,
    owned: bool,
    crashed: bool,
    broken: bool,
    rejected: Option<Request>,
    shutdown_after: Option<(Request, Arc<AtomicBool>)>,
    timeouts: Vec<(Request, Duration)>,
    endpoints: Option<Endpoints>,
    output: Option<output_restore::FakeAudio>,
}

type FakeLink = Arc<Mutex<Fake>>;

impl Launcher for FakeLink {
    fn available(&self) -> Result<(), String> {
        Ok(())
    }
    fn in_use(&self) -> Result<bool, String> {
        let fake = self.lock().unwrap();
        let remaining = fake.busy_checks.get();
        fake.busy_checks.set(remaining.saturating_sub(1));
        match remaining {
            1 => Err("Process check failed".into()),
            0 => Ok(fake.busy || fake.owned),
            _ => Ok(true),
        }
    }
    fn endpoints(&mut self) -> Result<Endpoints, String> {
        let fake = self.lock().unwrap();
        Ok(fake
            .endpoints
            .as_ref()
            .map_or_else(available_endpoints, |e| Endpoints {
                output: e.output.clone(),
                input: e.input.clone(),
                spatial: e.spatial,
            }))
    }
    fn launch(&mut self) -> Result<Box<dyn Child>, String> {
        let mut f = self.lock().unwrap();
        assert!(!f.owned);
        if let Some(out) = &f.output {
            assert!(out.path.is_file());
        }
        f.events.push(Event::Launch);
        f.owned = true;
        f.crashed = false;
        Ok(Box::new(self.clone()))
    }
    fn audio_journal(&self) -> Option<PathBuf> {
        self.lock().unwrap().output.as_ref().map(|out| out.path.clone())
    }
    fn legacy_audio_journal(&self) -> Option<PathBuf> {
        self.lock().unwrap().legacy_journal.clone()
    }
    fn default_audio(&mut self) -> Result<&mut dyn DefaultAudio, String> {
        Ok(self)
    }
}

impl Child for FakeLink {
    fn connect(&mut self, shutdown: &AtomicBool) -> Result<Box<dyn Transport>, String> {
        check_shutdown(shutdown).map_err(|e| e.to_string())?;
        self.lock()
            .unwrap()
            .events
            .extend([Event::Greeting, Event::Subscribe]);
        Ok(Box::new(FakeTransport(self.clone())))
    }
    fn exited(&mut self) -> Result<bool, String> {
        Ok(self.lock().unwrap().crashed)
    }
    fn competing(&self) -> Result<bool, String> {
        Ok(self.lock().unwrap().busy)
    }
    fn finish(&mut self, _shutdown: &AtomicBool) {
        let mut fake = self.lock().unwrap();
        fake.events.push(Event::Wait);
        fake.owned = false;
    }
}

struct FakeTransport(FakeLink);
impl Transport for FakeTransport {
    fn call(&mut self, req: Request, wait: Wait<'_>) -> Result<Reply, String> {
        (wait.check)().map_err(|e| e.to_string())?;
        let mut fake = self.0.lock().unwrap();
        fake.events.push(Event::Call(req.clone()));
        fake.timeouts.push((req.clone(), wait.timeout));
        if let Some(audio) = &mut fake.output {
            match req {
                Request::Start => audio.render.switch_to_virtual(),
                Request::MicSuppression(true) => audio.capture.switch_to_virtual_mic(),
                _ => {}
            }
        }
        if let Some((after, shutdown)) = &fake.shutdown_after {
            if *after == req {
                shutdown.store(true, Ordering::Release);
                drop(fake);
                (wait.check)().map_err(|e| e.to_string())?;
                fake = self.0.lock().unwrap();
            }
        }
        if fake.rejected.as_ref() == Some(&req) {
            return Ok(Reply::Error("Rejected".into()));
        }
        if fake.broken {
            return Err("Connection broke.".into());
        }
        Ok(if req == Request::Version {
            Reply::Version("test".into())
        } else {
            Reply::Okay
        })
    }
}

impl Drop for FakeTransport {
    fn drop(&mut self) {
        self.0.lock().unwrap().events.push(Event::Close);
    }
}

#[test]
fn order_diff_and_stop() {
    use Event::*;
    let fake = FakeLink::default();
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    worker.set(full(), now);
    assert_eq!(
        worker.status.state,
        State::Running {
            version: "test".into()
        }
    );
    assert_eq!(
        fake.lock().unwrap().events,
        [
            Launch,
            Greeting,
            Subscribe,
            Call(Request::Start),
            Call(Request::PlaybackMode),
            Call(Request::Output("Speakers".into())),
            Call(Request::ChatOutput("Speakers".into())),
            Call(Request::Input("Mic".into())),
            Call(Request::Spatial(true)),
            Call(Request::ChatSpatial(true)),
            Call(Request::Room(Room::MidFieldB.label().into())),
            Call(Request::Distance(0.4)),
            Call(Request::Width(0.6, 0.8)),
            Call(Request::Bass(2.0)),
            Call(Request::EqEnabled(true)),
            Call(Request::Eq([1.0; 10])),
            Call(Request::MicModule(true)),
            Call(Request::MicSuppression(true)),
            Call(Request::MicLevel(MicCleanup::High.label().into())),
            Call(Request::Version)
        ]
    );
    fake.lock().unwrap().events.clear();
    worker.set(full(), now);
    assert!(fake.lock().unwrap().events.is_empty());
    worker.set(
        SoundPrefs {
            bass: Some(3.0),
            ..full()
        },
        now,
    );
    assert_eq!(fake.lock().unwrap().events, [Call(Request::Bass(3.0))]);
    worker.set(SoundPrefs::neutral(), now);
    assert_eq!(
        worker.status.state,
        State::Running {
            version: "test".into()
        }
    );
    worker.tick(now + Duration::from_secs(1));
    assert!(fake
        .lock()
        .unwrap()
        .events
        .ends_with(&[Call(Request::Stop), Close, Wait]));
    assert_eq!(worker.status.state, State::Off);
}

#[test]
fn mic_input_is_assigned_only_when_needed() {
    let fake = FakeLink::default();
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    let surround = SoundPrefs {
        surround: Some(true),
        ..Default::default()
    };
    worker.set(surround.clone(), now);
    assert!(!fake
        .lock()
        .unwrap()
        .events
        .contains(&Event::Call(Request::Input("Mic".into()))));
    fake.lock().unwrap().events.clear();
    worker.set(
        SoundPrefs {
            mic_cleanup: Some(MicCleanup::Low),
            ..surround
        },
        now,
    );
    assert_eq!(
        fake.lock().unwrap().events,
        [
            Request::Input("Mic".into()),
            Request::MicModule(true),
            Request::MicSuppression(true),
            Request::MicLevel(MicCleanup::Low.label().into()),
        ]
        .map(Event::Call)
    );
}

#[test]
fn crash_and_broken_connection_have_a_restart_limit() {
    let fake = FakeLink::default();
    let mut worker = TestWorker::new(fake.clone());
    let mut now = Instant::now() + Duration::from_secs(1);
    worker.set(full(), now);
    for (i, delay) in [2, 4, 8].into_iter().enumerate() {
        fake.lock().unwrap().crashed = i == 0;
        fake.lock().unwrap().broken = i != 0;
        worker.tick(now + Duration::from_secs(2));
        assert!(matches!(worker.status.state, State::Failed(_)));
        fake.lock().unwrap().broken = false;
        now += Duration::from_secs(2 + delay);
        worker.tick(now);
        assert!(matches!(worker.status.state, State::Running { .. }));
    }
    fake.lock().unwrap().crashed = true;
    worker.tick(now + Duration::from_secs(2));
    worker.tick(now + Duration::from_secs(60));
    assert!(matches!(worker.status.state, State::Failed(_)));
    assert_eq!(
        fake.lock()
            .unwrap()
            .events
            .iter()
            .filter(|e| **e == Event::Launch)
            .count(),
        4
    );
}

fn available_endpoints() -> Endpoints {
    Endpoints {
        output: Some("Speakers".into()),
        input: Some("Mic".into()),
        spatial: true,
    }
}

fn bass(value: f32) -> SoundPrefs {
    SoundPrefs {
        bass: Some(value),
        ..Default::default()
    }
}

fn launches(fake: &FakeLink) -> usize {
    fake.lock()
        .unwrap()
        .events
        .iter()
        .filter(|e| **e == Event::Launch)
        .count()
}

fn called(fake: &FakeLink, request: Request) -> bool {
    fake.lock().unwrap().events.contains(&Event::Call(request))
}

#[test]
fn takeover_waits_then_recovers_without_a_preference_change() {
    let fake = FakeLink::default();
    let mut worker = TestWorker::new(fake.clone());
    let now = Instant::now();
    worker.set(full(), now);
    {
        let mut fake = fake.lock().unwrap();
        fake.busy = true;
    }
    worker.tick(now + Duration::from_secs(2));
    worker.tick(now + Duration::from_secs(4));
    assert!(matches!(worker.status.state, State::Running { .. }));
    worker.tick(now + Duration::from_secs(5));
    assert_eq!(worker.status.state, State::InUse);
    fake.lock().unwrap().busy = false;
    worker.tick(now + Duration::from_secs(9));
    assert_eq!(launches(&fake), 1);
    worker.tick(now + Duration::from_secs(10));
    assert_eq!(launches(&fake), 2);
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

mod lifecycle;
mod output_restore;
