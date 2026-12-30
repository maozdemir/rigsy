use eframe::egui::{self, Ui};
use rigsy_core::profile::{export_profile, read_profile, Profile, Store};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use crate::ui::{icons::Icon, parts::*};

#[test]
fn export_preserves_newer_fields_from_a_loaded_profile() {
    let dir = std::env::temp_dir().join(format!("rigsy-export-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("source.toml");
    let exported = dir.join("exported.toml");
    std::fs::write(&source, "name = 'Game'\n[devices.mouse.lighting]\nbrightness = 0.4\nlayers = []\nfuture_setting = 17\n")
        .unwrap();
    std::fs::write(&exported, "Existing export destination").unwrap();
    let profile = read_profile(&source).unwrap();
    let result = FileDialog::Export(profile).finish(&exported, &[]);
    let contents = std::fs::read_to_string(&exported).unwrap();
    std::fs::remove_file(source).unwrap();
    std::fs::remove_file(exported).unwrap();
    std::fs::remove_dir(dir).unwrap();
    assert!(matches!(result, Action::Say(_, false)));
    assert!(contents.contains("future_setting = 17"), "{contents}");
}

#[derive(Default)]
pub struct ProfilesUi {
    rename: Option<Rename>,
    confirm_delete: Option<String>,
    open_apps: BTreeSet<String>,
    new_app: String,
}

struct Rename {
    profile: String,
    value: String,
    focus: bool,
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
            Self::Export(profile) => dialog
                .set_file_name(format!("{}.toml", profile.name))
                .save_file(),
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
            Self::Export(profile) => match export_profile(path, &profile) {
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
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|n| !taken(n))
        .expect("unbounded range")
}

pub fn show(
    ui: &mut Ui,
    state: &mut ProfilesUi,
    list: &mut [Profile],
    current: usize,
    running: &[String],
    store: &Store,
) -> Option<Action> {
    let mut action = ui
        .horizontal(|ui| {
            if main_button(ui, "New profile").clicked() {
                Some(Action::Add(Profile::new(unique_name(list, "New profile"))))
            } else if button(ui, "Import").clicked() {
                Some(Action::FileDialog(FileDialog::Import))
            } else {
                None
            }
        })
        .inner;
    ui.add_space(4.0);
    let copies: Vec<_> = list
        .iter()
        .map(|p| unique_name(list, &format!("{} copy", p.name)))
        .collect();
    let count = list.len();
    for (index, profile) in list.iter_mut().enumerate() {
        let result = ui
            .push_id(egui::IdSalt::new(&profile.name), |ui| {
                let name = profile.name.clone();
                let action = full_row(ui, &name, |ui| {
                    profile_row(
                        ui,
                        state,
                        profile,
                        index,
                        index == current,
                        count,
                        &copies[index],
                    )
                });
                ui.indent("profile apps", |ui| profile_apps(ui, state, profile, running));
                action
            })
            .inner;
        action = result.or(action);
    }
    ui.label(
        egui::RichText::new(format!(
            "Profile files are in {}.",
            store.dir().join("profiles").display()
        ))
        .weak()
        .small(),
    );
    action
}

fn profile_row(
    ui: &mut Ui,
    state: &mut ProfilesUi,
    profile: &Profile,
    index: usize,
    in_use: bool,
    count: usize,
    copy_name: &str,
) -> Option<Action> {
    let result = ui
        .horizontal(|ui| {
            let controls = ["Use", "Rename", "More"]
                .iter()
                .map(|label| button_width(ui, label))
                .sum::<f32>()
                + 2.0 * ui.spacing().item_spacing.x;
            let name_width =
                (ui.available_width() - controls - ui.spacing().item_spacing.x).max(0.0);
            ui.allocate_ui_with_layout(
                egui::vec2(name_width, 32.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    let text_width = |label: &str| {
                        ui.painter()
                            .layout_no_wrap(
                                label.into(),
                                egui::TextStyle::Body.resolve(ui.style()),
                                egui::Color32::WHITE,
                            )
                            .size()
                            .x
                    };
                    let reserved = if in_use {
                        text_width("In use") + ui.spacing().item_spacing.x
                    } else {
                        0.0
                    };
                    let width = (name_width - reserved).max(0.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(width.min(text_width(&profile.name).ceil() + 2.0), 32.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(egui::RichText::new(&profile.name).strong())
                                    .truncate(),
                            )
                            .on_hover_text(&profile.name)
                        },
                    );
                    if in_use {
                        ui.weak("In use");
                    }
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let more = button(ui, "More").on_hover_text("Profile actions");
                let result = egui::Popup::menu(&more)
                    .show(|ui| {
                        if button(ui, "Duplicate").clicked() {
                            let mut copy = profile.clone();
                            copy.name = copy_name.into();
                            copy.apps.clear();
                            return Some(Action::Add(copy));
                        }
                        if button(ui, "Export").clicked() {
                            return Some(Action::FileDialog(FileDialog::Export(profile.clone())));
                        }
                        let delete = ui
                            .add_enabled_ui(count > 1, |ui| dangerous_button(ui, "Delete"))
                            .inner;
                        if delete.clicked() {
                            state.confirm_delete = Some(profile.name.clone());
                        }
                        None
                    })
                    .and_then(|response| response.inner);
                if button(ui, "Rename").clicked() {
                    state.rename = Some(Rename {
                        profile: profile.name.clone(),
                        value: profile.name.clone(),
                        focus: true,
                    });
                }
                let use_profile = ui.add_enabled_ui(!in_use, |ui| button(ui, "Use")).inner;
                if use_profile.clicked() {
                    Some(Action::Use(index))
                } else {
                    result
                }
            })
            .inner
        })
        .inner;
    if state.confirm_delete.as_ref() == Some(&profile.name) {
        confirm(ui, state, profile, index).or(result)
    } else if state
        .rename
        .as_ref()
        .is_some_and(|edit| edit.profile == profile.name)
    {
        rename(ui, state, profile, index).or(result)
    } else {
        result
    }
}

fn confirm(ui: &mut Ui, state: &mut ProfilesUi, profile: &Profile, index: usize) -> Option<Action> {
    ui.label(format!("Delete \"{}\" for good?", profile.name));
    ui.horizontal(|ui| {
        if button(ui, "Keep").clicked() {
            state.confirm_delete = None;
        }
        if dangerous_button(ui, "Delete").clicked() {
            state.confirm_delete = None;
            return Some(Action::Delete(index));
        }
        None
    })
    .inner
}

fn rename(ui: &mut Ui, state: &mut ProfilesUi, profile: &Profile, index: usize) -> Option<Action> {
    let edit = state.rename.as_mut()?;
    let field = ui.add(egui::TextEdit::singleline(&mut edit.value).hint_text("Profile name"));
    if std::mem::take(&mut edit.focus) {
        field.request_focus();
    }
    ui.ctx()
        .accesskit_node_builder(field.id, |node| node.set_label("Profile name"));
    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let save = button(ui, "Save name").clicked() || enter;
    let cancel = button(ui, "Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
    if save || cancel {
        let edit = state.rename.take()?;
        return (save && !cancel && edit.value.trim() != profile.name)
            .then_some(Action::Rename(index, edit.value));
    }
    None
}

fn profile_apps(ui: &mut Ui, state: &mut ProfilesUi, p: &mut Profile, running: &[String]) {
    let mut open = state.open_apps.contains(&p.name);
    let title = format!("Apps for {} ({})", p.name, p.apps.len());
    expander(ui, &title, None, &mut open, |ui| {
        remove_apps(ui, p);
        add_apps(ui, p, running, &mut state.new_app);
    });
    if open {
        state.open_apps.insert(p.name.clone());
    } else {
        state.open_apps.remove(&p.name);
    }
}

fn remove_apps(ui: &mut Ui, p: &mut Profile) {
    let mut remove = None;
    for (index, name) in p.apps.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(name);
            if icon_button(ui, Icon::Cross, &format!("Remove {name}")).clicked() {
                remove = Some(index);
            }
        });
    }
    if let Some(index) = remove {
        p.apps.remove(index);
    }
}

fn add_apps(ui: &mut Ui, p: &mut Profile, running: &[String], typed: &mut String) {
    let field = ui.add(egui::TextEdit::singleline(typed).hint_text("Program name, e.g. game.exe"));
    ui.ctx()
        .accesskit_node_builder(field.id, |node| node.set_label("Program name"));
    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let add = ui
        .add_enabled_ui(!typed.trim().is_empty(), |ui| button(ui, "Add app"))
        .inner
        .clicked();
    let filter = typed.trim().to_lowercase();
    let mut pick = ((enter || add) && !filter.is_empty()).then(|| typed.trim().to_owned());
    ui.label("Running now");
    egui::ScrollArea::vertical()
        .id_salt("running apps")
        .max_height(180.0)
        .show(ui, |ui| {
            for name in running.iter().filter(|name| name.contains(&filter)) {
                if button(ui, name).clicked() {
                    pick = Some(name.clone());
                }
            }
        });
    if let Some(name) = pick {
        if !p.apps.contains(&name) {
            p.apps.push(name);
        }
        typed.clear();
    }
}
