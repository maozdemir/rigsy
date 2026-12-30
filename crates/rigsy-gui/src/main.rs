#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod lighting;
mod live_pointer;
mod pictures;
mod pointer;
mod profiles;
mod sound;
mod stage;
mod theme;
mod ui;
mod updates;
mod widgets;

use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

use eframe::egui::{self, pos2, vec2, Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use rigsy_core::{
    autoswitch::{self, Watcher},
    effects::{Effect, Lighting},
    manager::{Device, Link, Manager, Source, Status},
    profile::{DeviceConfig, Profile, Settings, Store, StoreError},
    protocol::{
        dart::{Binding, Button},
        headset::{abilities, curve_name},
    },
    updater::Verified,
    Rgb,
};
use lighting::LightUi;
use pointer::{MacroEdit, MacroUi};
use profiles::{Action, ProfilesUi};
use stage::Stage;
use theme::*;

const USAGE: &str = "Usage: rigsy-gui [--demo] [--config DIR]

  --demo        Show simulated devices instead of real ones
  --config DIR  Keep profiles and settings in DIR";

fn main() -> anyhow::Result<()> {
    let result = run();
    // Started from the Start menu there is no console to show the reason in.
    #[cfg(windows)]
    if let Err(e) = &result {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Rigsy can't start")
            .set_description(e.to_string())
            .show();
    }
    // The app has been dropped. Its sound worker has stopped and restored
    // Windows audio before we start the installer.
    if let Some((verified, relaunch)) = result? {
        updates::install(verified, relaunch);
    }
    Ok(())
}

fn run() -> anyhow::Result<Option<(Verified, bool)>> {
    let (mut demo, mut config) = (false, None);
    let mut args = std::env::args_os().skip(1).peekable();
    let mut gallery = None;
    while let Some(a) = args.next() {
        match a.to_str() {
            Some("--demo") => demo = true,
            // A device-free demo for photographing the shared controls.
            Some("--gallery") => {
                let theme = match args.peek().and_then(|arg| arg.to_str()) {
                    Some("light") => {
                        args.next();
                        egui::ThemePreference::Light
                    }
                    Some("dark") => {
                        args.next();
                        egui::ThemePreference::Dark
                    }
                    _ => egui::ThemePreference::System,
                };
                let mut page = 1;
                if let Some(number) = args.peek().and_then(|arg| arg.to_str()).filter(|arg| !arg.starts_with('-')) {
                    page = number.parse().ok().filter(|page| (1..=ui::gallery::PAGE_COUNT).contains(page))
                        .ok_or_else(|| anyhow::anyhow!("gallery page must be from 1 to {}", ui::gallery::PAGE_COUNT))?;
                    args.next();
                }
                gallery = Some((theme, page));
            }
            Some("--config") => {
                config = Some(PathBuf::from(args.next().ok_or_else(|| anyhow::anyhow!("--config needs a folder"))?))
            }
            Some("--help" | "-h") => {
                println!("{USAGE}");
                return Ok(None);
            }
            _ => anyhow::bail!("unknown option {}\n\n{USAGE}", a.to_string_lossy()),
        }
    }
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Rigsy")
            .with_app_id("rigsy")
            .with_icon(icon())
            .with_inner_size([1180.0, 800.0])
            .with_min_inner_size([940.0, 640.0]),
        ..Default::default()
    };
    if let Some((preference, page)) = gallery {
        options.viewport = options.viewport.with_min_inner_size([420.0, 480.0]);
        eframe::run_native(
            "rigsy-gallery",
            options,
            Box::new(move |cc| Ok(Box::new(ui::gallery::Gallery::new(&cc.egui_ctx, preference, page)))),
        )
        .map_err(|e| anyhow::anyhow!("could not open a window: {e}"))?;
        return Ok(None);
    }
    // Demo edits stay out of the real configuration unless asked for.
    let relaunch = config.is_none();
    let dir = Store::config_dir(config, demo)?;
    let pending_install = Arc::new(Mutex::new(None));
    let install_on_exit = pending_install.clone();
    eframe::run_native(
        "rigsy",
        options,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            ui::install(&cc.egui_ctx);
            cc.egui_ctx.set_theme(egui::ThemePreference::System);
            Ok(Box::new(App::new(demo, dir, install_on_exit, &cc.egui_ctx)))
        }),
    )
    .map_err(|e| anyhow::anyhow!("could not open a window: {e}"))?;
    let verified = pending_install.lock().unwrap().take();
    Ok(verified.map(|file| (file, relaunch)))
}

/// Rigsy's mark: an R whose leg ends in a control knob. Positions are shares
/// of the icon's square.
const MARK_LINE: f32 = 0.11;
const MARK_LEG: [Vec2; 2] = [vec2(0.49, 0.54), vec2(0.621, 0.693)];
const MARK_KNOB: Vec2 = vec2(0.67, 0.75);
const MARK_KNOB_RADIUS: f32 = 0.075;
const MARK_KNOB_LINE: f32 = 0.06;

/// The stem and bowl, as one line.
fn mark_body() -> Vec<Vec2> {
    let mut points = vec![vec2(0.32, 0.78), vec2(0.32, 0.24)];
    points.extend((0..=16).map(|i| {
        let (sin, cos) = (std::f32::consts::PI * i as f32 / 16.0).sin_cos();
        vec2(0.51 + 0.15 * sin, 0.39 - 0.15 * cos)
    }));
    points.push(vec2(0.32, 0.54));
    points
}

fn mark(p: &egui::Painter, r: Rect, ink: Color32) {
    // Without the icon's square around it, the letter fills the space.
    let s = r.width() * 1.4;
    let at = |v: Vec2| r.center() + (v - vec2(0.52, 0.52)) * s;
    let line = Stroke::new(s * MARK_LINE, ink);
    let body: Vec<_> = mark_body().into_iter().map(at).collect();
    for corner in [body[0], body[1], body[body.len() - 1]] {
        p.circle_filled(corner, s * MARK_LINE / 2.0, ink);
    }
    p.line(body, line);
    p.line_segment(MARK_LEG.map(at), line);
    p.circle_stroke(at(MARK_KNOB), s * MARK_KNOB_RADIUS, Stroke::new(s * MARK_KNOB_LINE, ink));
}

fn icon() -> egui::IconData {
    const N: usize = 64;
    let to_segment = |p: Vec2, a: Vec2, b: Vec2| {
        let t = ((p - a).dot(b - a) / (b - a).length_sq()).clamp(0.0, 1.0);
        (p - a - (b - a) * t).length()
    };
    // Share of a pixel covered, from its distance to an edge.
    let cover = |outside: f32| (0.5 - outside * N as f32).clamp(0.0, 1.0);
    let body = mark_body();
    let mut rgba = Vec::with_capacity(N * N * 4);
    for i in 0..N * N {
        let p = vec2((i % N) as f32 + 0.5, (i / N) as f32 + 0.5) / N as f32;
        let tile = vec2(((p.x - 0.5).abs() - 0.29).max(0.0), ((p.y - 0.5).abs() - 0.29).max(0.0));
        let line = body
            .windows(2)
            .map(|w| to_segment(p, w[0], w[1]))
            .fold(to_segment(p, MARK_LEG[0], MARK_LEG[1]), f32::min);
        let knob = ((p - MARK_KNOB).length() - MARK_KNOB_RADIUS).abs();
        // The knob's hole stays clear of the leg's round end.
        let hole = (p - MARK_KNOB).length() < MARK_KNOB_RADIUS - MARK_KNOB_LINE / 2.0;
        let line = if hole { 0.0 } else { cover(line - MARK_LINE / 2.0) };
        let ink = line.max(cover(knob - MARK_KNOB_LINE / 2.0));
        let c = ACCENT.lerp_to_gamma(WELL, ink);
        let alpha = (cover(tile.length() - 0.21) * 255.0).round() as u8;
        rgba.extend([c.r(), c.g(), c.b(), alpha]);
    }
    egui::IconData { rgba, width: N as u32, height: N as u32 }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Lighting,
    Sensitivity,
    Buttons,
    Macros,
    Memory,
    Audio,
    Equaliser,
    Battery,
}

impl Tab {
    fn of(d: &Device) -> Vec<(Tab, &'static str)> {
        let mut t = Vec::new();
        if d.model.has_lights() {
            t.push((Tab::Lighting, "Lighting"));
        }
        if d.model.has_live_pointer() {
            t.push((Tab::Sensitivity, "Sensitivity"));
        } else if d.model.has_logitech_battery() {
            t.push((Tab::Battery, "Battery"));
        }
        if d.model.has_pointer_settings() {
            t.extend([
                (Tab::Sensitivity, "Sensitivity"),
                (Tab::Buttons, "Buttons"),
                (Tab::Macros, "Macros"),
                (Tab::Memory, "On-board memory"),
            ]);
        }
        if d.model.has_audio() {
            let label = if d.model.is_headset() { "Audio" } else { "Microphone" };
            t.push((Tab::Audio, label));
            if abilities(d.model.protocol).equalizer {
                t.push((Tab::Equaliser, "Equaliser"));
            }
        }
        t
    }
}

enum View {
    Device,
    Profiles,
}

/// Lists running programs every few seconds, off the interface thread.
struct Running {
    names: Arc<Mutex<Vec<String>>>,
    wanted: Arc<AtomicBool>,
}

impl Running {
    fn ghub(&self) -> bool {
        self.names.lock().unwrap().iter().any(|name| matches!(name.as_str(), "lghub.exe" | "lghub_agent.exe"))
    }

    fn start() -> Self {
        let r = Running { names: Arc::default(), wanted: Arc::default() };
        let (names, wanted) = (r.names.clone(), r.wanted.clone());
        thread::spawn(move || {
            let watcher = Watcher;
            // Ends when the app has dropped its half.
            while Arc::strong_count(&wanted) > 1 {
                if wanted.load(Ordering::Relaxed) {
                    let now = watcher.running();
                    *names.lock().unwrap() = now;
                    thread::sleep(Duration::from_secs(2));
                } else {
                    thread::sleep(Duration::from_millis(250));
                }
            }
        });
        r
    }
}

struct App {
    manager: Manager,
    sound: rigsy_core::engine::Engine,
    pictures: pictures::Pictures,
    store: Store,
    settings: Settings,
    list: Vec<Profile>,
    current: usize,
    /// The profile chosen by hand, to return to when no listed app runs.
    chosen: String,
    /// Last saved state of the current profile.
    saved: Profile,
    undo: Vec<Profile>,
    redo: Vec<Profile>,
    changed_at: Option<Instant>,
    problem: Option<String>,
    notice: Option<(String, bool, Instant)>,
    view: View,
    device: Option<String>,
    tab: Tab,
    light: LightUi,
    macro_ui: MacroUi,
    profiles_ui: ProfilesUi,
    install_on_exit: Arc<Mutex<Option<Verified>>>,
    running: Running,
    save_wait: Option<(String, u32)>,
    /// Mouse button under the pointer on the Buttons tab.
    lit: Option<Button>,
}

/// Gives the demo something to look at on first run.
fn seed_demo(p: &mut Profile) {
    let mut set = |id: &str, name: &str, colors: &[Rgb]| {
        let effect = Effect::preset(name, colors).expect("known effect");
        p.devices.entry(id.into()).or_default().lighting = Some(Lighting::single(effect));
    };
    set("alloy-origins", "wave", &[]);
    set("alloy-origins-60", "ripple", &[Rgb(255, 90, 0), Rgb(255, 0, 90), Rgb(60, 0, 160)]);
    set("pulsefire-dart-wireless", "breathe", &[]);
    set("pulsefire-surge", "wave", &[Rgb(0, 214, 170), Rgb(255, 200, 40)]);
    set("quadcast-s", "gradient", &[Rgb(255, 60, 0), Rgb(255, 180, 60)]);
}

mod app;
mod device_page;
mod window;
