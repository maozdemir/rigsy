#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod lighting;
mod pictures;
mod pointer;
mod profiles;
mod sound;
mod stage;
mod theme;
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
    let mut args = std::env::args_os().skip(1);
    while let Some(a) = args.next() {
        match a.to_str() {
            Some("--demo") => demo = true,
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
    // Demo edits stay out of the real configuration unless asked for.
    let relaunch = config.is_none();
    let dir = Store::config_dir(config, demo)?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Rigsy")
            .with_app_id("rigsy")
            .with_icon(icon())
            .with_inner_size([1180.0, 800.0])
            .with_min_inner_size([940.0, 640.0]),
        ..Default::default()
    };
    let pending_install = Arc::new(Mutex::new(None));
    let install_on_exit = pending_install.clone();
    eframe::run_native(
        "rigsy",
        options,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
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
}

impl Tab {
    fn of(d: &Device) -> Vec<(Tab, &'static str)> {
        let mut t = Vec::new();
        if d.model.has_lights() {
            t.push((Tab::Lighting, "Lighting"));
        }
        if d.model.has_pointer_settings() {
            t.extend([
                (Tab::Sensitivity, "Sensitivity"),
                (Tab::Buttons, "Buttons"),
                (Tab::Macros, "Macros"),
                (Tab::Memory, "On-board memory"),
            ]);
        }
        if d.model.is_headset() {
            t.push((Tab::Audio, "Audio"));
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

impl App {
    fn new(
        demo: bool, dir: PathBuf, install_on_exit: Arc<Mutex<Option<Verified>>>, ctx: &egui::Context,
    ) -> Self {
        let store = Store::open(dir);
        let mut settings = store.settings();
        let (mut list, bad) = store.load_all();
        let mut problems: Vec<_> = bad.iter().map(|e| format!("Can't read profile. {e}")).collect();
        if list.is_empty() {
            let mut p = Profile::new("Default");
            if demo {
                seed_demo(&mut p);
            }
            for n in 2.. {
                match store.create(&p) {
                    Ok(()) => break,
                    Err(StoreError::Exists(_)) => p.name = format!("Default {n}"),
                    Err(e) => {
                        problems.push(format!("Can't save profiles. {e}"));
                        break;
                    }
                }
            }
            list.push(p);
        }
        let current = list.iter().position(|p| p.name == settings.active).unwrap_or(0);
        settings.active = list[current].name.clone();
        let manager = Manager::start(if demo { Source::Demo } else { Source::Usb });
        manager.apply(&list[current]);
        let sound = rigsy_core::engine::Engine::start(demo);
        sound.apply(&list[current]);
        let pictures = pictures::Pictures::new(demo);
        let profiles_ui =
            ProfilesUi::new(demo, settings.check_updates, pictures.unavailable_reason(), ctx);
        App {
            manager,
            sound,
            pictures,
            store,
            chosen: settings.active.clone(),
            settings,
            saved: list[current].clone(),
            list,
            current,
            undo: Vec::new(),
            redo: Vec::new(),
            changed_at: None,
            problem: None,
            notice: (!problems.is_empty()).then(|| (problems.join("\n"), true, Instant::now())),
            view: View::Device,
            device: None,
            tab: Tab::Lighting,
            light: LightUi::default(),
            macro_ui: MacroUi::default(),
            profiles_ui,
            install_on_exit,
            running: Running::start(),
            save_wait: None,
            lit: None,
        }
    }

    fn say(&mut self, text: impl Into<String>, bad: bool) {
        self.notice = Some((text.into(), bad, Instant::now()));
    }

    /// Sends the current profile to the devices, unless it would be unsafe.
    fn push(&mut self) {
        match self.list[self.current].validate() {
            Ok(()) => {
                self.problem = None;
                self.manager.apply(&self.list[self.current]);
                self.sound.apply(&self.list[self.current]);
            }
            Err(e) => self.problem = Some(e),
        }
    }

    /// Saves pending edits as one undo step.
    fn commit(&mut self) {
        self.changed_at = None;
        let now = self.list[self.current].clone();
        if now == self.saved || self.problem.is_some() {
            return;
        }
        match self.store.save(&now) {
            Ok(()) => {
                self.undo.push(std::mem::replace(&mut self.saved, now));
                if self.undo.len() > 100 {
                    self.undo.remove(0);
                }
                self.redo.clear();
            }
            Err(e) => self.say(format!("Not saved. {e}"), true),
        }
    }

    fn step_history(&mut self, back: bool) {
        self.commit();
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let Some(p) = from.pop() else { return };
        to.push(std::mem::replace(&mut self.saved, p.clone()));
        self.list[self.current] = p;
        self.push();
        if let Err(e) = self.store.save(&self.saved) {
            self.say(format!("Not saved. {e}"), true);
        }
    }

    fn switch(&mut self, to: usize) {
        self.commit();
        if self.problem.take().is_some() {
            // Whatever was unsafe never reached disk, so go back to what did.
            self.list[self.current] = self.saved.clone();
        }
        self.current = to;
        self.saved = self.list[to].clone();
        self.undo.clear();
        self.redo.clear();
        self.light = LightUi::default();
        self.macro_ui = MacroUi::default();
        self.push();
    }

    /// Switches because the person asked, and remembers it.
    fn choose(&mut self, to: usize) {
        self.switch(to);
        self.chosen = self.list[to].name.clone();
        self.settings.active = self.chosen.clone();
        self.keep_settings();
    }

    fn keep_settings(&mut self) {
        if let Err(e) = self.store.save_settings(&self.settings) {
            self.say(format!("Settings not saved. {e}"), true);
        }
    }

    fn follow(&mut self) {
        if !self.settings.follow_apps {
            return;
        }
        let names = self.running.names.lock().unwrap().clone();
        if names.is_empty() {
            return;
        }
        let want = autoswitch::choose(&self.list, &names).map_or(&self.chosen, |p| &p.name);
        if let Some(i) = self.list.iter().position(|p| p.name == *want) {
            if i != self.current {
                let text = format!("Switched to {}.", self.list[i].name);
                self.switch(i);
                self.say(text, false);
            }
        }
    }

    fn handle(&mut self, a: Action) {
        match a {
            Action::Use(i) => self.choose(i),
            Action::Say(text, bad) => self.say(text, bad),
            Action::Add(p) => {
                self.commit();
                match self.store.create(&p) {
                    Ok(()) => {
                        self.list.push(p);
                        self.choose(self.list.len() - 1);
                    }
                    Err(e) => self.say(e.to_string(), true),
                }
            }
            Action::Rename(i, to) => {
                self.commit();
                let old = self.list[i].name.clone();
                match self.store.rename(&mut self.list[i], &to) {
                    Ok(()) => {
                        let new = self.list[i].name.clone();
                        if i == self.current {
                            // Undoing past a rename would bring the old file back.
                            self.saved = self.list[i].clone();
                            self.undo.clear();
                            self.redo.clear();
                        }
                        if self.chosen == old {
                            self.chosen = new.clone();
                            self.settings.active = new;
                            self.keep_settings();
                        }
                    }
                    Err(e) => self.say(e.to_string(), true),
                }
            }
            Action::Delete(i) => {
                self.commit();
                match self.store.delete(&self.list[i].name) {
                    Ok(()) => {
                        let gone = self.list.remove(i);
                        if i < self.current {
                            self.current -= 1;
                        } else if i == self.current {
                            let next = i.min(self.list.len() - 1);
                            self.current = next;
                            self.saved = self.list[next].clone();
                            self.choose(next);
                        }
                        if self.chosen == gone.name {
                            self.choose(self.current);
                        }
                    }
                    Err(e) => self.say(e.to_string(), true),
                }
            }
        }
    }

    // --------------------------------------------------------- chrome

    fn rail(&mut self, ui: &mut Ui, devices: &[Arc<Device>]) {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
            mark(ui.painter(), r, ACCENT);
            ui.heading("Rigsy");
        });
        ui.label(soft("Unofficial control app for HyperX devices").small());
        ui.add_space(12.0);

        for d in devices {
            let st = d.status();
            let on = matches!(self.view, View::Device) && self.device.as_ref() == Some(&d.id);
            let r = rail_row(ui, on, d.model.name, |p, r, ink| {
                stage::glyph(p, r, d.model.layout().body, ink);
            }, &rail_state(&st));
            if let Some(b) = st.battery.filter(|_| st.link == Link::Ready) {
                widgets::battery(ui, pos2(r.rect.max.x - 36.0, r.rect.min.y + 27.0), b, st.charging == Some(true));
            }
            if r.clicked() {
                self.view = View::Device;
                if self.device.as_ref() != Some(&d.id) {
                    self.open(d);
                }
            }
        }
        for u in self.manager.unrecognised() {
            ui.label(soft(format!("{} isn't supported yet ({:04x}:{:04x})", u.name, u.vid, u.pid)).small());
        }
        if let Some(p) = self.manager.problem() {
            ui.colored_label(BAD, format!("USB access failed. {p}"));
        }

        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            let on = matches!(self.view, View::Profiles);
            let r = rail_row(ui, on, "Profiles", |p, r, ink| {
                for (i, w) in [20.0, 20.0, 12.0].iter().enumerate() {
                    let y = r.center().y - 6.0 + i as f32 * 6.0;
                    p.line_segment([pos2(r.min.x + 5.0, y), pos2(r.min.x + 5.0 + w, y)], Stroke::new(1.7, ink));
                }
            }, &format!("{} in use", self.list[self.current].name));
            if r.clicked() {
                self.view = View::Profiles;
            }
        });
    }

    fn open(&mut self, d: &Device) {
        self.device = Some(d.id.clone());
        self.light = LightUi::default();
        let tabs = Tab::of(d);
        if !tabs.iter().any(|(t, _)| *t == self.tab) {
            self.tab = tabs.first().map_or(Tab::Lighting, |t| t.0);
        }
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(soft("Profile"));
            let mut to = None;
            egui::ComboBox::from_id_salt("profile")
                .width(190.0)
                .selected_text(self.list[self.current].name.as_str())
                .show_ui(ui, |ui| {
                    for (i, p) in self.list.iter().enumerate() {
                        if ui.selectable_label(i == self.current, &p.name).clicked() && i != self.current {
                            to = Some(i);
                        }
                    }
                });
            if let Some(i) = to {
                self.choose(i);
            }
            let can_undo = !self.undo.is_empty() || self.changed_at.is_some();
            if ui.add_enabled(can_undo, egui::Button::new("Undo")).on_hover_text("Ctrl+Z").clicked() {
                self.step_history(true);
            }
            if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Redo")).on_hover_text("Ctrl+Shift+Z").clicked() {
                self.step_history(false);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(p) = &self.problem {
                    ui.colored_label(BAD, format!("Not applied. {p}"));
                } else if let Some((text, bad, _)) = &self.notice {
                    ui.colored_label(if *bad { BAD } else { ACCENT }, text);
                } else if self.changed_at.is_some() {
                    ui.label(soft("Saving…"));
                } else {
                    ui.label(soft("All changes saved"));
                }
            });
        });
    }

    // --------------------------------------------------------- device page

    fn device_page(&mut self, ui: &mut Ui, d: &Arc<Device>) {
        let st = d.status();
        let tabs = Tab::of(d);
        let mut config =
            self.list[self.current].devices.get(&d.id).cloned().unwrap_or_default();
        let before = config.clone();

        // Stage
        let height = (ui.available_height() * 0.43).clamp(240.0, 430.0);
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        ui.painter().rect_filled(area, 0.0, STAGE);
        let p = ui.painter().clone();
        let head = egui::FontId::new(20.0, semibold());
        let name = p.text(area.min + vec2(22.0, 16.0), Align2::LEFT_TOP, d.model.name, head, STAGE_TEXT);
        let line = stage_line(d, &st, &config, self.tab);
        p.text(pos2(name.max.x + 14.0, name.max.y - 3.0), Align2::LEFT_BOTTOM, line,
            egui::FontId::proportional(15.0), STAGE_SOFT);
        if d.simulated {
            p.text(pos2(area.max.x - 22.0, name.max.y - 3.0), Align2::RIGHT_BOTTOM, "Simulated device",
                egui::FontId::proportional(15.0), STAGE_SOFT);
        }
        let lights = self.tab == Tab::Lighting && d.model.has_lights();
        let none = BTreeSet::new();
        let view = Stage {
            layout: d.model.layout(),
            frame: &st.frame,
            picked: if lights { &self.light.picked } else { &none },
            pickable: lights && config.lighting.is_some(),
            painting: self.light.painting(&config),
            button: self.lit.filter(|_| self.tab == Tab::Buttons),
        };
        let canvas = Rect::from_min_max(area.min + vec2(40.0, 56.0), area.max - vec2(40.0, 20.0));
        let picture = self.pictures.texture(ui, d, &st, &self.settings, canvas);
        let touch = view.show(ui, canvas, picture);
        if let Some(t) = touch {
            let extend = ui.input(|i| i.modifiers.shift || i.modifiers.command);
            self.light.touch(&mut config, t, extend);
        }

        self.pictures.colour_choice(ui, d, &mut self.settings);
        match &st.link {
            Link::Blocked(why) | Link::Failed(why) if !sound::supports(d) => {
                blocked(ui, &st.link, why);
                return;
            }
            _ => {}
        }

        // Tabs
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 4, bottom: 0 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 22.0;
                for (t, label) in &tabs {
                    if tab(ui, self.tab == *t, label).clicked() {
                        self.tab = *t;
                    }
                }
            });
        });
        let y = ui.cursor().min.y - 8.0;
        ui.painter().hline(area.x_range(), y, Stroke::new(1.0, LINE));

        let mut macros = self.list[self.current].macros.clone();
        let mut edit = None;
        egui::ScrollArea::vertical().id_salt(self.tab as u8).auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(22, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                match self.tab {
                    Tab::Lighting => lighting::show(ui, &mut self.light, &mut config, d.model.layout()),
                    Tab::Sensitivity => {
                        pointer::sensitivity(ui, &mut config, &st, d.model.slug.contains("wireless"))
                    }
                    Tab::Buttons => self.lit = pointer::buttons(ui, &mut config, &macros),
                    Tab::Macros => edit = pointer::macros(ui, &mut self.macro_ui, &mut macros),
                    Tab::Memory => {
                        let saved = matches!(&self.save_wait, Some((id, n)) if *id == d.id && st.saves > *n);
                        if pointer::onboard(ui, &mut config, d, &st, saved) {
                            self.save_wait = Some((d.id.clone(), st.saves));
                        }
                    }
                    Tab::Audio => {
                        if let Link::Blocked(why) | Link::Failed(why) = &st.link {
                            blocked(ui, &st.link, why);
                        } else {
                            audio::show(ui, &mut config, d, &st);
                        }
                        sound::show(ui, &mut config, d, &self.sound.status());
                    }
                    Tab::Equaliser => audio::equaliser(ui, &mut config),
                }
            });
        });

        let profile = &mut self.list[self.current];
        if config != before {
            if config == DeviceConfig::default() {
                profile.devices.remove(&d.id);
            } else {
                profile.devices.insert(d.id.clone(), config);
            }
        }
        profile.macros = macros;
        if let Some(e) = edit {
            for b in profile.devices.values_mut().filter_map(|c| c.buttons.as_mut()) {
                for button in Button::ALL {
                    let slot = b.get_mut(button);
                    match (&e, &*slot) {
                        (MacroEdit::Renamed(old, new), Binding::Macro(n)) if n == old => {
                            *slot = Binding::Macro(new.clone());
                        }
                        (MacroEdit::Deleted(old), Binding::Macro(n)) if n == old => {
                            *slot = button.default_binding();
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    fn empty(&self, ui: &mut Ui) {
        ui.add_space(ui.available_height() * 0.28);
        ui.vertical_centered(|ui| {
            ui.set_max_width(480.0);
            if !self.manager.ready() {
                ui.label(title("Looking for devices…"));
                return;
            }
            ui.heading("Plug in a HyperX device");
            ui.label(soft("Keyboards, mice, headsets, microphones and lit mouse mats appear here within a few seconds. Run \"rigsy models\" to see every supported one."));
            ui.add_space(6.0);
            ui.label(soft("To look around without hardware, start it like this:"));
            // Barlow joins two hyphens into a dash, so this one is monospaced.
            ui.add(egui::Label::new(egui::RichText::new("rigsy-gui --demo").monospace()).selectable(true));
        });
    }
}

fn blocked(ui: &mut Ui, link: &Link, why: &str) {
    egui::Frame::new().inner_margin(22).show(ui, |ui| {
        if matches!(link, Link::Failed(_)) {
            ui.label(title("This device stopped responding"));
            ui.label(soft("Rigsy will try again in a few seconds. If that doesn't help, unplug it and plug it back in."));
        } else if cfg!(target_os = "linux") {
            ui.label(title("Linux isn't letting Rigsy open this device"));
            ui.label(soft("Run this once in a terminal, then unplug the device and plug it back in:"));
            let cmd = "rigsy udev-rules | sudo tee /etc/udev/rules.d/70-rigsy.rules && sudo udevadm control --reload";
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(egui::RichText::new(cmd).monospace().size(12.5)).selectable(true).wrap());
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(cmd.into());
                }
            });
        } else {
            ui.label(title("Rigsy can't open this device"));
            ui.label(soft("Another program may be using it. Close other device software; Rigsy keeps trying."));
        }
        ui.add_space(4.0);
        ui.label(soft(format!("Details: {why}")).small());
    });
}

fn rail_state(st: &Status) -> String {
    match &st.link {
        Link::Asleep => "Off or out of range".into(),
        Link::Blocked(_) => "Needs permission".into(),
        Link::Failed(_) => "Not responding".into(),
        Link::Ready => match st.battery {
            Some(b) if st.charging == Some(true) => format!("{b}%, charging"),
            Some(b) => format!("{b}%"),
            None => "Connected".into(),
        },
    }
}

fn stage_line(d: &Device, st: &Status, c: &DeviceConfig, tab: Tab) -> String {
    match tab {
        _ if st.link != Link::Ready => rail_state(st),
        _ if d.model.protocol == rigsy_core::protocol::Protocol::DisplayOnly => rail_state(st),
        Tab::Lighting => lighting::headline(c),
        Tab::Audio => match (st.battery, st.mic_muted) {
            (Some(b), Some(true)) => format!("Battery {b}%, microphone muted"),
            (Some(b), _) => format!("Battery {b}%"),
            _ => "Waiting for a reading".into(),
        },
        Tab::Equaliser => match c.headset.as_ref().and_then(|h| h.equalizer) {
            Some(curve) => curve_name(&curve).into(),
            None => "The headset's own curve".into(),
        },
        Tab::Sensitivity => match &c.pointer {
            Some(p) => {
                let i = st.active_stage.map_or(p.active_stage, usize::from).min(p.stages.len() - 1);
                format!("{} DPI", p.stages[i].dpi)
            }
            None => "Stored DPI".into(),
        },
        _ if d.model.has_pointer_settings() => String::new(),
        _ => "Connected".into(),
    }
}

fn rail_row(
    ui: &mut Ui,
    on: bool,
    name: &str,
    draw: impl FnOnce(&egui::Painter, Rect, Color32),
    detail: &str,
) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, on, format!("{name}, {detail}"))
    });
    let p = ui.painter();
    if on {
        p.rect_filled(rect, 6.0, WELL);
        p.rect_stroke(rect, 6.0, Stroke::new(1.0, ACCENT), StrokeKind::Inside);
    } else if r.hovered() {
        p.rect_filled(rect, 6.0, PANEL);
    }
    if r.has_focus() {
        p.rect_stroke(rect, 6.0, Stroke::new(2.0, ACCENT), StrokeKind::Inside);
    }
    let pic = Rect::from_min_size(rect.min + vec2(8.0, 9.0), vec2(30.0, 30.0));
    draw(p, pic, if on { ACCENT } else { INK });
    let x = pic.max.x + 9.0;
    let clip = p.with_clip_rect(rect);
    clip.text(pos2(x, rect.min.y + 6.0), Align2::LEFT_TOP, name, egui::FontId::new(15.0, medium()), INK);
    clip.text(pos2(x, rect.min.y + 25.0), Align2::LEFT_TOP, detail, egui::FontId::proportional(13.0), INK_SOFT);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn tab(ui: &mut Ui, on: bool, label: &str) -> egui::Response {
    let font = egui::FontId::new(16.0, if on { semibold() } else { medium() });
    let ink = if on { ACCENT } else { INK };
    let text = ui.painter().layout_no_wrap(label.into(), font, ink);
    let (rect, r) = ui.allocate_exact_size(vec2(text.size().x, 34.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, label));
    ui.painter().galley(pos2(rect.min.x, rect.min.y + 6.0), text, ink);
    if on || r.hovered() || r.has_focus() {
        let color = if on || r.has_focus() { ACCENT } else { LINE };
        ui.painter().hline(rect.x_range(), rect.max.y - 1.0, Stroke::new(3.0, color));
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        self.macro_ui.capture(input);
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Ctrl+Shift+Z has to be tried first: Ctrl+Z also matches it.
        let redo = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z);
        let undo = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Z);
        if !ctx.egui_wants_keyboard_input() {
            if ctx.input_mut(|i| i.consume_shortcut(&redo)) {
                self.step_history(false);
            } else if ctx.input_mut(|i| i.consume_shortcut(&undo)) {
                self.step_history(true);
            }
        }
        if self.notice.as_ref().is_some_and(|(_, bad, t)| t.elapsed().as_secs() >= if *bad { 12 } else { 4 }) {
            self.notice = None;
        }
        self.running.wanted.store(
            self.settings.follow_apps || matches!(self.view, View::Profiles),
            Ordering::Relaxed,
        );
        self.follow();

        let devices = self.manager.devices();
        let shown = self.device.as_ref().and_then(|id| devices.iter().find(|d| d.id == *id)).cloned();
        let shown = shown.or_else(|| {
            let first = devices.first().cloned()?;
            self.open(&first);
            Some(first)
        });
        let mut act = None;

        egui::Panel::left("rail")
            .exact_size(244.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(CHASSIS).inner_margin(14))
            .show(ui, |ui| self.rail(ui, &devices));
        egui::Panel::top("bar")
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::symmetric(22, 9)))
            .show(ui, |ui| {
                self.top_bar(ui);
                if let Some(updates) = &mut self.profiles_ui.updates {
                    updates.banner(ui);
                }
                if let Some(warning) = self.sound.status().output_warning {
                    ui.colored_label(WARN, warning);
                }
            });
        // The bar can switch or undo; everything after this is an edit.
        let before = match self.view {
            View::Device => vec![self.list[self.current].clone()],
            View::Profiles => self.list.clone(),
        };
        let settings = self.settings.clone();
        egui::CentralPanel::default().frame(egui::Frame::new().fill(PANEL)).show(ui, |ui| match self.view {
            View::Profiles => {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    egui::Frame::new().inner_margin(22).show(ui, |ui| {
                        let running = self.running.names.lock().unwrap().clone();
                        act = profiles::show(
                            ui, &mut self.profiles_ui, &mut self.list, self.current, &mut self.settings,
                            &running, &self.store,
                        );
                    });
                });
            }
            View::Device => match &shown {
                Some(d) => self.device_page(ui, d),
                None => self.empty(ui),
            },
        });

        self.notice_edits(&before);
        if self.settings != settings {
            self.keep_settings();
            if !self.settings.follow_apps && self.list[self.current].name != self.chosen {
                if let Some(i) = self.list.iter().position(|p| p.name == self.chosen) {
                    self.switch(i);
                }
            }
        }
        if self.changed_at.is_some_and(|t| t.elapsed() > Duration::from_millis(600))
            && !ctx.input(|i| i.pointer.any_down())
        {
            self.commit();
        }
        if let Some(a) = act {
            self.handle(a);
        }
        if !ctx.input(|i| i.viewport().close_requested()) {
            let verified = self.profiles_ui.updates.as_mut().and_then(updates::Updates::poll);
            if let Some(verified) = verified {
                let profile_saved = if self.list[self.current] == self.saved {
                    self.store.save(&self.saved).is_ok()
                } else {
                    self.commit();
                    self.list[self.current] == self.saved
                };
                let saved = profile_saved && self.store.save_settings(&self.settings).is_ok();
                if let Some(updates) = &mut self.profiles_ui.updates {
                    updates.queue_install(verified, saved, &mut self.install_on_exit.lock().unwrap(), &ctx);
                }
            }
        }

        // Lights animate at the hardware's frame rate; otherwise just keep
        // battery levels and hot-plugging fresh.
        let moving = matches!(self.view, View::Device)
            && shown.as_ref().is_some_and(|d| !d.status().frame.is_empty())
            && ctx.input(|i| i.focused);
        let busy = moving || self.changed_at.is_some() || !self.manager.ready();
        ctx.request_repaint_after(Duration::from_millis(if busy { 33 } else { 500 }));
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.profiles_ui.updates = None;
        self.sound.request_stop();
        self.commit();
    }
}

impl App {
    /// Reacts to whatever this frame's widgets changed. `before` holds the
    /// profiles that were on screen.
    fn notice_edits(&mut self, before: &[Profile]) {
        for old in before {
            let Some(i) = self.list.iter().position(|p| p.name == old.name) else { continue };
            if self.list[i] == *old {
                continue;
            }
            if i == self.current {
                self.changed_at = Some(Instant::now());
                self.push();
            } else if let Err(e) = self.store.save(&self.list[i]) {
                // Only the app list of an idle profile can change.
                self.say(format!("Not saved. {e}"), true);
            }
        }
    }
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
