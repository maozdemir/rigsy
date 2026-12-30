use super::*;
use crate::ui::parts::{button, device_controls::text_field, info_note, scope_bar, Severity};

#[derive(Default)]
pub(super) struct Menu {
    name: String,
    rename: Option<String>,
    running: Option<Vec<AppInfo>>,
}

enum Action {
    Select(Scope),
    Add(AppInfo),
    Dismiss(String),
    Copy(Scope),
    Rename(String),
    Enable(bool),
    Reset,
    Remove,
}

impl App {
    pub(crate) fn scope_slot(&mut self, ui: &mut Ui) {
        if !self.app_scope.watcher.available() {
            info_note(
                ui,
                Severity::Info,
                "Foreground app settings are unavailable on this system.",
            );
        }
        let scope = &mut self.app_scope;
        let profile = &self.list[self.current];
        let mut action = None;
        let mut choices = vec![(Scope::Everywhere, "Everywhere".into())];
        choices.extend(profile.app_settings.iter().map(|app| {
            let title = if app.enabled {
                app.name.clone()
            } else {
                format!("{} (off)", app.name)
            };
            (Scope::App(app.name.clone()), title)
        }));
        let selected = scope.selected.clone();
        let prior = scope
            .controller
            .last_app_before_rigsy()
            .filter(|app| unlisted(profile, app))
            .cloned();
        if let Some(next) = scope_bar(ui, &selected, &choices, |ui| {
            if let Some(add) = add_menu(ui, scope, profile, prior.as_ref()) {
                action = Some(Action::Add(add));
            }
            if let Scope::App(name) = &selected {
                if let Some(app) = profile.app_settings.iter().find(|app| &app.name == name) {
                    if let Some(more) = more_menu(ui, &mut scope.menu, profile, app) {
                        action = Some(more);
                    }
                }
            }
        }) {
            scope.menu = Menu::default();
            action = Some(Action::Select(next));
        }
        if let Some(app) = prior.filter(|app| !scope.dismissed.contains(&app.exe)) {
            ui.horizontal_wrapped(|ui| {
                ui.weak(format!(
                    "You were just using {}. Give it its own settings?",
                    app.name
                ));
                if button(ui, "Add").clicked() {
                    action = Some(Action::Add(app.clone()));
                }
                if button(ui, "Dismiss").clicked() {
                    action = Some(Action::Dismiss(app.exe));
                }
            });
        }
        if let Some(action) = action {
            self.scope_action(action);
            self.update_scope();
        }
    }

    fn scope_action(&mut self, action: Action) {
        match action {
            Action::Select(scope) => return self.select_scope(scope),
            Action::Dismiss(exe) => {
                self.app_scope.dismissed.insert(exe);
                return;
            }
            _ => {}
        }
        self.commit();
        let profile = &mut self.list[self.current];
        let scope = self.app_scope.selected.clone();
        let result = match action {
            Action::Add(app) => apps::add(profile, &app.name, [&app.exe]),
            Action::Copy(source) => apps::copy_from(profile, &scope, &source).map(|()| scope),
            Action::Rename(name) => apps::rename(profile, &scope, &name),
            Action::Enable(on) => apps::enable(profile, &scope, on).map(|()| scope),
            Action::Reset => apps::reset_all(profile, &scope).map(|()| scope),
            Action::Remove => apps::remove(profile, &scope).map(|()| Scope::Everywhere),
            Action::Select(_) | Action::Dismiss(_) => unreachable!(),
        };
        match result {
            Ok(next) => {
                self.app_scope.menu = Menu::default();
                self.select_scope(next);
                self.push();
                self.commit();
            }
            Err(error) => self.say(error, true),
        }
    }
}

fn unlisted(profile: &Profile, app: &AppInfo) -> bool {
    apps::suggestible(&app.exe)
        && !profile
            .app_settings
            .iter()
            .any(|entry| entry.exe_names.contains(&app.exe))
}

fn add_menu(
    ui: &mut Ui,
    scope: &mut AppScope,
    profile: &Profile,
    prior: Option<&AppInfo>,
) -> Option<AppInfo> {
    ui.menu_button("Add app", |ui| {
        let mut picked = None;
        if let Some(app) = prior {
            if app_choice(ui, app) {
                return Some(app.clone());
            }
        }
        let recent = scope.watcher.recent();
        for app in recent
            .iter()
            .filter(|app| unlisted(profile, app) && prior != Some(app))
            .take(6)
        {
            if app_choice(ui, app) {
                return Some(app.clone());
            }
        }
        let submenu = ui.menu_button("Choose an app...", |ui| {
            let field = text_field(ui, "App name or executable", &mut scope.menu.name, 230.0);
            let name = scope.menu.name.trim();
            let query = name.to_lowercase();
            let running = scope
                .menu
                .running
                .get_or_insert_with(|| scope.watcher.running());
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    for app in running.iter().filter(|app| {
                        unlisted(profile, app)
                            && (app.name.to_lowercase().contains(&query)
                                || app.exe.contains(&query))
                    }) {
                        if app_choice(ui, app) {
                            picked = Some(app.clone());
                        }
                    }
                });
            let exe = if query.ends_with(".exe") {
                query
            } else {
                format!("{query}.exe")
            };
            let typed = AppInfo::new(exe, name.trim_end_matches(".exe"));
            if !name.is_empty()
                && unlisted(profile, &typed)
                && (button(ui, "Add typed name").clicked()
                    || field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)))
            {
                picked = Some(typed);
            }
            if picked.is_some() {
                ui.close();
            }
        });
        if submenu.inner.is_none() {
            scope.menu.running = None;
        }
        if picked.is_some() {
            ui.close();
        }
        picked
    })
    .inner
    .flatten()
}

fn app_choice(ui: &mut Ui, app: &AppInfo) -> bool {
    if button(ui, &app.name).on_hover_text(&app.exe).clicked() {
        ui.close();
        true
    } else {
        false
    }
}

fn more_menu(ui: &mut Ui, menu: &mut Menu, profile: &Profile, app: &apps::App) -> Option<Action> {
    ui.menu_button("More", |ui| {
        let mut action = None;
        if profile.app_settings.len() > 1 {
            ui.menu_button("Copy settings from", |ui| {
                for other in profile
                    .app_settings
                    .iter()
                    .filter(|other| other.name != app.name)
                {
                    if button(ui, &other.name).clicked() {
                        action = Some(Action::Copy(Scope::App(other.name.clone())));
                        ui.close();
                    }
                }
            });
        }
        if button(ui, "Rename").clicked() {
            menu.rename = Some(app.name.clone());
        }
        if let Some(name) = &mut menu.rename {
            let field = text_field(ui, "App name", name, 180.0);
            if button(ui, "Save name").clicked()
                || field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter))
            {
                action = Some(Action::Rename(name.clone()));
            }
        }
        if button(ui, if app.enabled { "Turn off" } else { "Turn on" }).clicked() {
            action = Some(Action::Enable(!app.enabled));
        }
        if button(ui, "Reset all").clicked() {
            action = Some(Action::Reset);
        }
        if button(ui, "Remove").clicked() {
            action = Some(Action::Remove);
        }
        if action.is_some() {
            ui.close();
        }
        action
    })
    .inner
    .flatten()
}
