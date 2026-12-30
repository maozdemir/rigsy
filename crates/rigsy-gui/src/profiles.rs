use eframe::egui::{self, Ui};
use rigsy_core::profile::{read_profile, write, Profile, Store};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use crate::ui::{icons::Icon, parts::*};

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
    let copies: Vec<_> = list
        .iter()
        .map(|p| unique_name(list, &format!("{} copy", p.name)))
        .collect();
    let count = list.len();
    for (index, profile) in list.iter_mut().enumerate() {
        let result = ui
            .push_id(egui::IdSalt::new(&profile.name), |ui| {
                let action = profile_row(ui, state, profile, index, index == current, count, &copies[index]);
                profile_apps(ui, state, profile, running);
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
    ui: &mut Ui, state: &mut ProfilesUi, profile: &Profile,
    index: usize, in_use: bool, count: usize, copy_name: &str,
) -> Option<Action> {
    let mut action = None;
    full_row(ui, &profile.name, |ui| {
        let status = match (in_use, profile.devices.len()) {
            (true, _) => "In use".into(),
            (false, 1) => "1 device".into(),
            (false, count) => format!("{count} devices"),
        };
        ui.horizontal_wrapped(|ui| {
            ui.strong(&profile.name);
            ui.label(egui::RichText::new(status).weak());
        });
        if state.confirm_delete.as_ref() == Some(&profile.name) {
            action = confirm(ui, state, profile, index);
        } else if state
            .rename
            .as_ref()
            .is_some_and(|edit| edit.profile == profile.name)
        {
            action = rename(ui, state, profile, index);
        } else {
            action = actions(ui, state, profile, index, count, in_use, copy_name);
        }
    });
    action
}

fn actions(
    ui: &mut Ui,
    state: &mut ProfilesUi,
    profile: &Profile,
    index: usize,
    count: usize,
    in_use: bool,
    copy_name: &str,
) -> Option<Action> {
    ui.horizontal_wrapped(|ui| {
        if !in_use && button(ui, "Use").clicked() {
            return Some(Action::Use(index));
        }
        if button(ui, "Rename").clicked() {
            state.rename = Some(Rename {
                profile: profile.name.clone(),
                value: profile.name.clone(),
                focus: true,
            });
        }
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
        if count == 1 {
            ui.label(
                egui::RichText::new("Keep at least one profile.")
                    .weak()
                    .small(),
            );
        }
        if delete.clicked() {
            state.confirm_delete = Some(profile.name.clone());
        }
        None
    })
    .inner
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
