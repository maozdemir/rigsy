use std::{
    io::Write,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

#[cfg(windows)]
mod console;

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand, ValueEnum};
use rigsy_core::{
    autoswitch, catalog,
    effects::{Effect, Lighting},
    engine::{self, Engine},
    manager::{Device, Link, Manager, Source},
    profile::{self, Profile, Store},
    protocol::{
        dart::{PollRate, DPI_MAX, DPI_MIN, DPI_STEP, STAGES},
        headset::{self, Setting},
    },
    udev, Rgb,
};

/// `println!` that ends quietly when the reader is gone (`rigsy list | head`).
macro_rules! say {
    ($($t:tt)*) => {
        if writeln!(std::io::stdout(), $($t)*).is_err() {
            std::process::exit(0);
        }
    };
}

/// Control HyperX keyboards, mice, headsets and microphones.
///
/// Unofficial: not made, endorsed or supported by HyperX or HP.
#[derive(Parser)]
#[command(name = "rigsy", version)]
struct Cli {
    /// Use simulated devices instead of real ones.
    #[arg(long, global = true)]
    demo: bool,
    /// Folder that holds profiles and settings.
    #[arg(long, global = true, value_name = "DIR")]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List connected devices.
    List,
    /// List every supported model and what works on it.
    Models,
    /// Show battery levels.
    Battery,
    /// Set a device's lighting in the active profile.
    Light(LightArgs),
    /// Set DPI stages and polling rate on a mouse that supports it.
    Pointer(PointerArgs),
    /// Change headset settings.
    Headset(HeadsetArgs),
    /// Show or change sound engine settings.
    Sound {
        #[command(subcommand)]
        action: Option<SoundCmd>,
    },
    /// Manage profiles.
    #[command(subcommand)]
    Profile(ProfileCmd),
    /// Keep the active profile applied until interrupted.
    ///
    /// Live lighting needs a running program: use this on machines where the
    /// Rigsy window is not open.
    Run {
        /// Switch profiles as the apps they list start and stop.
        #[arg(long)]
        follow_apps: bool,
    },
    /// Print Linux udev rules that allow access without root.
    UdevRules,
}

#[derive(Args)]
struct LightArgs {
    /// Device ID from `rigsy list`.
    device: String,
    #[arg(value_enum)]
    effect: EffectName,
    /// Hex colours, e.g. ff8800 2244ff.
    colors: Vec<Rgb>,
    /// Percent.
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u8).range(0..=100))]
    brightness: u8,
    /// Cycles per second.
    #[arg(long, value_parser = parse_speed)]
    speed: Option<f32>,
}

fn parse_speed(s: &str) -> Result<f32, String> {
    match s.parse::<f32>() {
        Ok(v) if (0.0..=5.0).contains(&v) => Ok(v),
        _ => Err("use a number from 0 to 5".into()),
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum EffectName {
    Solid,
    Breathe,
    Cycle,
    Wave,
    Gradient,
    Ripple,
    Twinkle,
    /// Turn the lights off.
    Off,
    /// Stop controlling the lights.
    Release,
}

#[derive(Args)]
struct PointerArgs {
    device: String,
    /// One to five DPI stages, e.g. 400,800,1600.
    #[arg(long, value_delimiter = ',')]
    dpi: Vec<u16>,
    /// Which stage to use now, counting from 1.
    #[arg(long)]
    stage: Option<usize>,
    /// 125, 250, 500 or 1000.
    #[arg(long)]
    poll_rate: Option<u16>,
    /// Also store the settings in the mouse's own memory.
    #[arg(long)]
    save: bool,
}

#[derive(Args)]
struct HeadsetArgs {
    device: String,
    #[arg(long)]
    mute: Option<Switch>,
    #[arg(long)]
    sidetone: Option<Switch>,
    #[arg(long)]
    sidetone_volume: Option<u8>,
    /// Minutes of silence before turning off; 0 = never.
    #[arg(long)]
    auto_off: Option<u8>,
    #[arg(long)]
    voice_prompts: Option<Switch>,
    /// A ready-made curve (flat, more-bass, clear-voices, footsteps,
    /// softer-highs) or ten gains in dB from 32 Hz to 16 kHz, separated by commas.
    #[arg(long, alias = "eq", value_parser = parse_curve, allow_hyphen_values = true)]
    equaliser: Option<CurveArg>,
}

/// Wrapped, because clap would read a bare array type as a list option.
#[derive(Clone, Copy)]
struct CurveArg(headset::Curve);

fn parse_curve(s: &str) -> Result<CurveArg, String> {
    let named = headset::CURVES.iter().find(|(n, _)| n.to_lowercase().replace(' ', "-") == s.to_lowercase());
    if let Some((_, c)) = named {
        return Ok(CurveArg(*c));
    }
    let gains: Vec<f32> = s.split(',').filter_map(|v| v.trim().parse().ok()).collect();
    match headset::Curve::try_from(gains) {
        Ok(c) if s.split(',').count() == c.len() && c.iter().all(|g| g.abs() <= headset::GAIN_MAX) => Ok(CurveArg(c)),
        _ => Err("use a curve's name, or ten numbers from -8 to 8 separated by commas".into()),
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum Switch {
    On,
    Off,
}

impl Switch {
    fn on(self) -> bool {
        matches!(self, Switch::On)
    }
}

#[derive(Subcommand)]
enum SoundCmd {
    /// Set surround for the Cloud III S in the active profile.
    Surround { setting: Switch },
}

#[derive(Subcommand)]
enum ProfileCmd {
    /// List profiles; the active one is marked.
    List,
    /// Make a profile active and apply it.
    Use { name: String },
    /// Write a profile to a file.
    Export { name: String, file: PathBuf },
    /// Add a profile from a file.
    Import { file: PathBuf },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let open_store = || Store::config_dir(cli.config, false).map(Store::open);
    let connect = || {
        let m = Manager::start(if cli.demo { Source::Demo } else { Source::Usb });
        m.settle();
        m
    };
    match cli.command {
        Command::List => list(&connect()),
        Command::Models => models(),
        Command::Battery => battery(&connect()),
        Command::Light(a) => {
            let store = open_store()?;
            light(&connect(), &store, a)?;
        }
        Command::Pointer(a) => {
            let store = open_store()?;
            pointer(&connect(), &store, a)?;
        }
        Command::Headset(a) => headset_cmd(&connect(), a)?,
        Command::Sound { action } => sound_cmd(&open_store()?, cli.demo, action)?,
        Command::Profile(ProfileCmd::List) => {
            let store = open_store()?;
            let active = store.settings().active;
            let (all, bad) = store.load_all();
            for p in &all {
                say!("{} {}", if p.name == active { "*" } else { " " }, p.name);
            }
            if all.is_empty() {
                say!("No profiles yet. Rigsy makes one when you first change a setting.");
            }
            for e in bad {
                eprintln!("Skipped: {e}");
            }
        }
        Command::Profile(ProfileCmd::Use { name }) => {
            let store = open_store()?;
            let p = store.load(&name)?;
            activate(&store, &p)?;
            let m = connect();
            m.apply(&p);
            drain(&m);
            say!("{} is now active.", p.name);
            note_live(&p);
        }
        Command::Profile(ProfileCmd::Export { name, file }) => {
            profile::save_profile(&file, &open_store()?.load(&name)?)?;
            say!("Wrote {}.", file.display());
        }
        Command::Profile(ProfileCmd::Import { file }) => {
            let p = profile::read_profile(&file)?;
            open_store()?.create(&p)?;
            say!("Added {}.", p.name);
        }
        Command::Run { follow_apps } => {
            let store = open_store()?;
            run(connect(), &store, follow_apps, cli.demo)?;
        }
        Command::UdevRules => print!("{}", udev::rules()),
    }
    Ok(())
}

fn activate(store: &Store, p: &Profile) -> Result<()> {
    let mut s = store.settings();
    s.active = p.name.clone();
    Ok(store.save_settings(&s)?)
}

/// The active profile, or a new one of that name if it was never saved.
fn active(store: &Store) -> Result<Profile> {
    let name = store.settings().active;
    match store.load(&name) {
        Err(profile::StoreError::Missing(_)) => Ok(Profile::new(name)),
        other => Ok(other?),
    }
}

/// Gives workers time to send what they were just handed.
fn drain(m: &Manager) {
    if !m.devices().is_empty() {
        thread::sleep(Duration::from_millis(400));
    }
}

fn find(m: &Manager, id: &str) -> Result<Arc<Device>> {
    let all = m.devices();
    if let Some(d) = all.iter().find(|d| d.id == id) {
        if let Link::Blocked(why) | Link::Failed(why) = d.status().link {
            bail!("{} is connected but cannot be opened: {why}{}", d.model.name, access_hint());
        }
        return Ok(d.clone());
    }
    let ids: Vec<_> = all.iter().map(|d| d.id.as_str()).collect();
    if ids.is_empty() {
        bail!("no supported device is connected");
    }
    bail!("no device \"{id}\"; connected: {}", ids.join(", "))
}

fn access_hint() -> &'static str {
    if cfg!(target_os = "linux") {
        "\nTo allow access: rigsy udev-rules | sudo tee /etc/udev/rules.d/70-rigsy.rules, then replug."
    } else {
        "\nClose other software that controls this device and try again."
    }
}

fn list(m: &Manager) {
    let devices = m.devices();
    for d in &devices {
        let s = d.status();
        let state = match &s.link {
            Link::Ready => "ready".into(),
            Link::Asleep => "off or out of range".into(),
            Link::Blocked(e) => format!("no access ({e})"),
            Link::Failed(e) => format!("stopped responding ({e})"),
        };
        say!("{:<24} {:<26} {state}", d.id, d.model.name);
    }
    if devices.iter().any(|d| matches!(d.status().link, Link::Blocked(_))) {
        eprintln!("{}", access_hint().trim_start());
    }
    if devices.is_empty() {
        say!("No supported device is connected.");
    }
    for u in m.unrecognised() {
        say!("Not supported yet: {} ({:04x}:{:04x})", u.name, u.vid, u.pid);
    }
    if let Some(p) = m.problem() {
        eprintln!("USB access failed: {p}");
    }
}

fn models() {
    for m in catalog::MODELS {
        let mut can = Vec::new();
        if m.has_lights() {
            can.push(format!("lighting ({} LEDs)", m.layout().leds.len()));
        }
        if m.has_pointer_settings() {
            can.push("DPI, polling rate, buttons, macros, on-board memory".into());
        }
        if m.protocol == rigsy_core::protocol::Protocol::DisplayOnly {
            can.push("device picture (GUI)".into());
        } else if m.is_headset() {
            can.push("battery".into());
            let a = headset::abilities(m.protocol);
            for (has, what) in [
                (a.mute, "mute"), (a.sidetone, "sidetone"), (a.auto_off, "auto-off"),
                (a.voice_prompts, "voice prompts"),
                (a.equalizer, "equaliser"),
            ] {
                if has {
                    can.push(what.into());
                }
            }
        }
        say!("{:<24} {:<26} {}", m.slug, m.name, can.join(", "));
    }
}

fn battery(m: &Manager) {
    let mut any = false;
    for d in m.devices() {
        let s = d.status();
        if let Some(b) = s.battery {
            any = true;
            let plug = if s.charging == Some(true) { ", charging" } else { "" };
            say!("{:<26} {b}%{plug}", d.model.name);
        }
    }
    if !any {
        say!("No connected device reports a battery level.");
    }
}

fn note_live(p: &Profile) {
    if p.devices.values().any(|d| d.lighting.is_some()) {
        say!("Lighting shows while Rigsy is running: open the app or use `rigsy run`.");
    }
    if p.devices.get(engine::DEVICE).and_then(|d| d.sound.as_ref()).is_some() {
        say!("Sound processing needs the Rigsy window or `rigsy run`.");
    }
}

fn sound_cmd(store: &Store, demo: bool, action: Option<SoundCmd>) -> Result<()> {
    let mut p = active(store)?;
    match action {
        Some(SoundCmd::Surround { setting }) => {
            p.devices.entry(engine::DEVICE.into()).or_default()
                .sound.get_or_insert_with(Default::default).surround = Some(setting.on());
            store.save(&p)?;
            say!("Saved to the {} profile.", p.name);
            say!("Sound processing needs the Rigsy window or `rigsy run` after this command exits.");
        }
        None => {
            say!("Sound engine: {}", engine::idle_state(demo));
            if let Some(sound) = p.devices.get(engine::DEVICE).and_then(|d| d.sound.as_ref()) {
                if sound.active() {
                    say!("The {} profile requests sound processing. Open Rigsy or use `rigsy run` to apply it.", p.name);
                }
            }
        }
    }
    Ok(())
}

fn light(m: &Manager, store: &Store, a: LightArgs) -> Result<()> {
    let d = find(m, &a.device)?;
    if !d.model.has_lights() {
        bail!("{} has no lights Rigsy can control", d.model.name);
    }
    let mut lighting = match a.effect {
        EffectName::Release => None,
        EffectName::Off => Some(Lighting::default()),
        e => {
            let name = e.to_possible_value().context("effect name")?;
            Effect::preset(name.get_name(), &a.colors).map(Lighting::single)
        }
    };
    if let Some(l) = &mut lighting {
        l.brightness = a.brightness as f32 / 100.0;
        for layer in &mut l.layers {
            if let (Some(v), Effect::Breathe { speed, .. }
                | Effect::Cycle { speed }
                | Effect::Wave { speed, .. }
                | Effect::Ripple { speed, .. }
                | Effect::Twinkle { speed, .. }) = (a.speed, &mut layer.effect)
            {
                *speed = v;
            }
        }
    }
    let mut p = active(store)?;
    p.devices.entry(d.id.clone()).or_default().lighting = lighting;
    store.save(&p)?;
    m.apply(&p);
    drain(m);
    say!("Saved to the {} profile.", p.name);
    note_live(&p);
    Ok(())
}

fn pointer(m: &Manager, store: &Store, a: PointerArgs) -> Result<()> {
    let d = find(m, &a.device)?;
    if !d.model.has_pointer_settings() {
        bail!("DPI and polling rate cannot be changed on {}", d.model.name);
    }
    let mut p = active(store)?;
    let ptr = p.devices.entry(d.id.clone()).or_default().pointer.get_or_insert_with(Default::default);
    if !a.dpi.is_empty() {
        if a.dpi.len() > STAGES {
            bail!("the mouse has {STAGES} DPI stages");
        }
        for dpi in &a.dpi {
            if !(DPI_MIN..=DPI_MAX).contains(dpi) || dpi % DPI_STEP != 0 {
                bail!("{dpi} is not usable: DPI runs from {DPI_MIN} to {DPI_MAX} in steps of {DPI_STEP}");
            }
        }
        for (i, s) in ptr.stages.iter_mut().enumerate() {
            s.enabled = i < a.dpi.len();
            s.dpi = a.dpi.get(i).copied().unwrap_or(s.dpi);
        }
        ptr.active_stage = ptr.active_stage.min(a.dpi.len() - 1);
    }
    if let Some(n) = a.stage {
        ptr.active_stage = n.checked_sub(1).context("stages count from 1")?;
    }
    if let Some(hz) = a.poll_rate {
        ptr.poll_rate = PollRate::from_hz(hz).context("polling rate must be 125, 250, 500 or 1000")?;
    }
    store.save(&p)?;
    m.apply(&p);
    drain(m);
    say!("Saved to the {} profile.", p.name);
    if a.save {
        d.save_onboard();
        thread::sleep(Duration::from_millis(500));
        if d.status().saves == 0 {
            bail!("the mouse did not finish saving; check that it is awake and try again");
        }
        say!("Stored on the mouse.");
    }
    Ok(())
}

fn headset_cmd(m: &Manager, a: HeadsetArgs) -> Result<()> {
    let d = find(m, &a.device)?;
    let mut settings = Vec::new();
    settings.extend(a.mute.map(|v| Setting::MicMuted(v.on())));
    settings.extend(a.sidetone.map(|v| Setting::Sidetone(v.on())));
    settings.extend(a.sidetone_volume.map(Setting::SidetoneVolume));
    settings.extend(a.auto_off.map(Setting::AutoOff));
    settings.extend(a.voice_prompts.map(|v| Setting::VoicePrompts(v.on())));
    if a.equaliser.is_some() && !headset::abilities(d.model.protocol).equalizer {
        bail!("{} has no equaliser Rigsy can set", d.model.name);
    }
    settings.extend(a.equaliser.iter().flat_map(|c| headset::curve_changes(None, &c.0)));
    for s in &settings {
        if headset::set(d.model.protocol, *s).is_empty() {
            bail!("{} does not support {s:?}", d.model.name);
        }
    }
    if d.model.protocol == rigsy_core::protocol::Protocol::DisplayOnly {
        println!("{} is shown in the window only; it has nothing to read or set here", d.model.name);
        return Ok(());
    }
    let changed = !settings.is_empty();
    for s in settings {
        d.set_headset(s);
    }
    if changed {
        drain(m);
    }
    let s = d.status();
    let yes = |v: Option<bool>| v.map(|v| if v { "on" } else { "off" }.to_string());
    for (what, v) in [
        ("Battery", s.battery.map(|b| format!("{b}%"))),
        ("Charging", yes(s.charging)),
        ("Microphone muted", yes(s.mic_muted)),
        ("Sidetone", yes(s.sidetone)),
        ("Sidetone volume", s.sidetone_volume.map(|v| v.to_string())),
        ("Turns off after", s.auto_off.map(|v| if v == 0 { "never".into() } else { format!("{v} min") })),
        ("Voice prompts", yes(s.voice_prompts)),
    ] {
        if let Some(v) = v {
            say!("{what:<18} {v}");
        }
    }
    Ok(())
}

fn run(m: Manager, store: &Store, follow: bool, demo: bool) -> Result<()> {
    #[cfg(windows)]
    let stop = console::install()?;
    #[cfg(not(windows))]
    let flag = Arc::new(AtomicBool::new(false));
    #[cfg(not(windows))]
    let stop = {
        let signal = flag.clone();
        ctrlc::set_handler(move || signal.store(true, Ordering::Release))?;
        flag.as_ref()
    };
    let sound = Engine::start(demo);
    let result = run_profiles(&m, store, follow, &sound, stop);
    sound.request_stop();
    thread::scope(|scope| {
        scope.spawn(move || drop(m));
        drop(sound);
        #[cfg(windows)]
        console::finish();
    });
    result
}

fn run_profiles(m: &Manager, store: &Store, follow: bool, sound: &Engine, stop: &AtomicBool) -> Result<()> {
    // Returning on a closed pipe lets run finish restoring the output.
    macro_rules! report {
        ($($t:tt)*) => {
            if writeln!(std::io::stdout(), $($t)*).is_err() {
                return Ok(());
            }
        };
    }
    let watcher = autoswitch::Watcher;
    let mut sound_state = engine::State::Off;
    let mut mic_waiting = false;
    let mut rejected_settings = Vec::new();
    let mut output_warning = None;
    let mut showing: Option<Profile> = None;
    while !stop.load(Ordering::Acquire) {
        // Reading from disk each round picks up edits made in the app.
        let mut want = active(store)?;
        if follow || store.settings().follow_apps {
            let (all, _) = store.load_all();
            if let Some(p) = autoswitch::choose(&all, &watcher.running()) {
                want = p.clone();
            }
        }
        if showing.as_ref() != Some(&want) {
            if showing.as_ref().map(|p| &p.name) != Some(&want.name) {
                report!("Applying {}.", want.name);
            }
            m.apply(&want);
            sound.apply(&want);
            showing = Some(want);
        }
        let status = sound.status();
        if status.state != sound_state {
            report!("Sound engine: {}", status.state);
            sound_state = status.state;
        }
        if status.mic_waiting && !mic_waiting {
            report!("Mic clean-up is waiting for the headset microphone.");
        }
        mic_waiting = status.mic_waiting;
        for setting in &status.rejected_settings {
            if !rejected_settings.contains(setting) {
                report!("{setting}");
            }
        }
        rejected_settings = status.rejected_settings;
        if let Some(warning) = status.output_warning.filter(|warning| Some(*warning) != output_warning) {
            report!("{warning}");
        }
        output_warning = status.output_warning;
        for _ in 0..20 {
            if stop.load(Ordering::Acquire) {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
    Ok(())
}
