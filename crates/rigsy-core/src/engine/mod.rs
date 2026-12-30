//! A single worker manages the optional Windows audio engine.

#[cfg(windows)]
mod endpoint;
#[cfg(windows)]
pub(crate) mod find;
#[cfg(any(windows, test))]
mod link;
mod output;
#[cfg(windows)]
mod policy_config;
#[cfg(windows)]
mod process;
#[cfg(test)]
mod protocol_tests;
#[cfg(test)]
mod tests;
pub mod wire;
mod worker;
pub mod zmtp;

use std::{
    fmt, io,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use crate::profile::{Profile, SoundPrefs};
use output::DefaultAudio;
use wire::{Reply, Request};
use worker::Worker;

pub const DEVICE: &str = "cloud-iii-s-wireless";
const POLL: Duration = Duration::from_secs(2);
const TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Unavailable(Arc<str>),
    Off,
    Starting,
    Waiting,
    Running { version: Arc<str> },
    InUse,
    Failed(Arc<str>),
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(why) | Self::Failed(why) => f.write_str(why),
            Self::Off => f.write_str("Off"),
            Self::Starting => f.write_str(
                "Starting. This can take up to 30 seconds, and other sound may cut out.",
            ),
            Self::Waiting => f.write_str("Connect the headset."),
            Self::Running { version } => write!(f, "Running ({version})"),
            Self::InUse => f.write_str("In use by another process."),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    /// None until Windows endpoints have been checked.
    pub spatial_output: Option<bool>,
    pub mic_waiting: bool,
    pub rejected_settings: Vec<Arc<str>>,
    /// Warning about restoring Windows sound defaults.
    pub output_warning: Option<&'static str>,
}

#[derive(Default)]
struct Endpoints {
    output: Option<String>,
    input: Option<String>,
    spatial: bool,
}

trait Launcher {
    fn available(&self) -> Result<(), String>;
    fn in_use(&self) -> Result<bool, String>;
    fn endpoints(&mut self) -> Result<Endpoints, String>;
    fn launch(&mut self) -> Result<Box<dyn Child>, String>;
    fn audio_journal(&self) -> Option<PathBuf> {
        None
    }
    fn legacy_audio_journal(&self) -> Option<PathBuf> {
        None
    }
    fn default_audio(&mut self) -> Result<&mut dyn DefaultAudio, String> {
        Err("Can't access Windows audio devices.".into())
    }
}

trait Child {
    fn connect(&mut self, shutdown: &AtomicBool) -> Result<Box<dyn Transport>, String>;
    fn exited(&mut self) -> Result<bool, String>;
    fn competing(&self) -> Result<bool, String> {
        Ok(false)
    }
    fn finish(&mut self, shutdown: &AtomicBool);
}

trait Transport {
    fn call(&mut self, request: Request, wait: Wait<'_>) -> Result<Reply, String>;
    fn poll(&mut self, _check: &mut dyn FnMut() -> io::Result<()>) -> Result<(), String> {
        Ok(())
    }
}

struct Wait<'a> {
    timeout: Duration,
    check: &'a mut dyn FnMut() -> io::Result<()>,
}

impl Wait<'_> {
    #[cfg(any(windows, test))]
    fn request(self, connection: &mut zmtp::Connection, bytes: &[u8]) -> io::Result<Vec<u8>> {
        connection.request_checked(bytes, self.timeout, self.check)
    }
}

fn check_shutdown(shutdown: &AtomicBool) -> io::Result<()> {
    if shutdown.load(Ordering::Acquire) {
        return Err(io::Error::other("The sound worker is shutting down."));
    }
    Ok(())
}

fn launcher(demo: bool, _worker: bool) -> Box<dyn Launcher> {
    if demo {
        return Box::new(Demo);
    }
    #[cfg(windows)]
    {
        Box::new(process::Windows::new(_worker))
    }
    #[cfg(not(windows))]
    {
        Box::new(Unsupported)
    }
}

/// Reads installation and ownership status without starting or contacting an engine.
pub fn idle_state(demo: bool) -> State {
    let launch = launcher(demo, false);
    if let Err(why) = launch.available() {
        return State::Unavailable(why.into());
    }
    match launch.in_use() {
        Ok(false) => State::Off,
        Ok(true) => State::InUse,
        Err(why) => State::Failed(why.into()),
    }
}

pub(super) enum Preference {
    Apply(SoundPrefs),
}

fn sound_preferences(profile: &Profile) -> SoundPrefs {
    profile.devices.get(DEVICE).and_then(|d| d.sound.as_ref())
        .map_or_else(SoundPrefs::neutral, SoundPrefs::for_engine)
}

pub struct Engine {
    desired: mpsc::Sender<Preference>,
    status: Arc<Mutex<Status>>,
    thread: Option<JoinHandle<()>>,
    shutdown: Arc<AtomicBool>,
}

impl Engine {
    pub fn start(demo: bool) -> Self {
        let (desired, prefs) = mpsc::channel();
        let status = Arc::new(Mutex::new(Status::new(State::Off)));
        let shutdown = Arc::new(AtomicBool::new(false));
        let shared = status.clone();
        let stopping = shutdown.clone();
        let thread = thread::Builder::new()
            .name("sound-engine".into())
            .spawn(move || {
                let mut worker = Worker::new(launcher(demo, true), stopping, Instant::now);
                worker.shared = Some(shared);
                worker.run(&prefs);
            });
        let thread = match thread {
            Ok(thread) => Some(thread),
            Err(e) => {
                if let Ok(mut status) = status.lock() {
                    status.state =
                        State::Failed(format!("Can't start the sound worker. {e}").into());
                }
                None
            }
        };
        Self {
            desired,
            status,
            thread,
            shutdown,
        }
    }

    pub fn apply(&self, profile: &Profile) {
        let _ = self.desired.send(Preference::Apply(sound_preferences(profile)));
    }

    /// Stop the engine and give its worker time to restore Windows defaults.
    pub fn restore(&self, _profile: &Profile, timeout: Duration) {
        self.request_stop();
        self.wait_for_stop(timeout);
    }

    fn wait_for_stop(&self, timeout: Duration) {
        let until = Instant::now() + timeout;
        while self.thread.as_ref().is_some_and(|worker| !worker.is_finished()) {
            let remaining = until.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            thread::sleep(remaining.min(Duration::from_millis(5)));
        }
    }

    pub fn status(&self) -> Status {
        self.status
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|_| Status::new(State::Failed("The sound worker stopped.".into())))
    }

    /// Signals the sound worker and wakes it if it is waiting for preferences.
    pub fn request_stop(&self) {
        if !self.shutdown.swap(true, Ordering::AcqRel) {
            let _ = self.desired.send(Preference::Apply(SoundPrefs::neutral()));
        }
    }

    /// Stops the worker and waits for it to restore Windows sound.
    pub fn stop(&mut self) {
        self.request_stop();
        self.wait_for_stop(Duration::from_millis(750));
        if let Some(thread) = self.thread.take().filter(|thread| thread.is_finished()) {
            let _ = thread.join();
        }
    }
}

impl Status {
    fn new(state: State) -> Self {
        Self {
            state,
            spatial_output: None,
            mic_waiting: false,
            rejected_settings: Vec::new(),
            output_warning: None,
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Launcher for Box<dyn Launcher> {
    fn available(&self) -> Result<(), String> {
        (**self).available()
    }
    fn in_use(&self) -> Result<bool, String> {
        (**self).in_use()
    }
    fn endpoints(&mut self) -> Result<Endpoints, String> {
        (**self).endpoints()
    }
    fn launch(&mut self) -> Result<Box<dyn Child>, String> {
        (**self).launch()
    }
    fn audio_journal(&self) -> Option<PathBuf> {
        (**self).audio_journal()
    }
    fn legacy_audio_journal(&self) -> Option<PathBuf> {
        (**self).legacy_audio_journal()
    }
    fn default_audio(&mut self) -> Result<&mut dyn DefaultAudio, String> {
        (**self).default_audio()
    }
}

struct Demo;

impl Launcher for Demo {
    fn available(&self) -> Result<(), String> {
        Ok(())
    }
    fn in_use(&self) -> Result<bool, String> {
        Ok(false)
    }
    fn endpoints(&mut self) -> Result<Endpoints, String> {
        Ok(Endpoints {
            output: Some("Demo output".into()),
            input: Some("Demo microphone".into()),
            spatial: true,
        })
    }
    fn launch(&mut self) -> Result<Box<dyn Child>, String> {
        Ok(Box::new(Demo))
    }
}

impl Child for Demo {
    fn connect(&mut self, _shutdown: &AtomicBool) -> Result<Box<dyn Transport>, String> {
        Ok(Box::new(Demo))
    }
    fn exited(&mut self) -> Result<bool, String> {
        Ok(false)
    }
    fn finish(&mut self, _shutdown: &AtomicBool) {}
}

impl Transport for Demo {
    fn call(&mut self, request: Request, wait: Wait<'_>) -> Result<Reply, String> {
        let _ = wait.timeout;
        (wait.check)().map_err(|e| e.to_string())?;
        Ok(if request == Request::Version {
            Reply::Version("demo".into())
        } else {
            Reply::Okay
        })
    }
}

#[cfg(not(windows))]
struct Unsupported;

#[cfg(not(windows))]
impl Launcher for Unsupported {
    fn available(&self) -> Result<(), String> {
        Err("The sound engine needs Windows.".into())
    }
    fn in_use(&self) -> Result<bool, String> {
        Ok(false)
    }
    fn endpoints(&mut self) -> Result<Endpoints, String> {
        Err("The sound engine needs Windows.".into())
    }
    fn launch(&mut self) -> Result<Box<dyn Child>, String> {
        Err("The sound engine needs Windows.".into())
    }
}
