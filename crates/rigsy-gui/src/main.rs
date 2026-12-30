#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod home;
mod lifecycle;
#[cfg(test)]
mod lifecycle_tests;
mod lighting;
mod live_pointer;
#[allow(
    dead_code,
    reason = "The device sections are adopting the shared controls separately."
)]
mod pictures;
mod pointer;
mod profiles;
mod settings_page;
mod sound;
#[allow(
    dead_code,
    reason = "The device sections are adopting the shared controls separately."
)]
mod stage;
#[cfg(any(windows, test))]
mod startup;
#[allow(
    dead_code,
    reason = "Legacy colours are still used by device sections."
)]
mod theme;
mod ui;
mod updates;
#[allow(
    dead_code,
    reason = "The device sections are adopting the shared controls separately."
)]
mod widgets;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
mod windows_ui;

use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use eframe::egui::{self, vec2, Color32, Rect, Stroke, Ui, Vec2};
use lighting::LightUi;
use pointer::{MacroEdit, MacroUi};
use profiles::{Action, ProfilesUi};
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
use stage::Stage;

fn main() -> anyhow::Result<()> {
    let result = run();
    #[cfg(windows)]
    if let Err(e) = &result {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Rigsy can't start")
            .set_description(e.to_string())
            .show();
    }
    // The sound worker restores Windows audio before the installer starts.
    if let Some((verified, relaunch)) = result? {
        updates::install(verified, relaunch);
    }
    Ok(())
}

fn run() -> anyhow::Result<Option<(Verified, bool)>> {
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--gallery") {
        ui::gallery::run(std::env::args().skip(2))?;
        return Ok(None);
    }
    let Some(launch) = lifecycle::Launch::parse(std::env::args_os().skip(1))? else {
        return Ok(None);
    };
    open_window(launch)
}

fn open_window(launch: lifecycle::Launch) -> anyhow::Result<Option<(Verified, bool)>> {
    #[cfg(windows)]
    let (instance, start_hidden) = if launch.integrates() {
        let Some(instance) = windows::Instance::claim()? else {
            return Ok(None);
        };
        (Some(instance), launch.starts_in_tray())
    } else {
        (None, false)
    };
    let lifecycle::Launch { demo, config, page, .. } = launch;
    // Demo edits stay out of the real configuration unless asked for.
    let relaunch = config.is_none();
    let dir = Store::config_dir(config, demo)?;
    let pending_install = Arc::new(Mutex::new(None));
    let install_on_exit = pending_install.clone();
    eframe::run_native(
        "rigsy",
        window_options(),
        Box::new(move |cc| {
            ui::install(&cc.egui_ctx);
            let mut app = App::new(
                demo,
                dir,
                install_on_exit,
                &cc.egui_ctx,
                #[cfg(windows)]
                instance
                    .map(|instance| windows::Desktop::new(instance, start_hidden, &cc.egui_ctx)),
            );
            app.open_page = page.filter(|_| demo);
            #[cfg(windows)]
            let app = windows::WindowApp::new(app);
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("could not open a window: {e}"))?;
    let verified = pending_install.lock().unwrap().take();
    Ok(verified.map(|file| (file, relaunch)))
}

fn window_options() -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Rigsy")
            .with_app_id("rigsy")
            .with_icon(icon())
            .with_inner_size([1180.0, 800.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    }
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
    p.circle_stroke(
        at(MARK_KNOB),
        s * MARK_KNOB_RADIUS,
        Stroke::new(s * MARK_KNOB_LINE, ink),
    );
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
        let tile = vec2(
            ((p.x - 0.5).abs() - 0.29).max(0.0),
            ((p.y - 0.5).abs() - 0.29).max(0.0),
        );
        let line = body
            .windows(2)
            .map(|w| to_segment(p, w[0], w[1]))
            .fold(to_segment(p, MARK_LEG[0], MARK_LEG[1]), f32::min);
        let knob = ((p - MARK_KNOB).length() - MARK_KNOB_RADIUS).abs();
        // The knob's hole stays clear of the leg's round end.
        let hole = (p - MARK_KNOB).length() < MARK_KNOB_RADIUS - MARK_KNOB_LINE / 2.0;
        let line = if hole {
            0.0
        } else {
            cover(line - MARK_LINE / 2.0)
        };
        let ink = line.max(cover(knob - MARK_KNOB_LINE / 2.0));
        let palette = ui::palette::Palette::light();
        let c = palette.accent.lerp_to_gamma(palette.on_accent, ink);
        let alpha = (cover(tile.length() - 0.21) * 255.0).round() as u8;
        rgba.extend([c.r(), c.g(), c.b(), alpha]);
    }
    egui::IconData {
        rgba,
        width: N as u32,
        height: N as u32,
    }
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
            let label = if d.model.is_headset() {
                "Audio"
            } else {
                "Microphone"
            };
            t.push((Tab::Audio, label));
            if abilities(d.model.protocol).equalizer {
                t.push((Tab::Equaliser, "Equaliser"));
            }
        }
        t
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum View {
    Home,
    Device,
    Profiles,
    Settings,
}

/// Lists running programs every few seconds, off the interface thread.
struct Running {
    names: Arc<Mutex<Vec<String>>>,
    wanted: bool,
    interest: mpsc::Sender<bool>,
}

impl Running {
    fn ghub(&self) -> bool {
        self.names
            .lock()
            .unwrap()
            .iter()
            .any(|name| matches!(name.as_str(), "lghub.exe" | "lghub_agent.exe"))
    }

    fn start() -> Self {
        let (interest, changes) = mpsc::channel();
        let r = Running {
            names: Arc::default(),
            wanted: false,
            interest,
        };
        let names = r.names.clone();
        thread::spawn(move || {
            let watcher = Watcher;
            let mut wanted = false;
            loop {
                if wanted {
                    let running = watcher.running();
                    *names.lock().unwrap() = running;
                    match changes.recv_timeout(Duration::from_secs(2)) {
                        Ok(value) => wanted = value,
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                } else {
                    let Ok(value) = changes.recv() else { break };
                    wanted = value;
                }
            }
        });
        r
    }

    fn watch(&mut self, wanted: bool) {
        if self.wanted != wanted {
            self.wanted = wanted;
            let _ = self.interest.send(wanted);
        }
    }
}

struct App {
    manager: Manager,
    sound: rigsy_core::engine::Engine,
    pictures: pictures::Pictures,
    store: Store,
    settings: Settings,
    settings_problem: Option<String>,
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
    open_page: Option<String>,
    device: Option<String>,
    tab: Tab,
    light: LightUi,
    macro_ui: MacroUi,
    profiles_ui: ProfilesUi,
    updates: Option<updates::Updates>,
    home_edits: ui::parts::RowEdit,
    settings_edits: ui::parts::RowEdit,
    #[cfg(windows)]
    desktop: Option<windows::Desktop>,
    #[cfg(windows)]
    profile_file: Option<profiles::FileDialog>,
    stopping: bool,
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
    set(
        "alloy-origins-60",
        "ripple",
        &[Rgb(255, 90, 0), Rgb(255, 0, 90), Rgb(60, 0, 160)],
    );
    set("pulsefire-dart-wireless", "breathe", &[]);
    set(
        "pulsefire-surge",
        "wave",
        &[Rgb(0, 214, 170), Rgb(255, 200, 40)],
    );
    set(
        "quadcast-s",
        "gradient",
        &[Rgb(255, 60, 0), Rgb(255, 180, 60)],
    );
}

mod app;
mod device_page;
mod window;
