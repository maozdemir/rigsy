use super::*;
use rigsy_core::apps::{
    self, AppInfo, Controller, Foreground, ForegroundEvent, ForegroundSource, Scope, Transition,
};

mod menu;
mod rows;

pub(super) struct AppScope {
    start: Instant,
    watcher: Box<dyn ForegroundSource>,
    controller: Controller,
    selected: Scope,
    applied: Option<Profile>,
    dirty: bool,
    next: Option<Duration>,
    pub(super) warnings: Vec<String>,
    dismissed: BTreeSet<String>,
    edit: Option<rows::BaselineEdit>,
    question_id: u64,
    demo: bool,
    focused: Option<bool>,
    menu: menu::Menu,
    hidden: bool,
    hidden_poll: Duration,
}

impl AppScope {
    pub(super) fn new(demo: bool) -> Self {
        let start = Instant::now();
        let watcher = if demo {
            Box::new(DemoForeground(true))
        } else {
            apps::watch_foreground(start)
        };
        Self {
            start,
            watcher,
            demo,
            controller: Controller::default(),
            selected: Scope::Everywhere,
            applied: None,
            dirty: true,
            next: None,
            warnings: Vec::new(),
            dismissed: BTreeSet::new(),
            edit: None,
            question_id: 0,
            focused: None,
            menu: menu::Menu::default(),
            hidden: false,
            hidden_poll: Duration::ZERO,
        }
    }

    pub(super) fn profile_changed(&mut self, profile: &Profile) {
        if matches!(&self.selected, Scope::App(name) if !profile.app_settings.iter().any(|app| &app.name == name))
        {
            self.selected = Scope::Everywhere;
            self.edit = None;
        }
        self.warnings = apps::warnings(profile);
        self.dirty = true;
    }
}

impl App {
    pub(super) fn scope_logic(&mut self, hidden: bool, ctx: &egui::Context) {
        let became_hidden = hidden && !self.app_scope.hidden;
        if became_hidden {
            self.select_scope(Scope::Everywhere);
        }
        let scope = &mut self.app_scope;
        scope.dirty |= scope.hidden != hidden;
        scope.hidden = hidden;
        let now = scope.start.elapsed();
        if hidden {
            if !became_hidden && now < scope.hidden_poll {
                ctx.request_repaint_after(scope.hidden_poll - now);
                return;
            }
            scope.hidden_poll = now + Duration::from_millis(500);
        }
        let base = &self.list[self.current];
        if scope.applied.is_none() {
            scope.profile_changed(base);
        }
        for event in scope.watcher.drain() {
            scope.controller.observe(base, event.foreground, event.at);
            scope.next = Some(Duration::ZERO);
        }
        if scope.demo || !scope.watcher.available() {
            let focused = !hidden && ctx.input(|input| input.focused);
            if scope.focused.replace(focused) != Some(focused) {
                let foreground = if focused {
                    Foreground::Rigsy
                } else if scope.demo {
                    Foreground::App(demo_app())
                } else {
                    Foreground::Unknown
                };
                scope.controller.observe(base, foreground, now);
                scope.next = Some(Duration::ZERO);
            }
        }
        self.update_scope();
        if !hidden {
            if let Some(next) = self.app_scope.next {
                ctx.request_repaint_after(next.saturating_sub(now));
            }
        }
    }

    pub(super) fn update_scope(&mut self) {
        let scope = &mut self.app_scope;
        let now = scope.start.elapsed();
        let dirty = std::mem::take(&mut scope.dirty);
        if !dirty && scope.next.is_none_or(|next| now < next) {
            return;
        }
        if dirty {
            scope
                .controller
                .set_edit_scope((!scope.hidden).then(|| scope.selected.clone()));
        }
        let base = &self.list[self.current];
        let desired = scope.controller.active_scope(base, now);
        scope.next = scope.controller.next_check(base, now);
        let Ok(profile) = apps::effective(base, &desired) else {
            return;
        };
        if let Some(change) = Transition::between(scope.applied.as_ref(), profile.clone()) {
            self.manager.apply_scoped(base, &change.profile);
            self.sound.apply(&change.profile);
            scope.applied = Some(change.profile);
        } else if dirty {
            // Everywhere can change behind an active override.
            self.manager.apply_scoped(base, &profile);
        }
    }

    pub(super) fn select_scope(&mut self, scope: Scope) {
        self.app_scope.edit = None;
        self.app_scope.menu = menu::Menu::default();
        if self.app_scope.selected != scope {
            self.app_scope.selected = scope;
            self.app_scope.dirty = true;
            self.home_edits = Default::default();
            self.light = LightUi::default();
            self.macro_ui = MacroUi::default();
        }
    }

    pub(super) fn selected_profile(&self) -> Profile {
        let base = &self.list[self.current];
        apps::effective(base, &self.app_scope.selected).unwrap_or_else(|_| base.clone())
    }

    pub(super) fn has_app_scope(&self) -> bool {
        self.app_scope.selected != Scope::Everywhere
    }

    pub(super) fn clear_scope_edit(&mut self) {
        self.app_scope.edit = None;
    }
}

fn demo_app() -> AppInfo {
    AppInfo::new("sample-game.exe", "Sample Game")
}

struct DemoForeground(bool);

impl ForegroundSource for DemoForeground {
    fn available(&self) -> bool {
        true
    }

    fn drain(&mut self) -> Vec<ForegroundEvent> {
        std::mem::take(&mut self.0)
            .then(|| ForegroundEvent {
                at: Duration::ZERO,
                foreground: Foreground::App(demo_app()),
            })
            .into_iter()
            .collect()
    }

    fn suggestions(&self) -> Vec<AppInfo> {
        vec![demo_app(), AppInfo::new("studio.exe", "Studio")]
    }
}
