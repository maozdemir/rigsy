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

/// Control HyperX and Logitech keyboards, mice, headsets and microphones.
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
    /// List apps and their own settings in the active profile.
    Apps,
    /// List connected devices.
    List,
    /// List every supported model and what works on it.
    Models,
    /// Show battery levels.
    Battery,
    /// Set a device's lighting in the active profile.
    Light(LightArgs),
    /// Read or set sensitivity and polling rate on a supported mouse.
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
    /// Live DPI for Logitech, or DPI stages for the Pulsefire Dart.
    #[arg(long, value_delimiter = ',')]
    dpi: Vec<u16>,
    /// Which stage to use now, counting from 1.
    #[arg(long)]
    stage: Option<usize>,
    /// Polling rate in Hz, from the mouse’s supported choices.
    #[arg(long)]
    poll_rate: Option<u16>,
    /// Edit an existing app scope for the Pulsefire Dart.
    #[arg(long)]
    app: Option<String>,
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
        Command::Apps => list_apps(&open_store()?)?,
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

mod commands;
use commands::*;
