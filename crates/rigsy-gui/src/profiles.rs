use eframe::egui::{self, Ui};
use rigsy_core::profile::{read_profile, write, Profile, Settings, Store};
use std::path::{Path, PathBuf};

use crate::{
    theme::*,
    updates::Updates,
    widgets::{icon_button, primary, toggle, Icon},
};

#[derive(Default)]
pub struct ProfilesUi {
    pub updates: Option<Updates>,
    rename: Option<(usize, String)>,
    confirm_delete: Option<usize>,
    new_app: String,
}

impl ProfilesUi {
    pub fn new(demo: bool, check_updates: bool, ctx: &egui::Context) -> Self {
        Self { updates: Updates::new(demo, check_updates, ctx), ..Self::default() }
    }
}

pub enum Action {
    Use(usize),
    Delete(usize),
    Add(Profile),
    Rename(usize, String),
    Say(String, bool),
    FileDialog(FileDialog),
}

pub enum FileDialog {
    Import,
    Export(Profile),
}

impl FileDialog {
    pub fn choose(&self) -> Option<PathBuf> {
        let dialog = rfd::FileDialog::new().add_filter("Rigsy profile", &["toml"]);
        match self {
            Self::Import => dialog.pick_file(),
            Self::Export(profile) => dialog.set_file_name(format!("{}.toml", profile.name)).save_file(),
        }
    }

    pub fn finish(self, path: &Path, list: &[Profile]) -> Action {
        match self {
            Self::Import => match read_profile(path) {
                Ok(mut profile) => {
                    profile.name = unique_name(list, &profile.name);
                    Action::Add(profile)
                }
                Err(e) => Action::Say(e.to_string(), true),
            },
            Self::Export(profile) => match write(path, &profile) {
                Ok(()) => Action::Say(format!("Exported to {}.", path.display()), false),
                Err(e) => Action::Say(e.to_string(), true),
            },
        }
    }
}

fn unique_name(list: &[Profile], base: &str) -> String {
    let taken = |name: &str| list.iter().any(|p| p.name.eq_ignore_ascii_case(name));
    if !taken(base) {
        return base.to_owned();
    }
    (2..).map(|n| format!("{base} {n}")).find(|n| !taken(n)).expect("unbounded range")
}

pub fn show(
    ui: &mut Ui,
    s: &mut ProfilesUi,
    list: &mut [Profile],
    current: usize,
    settings: &mut Settings,
    running: &[String],
    store: &Store,
) -> Option<Action> {
    let mut act = None;
    ui.heading("Profiles");
    ui.label(soft("A profile holds the settings for all your devices."));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if primary(ui, "New profile").clicked() {
            act = Some(Action::Add(Profile::new(unique_name(list, "New profile"))));
        }
        if ui.button("Import…").clicked() {
            act = Some(Action::FileDialog(FileDialog::Import));
        }
        ui.add_space(10.0);
        toggle(ui, &mut settings.follow_apps, "Switch when a listed app is running");
    });
    ui.add_space(10.0);

    let copies: Vec<(String, Profile)> =
        list.iter().map(|p| (unique_name(list, &format!("{} copy", p.name)), p.clone())).collect();
    let count = list.len();
    for (i, p) in list.iter_mut().enumerate() {
        let on = i == current;
        egui::Frame::new()
            .fill(if on { ACCENT_TINT } else { WELL })
            .stroke(egui::Stroke::new(1.0, if on { ACCENT } else { LINE }))
            .corner_radius(RADIUS)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.push_id(i, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let editing = matches!(&s.rename, Some((n, _)) if *n == i);
                        if editing {
                            let (_, text) = s.rename.as_mut().expect("checked above");
                            let r = ui.add(egui::TextEdit::singleline(text).desired_width(200.0));
                            if r.lost_focus() {
                                let (_, text) = s.rename.take().expect("checked above");
                                if !ui.input(|i| i.key_pressed(egui::Key::Escape)) && text.trim() != p.name {
                                    act = Some(Action::Rename(i, text));
                                }
                            } else {
                                r.request_focus();
                            }
                        } else {
                            ui.label(title(&p.name));
                            ui.label(soft(match p.devices.len() {
                                0 => "Changes nothing yet".to_string(),
                                1 => "1 device".into(),
                                n => format!("{n} devices"),
                            }));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if s.confirm_delete == Some(i) {
                                if ui.button("Keep").clicked() {
                                    s.confirm_delete = None;
                                }
                                let text = egui::RichText::new("Delete").color(egui::Color32::WHITE);
                                if ui.add(egui::Button::new(text).fill(BAD)).clicked() {
                                    s.confirm_delete = None;
                                    act = Some(Action::Delete(i));
                                }
                                ui.colored_label(BAD, format!("Delete \"{}\" for good?", p.name));
                                return;
                            }
                            if ui.add_enabled(count > 1, egui::Button::new("Delete")).clicked() {
                                s.confirm_delete = Some(i);
                            }
                            if ui.button("Export…").clicked() {
                                act = Some(Action::FileDialog(FileDialog::Export(p.clone())));
                            }
                            if ui.button("Duplicate").clicked() {
                                let (name, mut copy) = copies[i].clone();
                                copy.name = name;
                                copy.apps.clear();
                                act = Some(Action::Add(copy));
                            }
                            if ui.button("Rename").clicked() {
                                s.rename = Some((i, p.name.clone()));
                            }
                            if on {
                                ui.label(egui::RichText::new("In use").color(ACCENT));
                            } else if ui.button("Use").clicked() {
                                act = Some(Action::Use(i));
                            }
                        });
                    });
                    apps(ui, p, running, &mut s.new_app);
                });
            });
    }
    ui.add_space(8.0);
    ui.label(soft(format!("Profiles are plain text files in {}", store.dir().join("profiles").display())).small());
    act
}

fn apps(ui: &mut Ui, p: &mut Profile, running: &[String], typed: &mut String) {
    ui.horizontal_wrapped(|ui| {
        ui.label(soft("Apps"));
        let mut remove = None;
        for (i, a) in p.apps.iter().enumerate() {
            ui.push_id(i, |ui| {
                ui.label(a);
                if icon_button(ui, Icon::Cross, "Remove app").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            p.apps.remove(i);
        }
        let add = icon_button(ui, Icon::Plus, "Add an app");
        egui::Popup::menu(&add)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(250.0);
                let hint = egui::TextEdit::singleline(typed).hint_text("Program name, e.g. game.exe");
                let r = ui.add(hint);
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let mut pick = (enter && !typed.trim().is_empty()).then(|| typed.trim().to_string());
                ui.label(soft("Running now").small());
                let filter = typed.trim().to_lowercase();
                egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                    for name in running.iter().filter(|n| n.contains(&filter)) {
                        let b = egui::Button::selectable(false, name).min_size(egui::vec2(230.0, 26.0));
                        if ui.add(b).clicked() {
                            pick = Some(name.clone());
                        }
                    }
                });
                if let Some(name) = pick {
                    if !p.apps.contains(&name) {
                        p.apps.push(name);
                    }
                    typed.clear();
                    ui.close();
                }
            });
    });
}
