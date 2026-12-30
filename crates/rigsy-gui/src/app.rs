use super::*;

impl App {
    pub(super) fn new(
        demo: bool,
        app_scope: app_scope::AppScope,
        dir: PathBuf,
        install_on_exit: Arc<Mutex<Option<Verified>>>,
        ctx: &egui::Context,
        #[cfg(windows)] mut desktop: Option<windows::Desktop>,
    ) -> Self {
        let store = Store::open(dir);
        let mut startup = load_profiles(&store, demo);
        #[cfg(windows)]
        load_startup(
            &store, desktop.as_mut(), &mut startup.settings,
            startup.settings_problem.is_some(), &mut startup.problems,
        );
        startup.select();
        Self::with_profiles(demo, app_scope, store, startup, install_on_exit, ctx, #[cfg(windows)] desktop)
    }

    fn with_profiles(
        demo: bool, app_scope: app_scope::AppScope, store: Store, startup: LoadedProfiles,
        install_on_exit: Arc<Mutex<Option<Verified>>>, ctx: &egui::Context,
        #[cfg(windows)] desktop: Option<windows::Desktop>,
    ) -> Self {
        let LoadedProfiles { settings, settings_problem, list, mut problems, current } = startup;
        let manager = Manager::start(if demo { Source::Demo } else { Source::Usb });
        #[cfg(windows)]
        let manager = {
            let mut manager = manager;
            if let Err(error) = manager.watch_session_end() {
                problems.push(format!("Can't listen for Windows sign-out. {error}"));
            }
            manager
        };
        let sound = rigsy_core::engine::Engine::start(demo);
        let pictures = pictures::Pictures::new(demo);
        let updates = updates::Updates::new(demo, settings.check_updates, ctx);
        settings_page::apply_theme(ctx, settings.theme);
        App {
            manager,
            app_scope,
            sound,
            pictures,
            store,
            chosen: settings.active.clone(),
            settings,
            settings_problem,
            saved: list[current].clone(),
            list,
            current,
            undo: Vec::new(),
            redo: Vec::new(),
            changed_at: None,
            problem: None,
            rejected_edit: None,
            save_errors: BTreeMap::new(),
            settings_save_error: None,
            notice: (!problems.is_empty()).then(|| (problems.join("\n"), true, Instant::now())),
            view: View::Home,
            open_page: None,
            device: None,
            tab: Tab::Lighting,
            light: LightUi::default(),
            macro_ui: MacroUi::default(),
            profiles_ui: ProfilesUi::default(),
            updates,
            home_edits: Default::default(),
            settings_edits: Default::default(),
            #[cfg(windows)]
            desktop,
            #[cfg(windows)]
            profile_file: None,
            stopping: false,
            install_on_exit,
            running: Running::start(),
            save_wait: None,
            lit: None,
        }
    }

    pub(super) fn shutdown(&mut self) {
        if self.stopping {
            return;
        }
        self.stopping = true;
        self.updates = None;
        self.commit();
        // An app's settings never stay behind on the devices.
        self.sound.request_stop();
        self.manager.shutdown();
        self.sound.stop();
    }

    pub(super) fn say(&mut self, text: impl Into<String>, bad: bool) {
        self.notice = Some((text.into(), bad, Instant::now()));
    }

    /// Sends the current profile to the devices, unless it would be unsafe.
    pub(super) fn push(&mut self) {
        match self.list[self.current].validate() {
            Ok(()) => {
                self.problem = None;
                self.rejected_edit = None;
                self.app_scope.profile_changed(&self.list[self.current]);
                self.update_scope();
            }
            Err(e) => self.problem = Some(e),
        }
    }

    /// Saves pending edits as one undo step.
    pub(super) fn commit(&mut self) {
        self.changed_at = None;
        let now = self.list[self.current].clone();
        if self.problem.is_some() || (now == self.saved && !self.save_errors.contains_key(&now.name)) {
            return;
        }
        if self.save_profile_at(self.current) && now != self.saved {
            self.undo.push(std::mem::replace(&mut self.saved, now));
            if self.undo.len() > 100 {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }

    pub(super) fn save_profile_at(&mut self, index: usize) -> bool {
        let profile = &self.list[index];
        match self.store.save(profile) {
            Ok(()) => {
                self.save_errors.remove(&profile.name);
                true
            }
            Err(error) => {
                self.save_errors.insert(profile.name.clone(), error.to_string());
                false
            }
        }
    }

    pub(super) fn step_history(&mut self, back: bool) {
        self.commit();
        self.clear_scope_edit();
        self.home_edits = Default::default();
        let (from, to) = if back {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        let Some(p) = from.pop() else { return };
        to.push(std::mem::replace(&mut self.saved, p.clone()));
        self.list[self.current] = p;
        self.push();
        self.save_profile_at(self.current);
    }

    pub(super) fn switch(&mut self, to: usize) {
        self.commit();
        self.home_edits = Default::default();
        if self.problem.take().is_some() {
            // Whatever was unsafe never reached disk, so go back to what did.
            self.list[self.current] = self.saved.clone();
        }
        self.current = to;
        self.select_scope(rigsy_core::apps::Scope::Everywhere);
        self.saved = self.list[to].clone();
        self.undo.clear();
        self.redo.clear();
        self.light = LightUi::default();
        self.macro_ui = MacroUi::default();
        self.push();
    }

    /// Switches because the person asked, and remembers it.
    pub(super) fn choose(&mut self, to: usize) {
        self.switch(to);
        self.chosen = self.list[to].name.clone();
        self.settings.active = self.chosen.clone();
        self.keep_settings();
    }

    pub(super) fn keep_settings(&mut self) {
        if self.settings_problem.is_some() {
            return;
        }
        self.settings_save_error = self.store.save_settings(&self.settings).err().map(|e| e.to_string());
    }

    pub(super) fn follow(&mut self) {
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

    pub(super) fn handle(&mut self, a: Action) {
        match a {
            Action::Use(i) => self.choose(i),
            Action::Say(text, bad) => self.say(text, bad),
            Action::FileDialog(dialog) => {
                #[cfg(windows)]
                {
                    self.profile_file = Some(dialog);
                }
                #[cfg(not(windows))]
                if let Some(path) = dialog.choose() {
                    self.handle(dialog.finish(&path, &self.list));
                }
            }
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
            Action::Rename(i, to) => self.rename_profile(i, to),
            Action::Delete(i) => self.delete_profile(i),
        }
    }

    fn rename_profile(&mut self, i: usize, to: String) {
        self.commit();
        let old = self.list[i].name.clone();
        match self.store.rename(&mut self.list[i], &to) {
            Ok(()) => {
                let new = self.list[i].name.clone();
                self.save_errors.remove(&old);
                if i == self.current {
                    // Undoing past a rename would bring the old file back.
                    self.saved = self.list[i].clone();
                    self.undo.clear();
                    self.redo.clear();
                    self.select_scope(rigsy_core::apps::Scope::Everywhere);
                    self.push();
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

    fn delete_profile(&mut self, i: usize) {
        self.commit();
        match self.store.delete(&self.list[i].name) {
            Ok(()) => {
                let gone = self.list.remove(i);
                self.save_errors.remove(&gone.name);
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

struct LoadedProfiles {
    settings: Settings,
    settings_problem: Option<String>,
    list: Vec<Profile>,
    problems: Vec<String>,
    current: usize,
}

impl LoadedProfiles {
    fn select(&mut self) {
        self.current = self.list.iter().position(|p| p.name == self.settings.active).unwrap_or(0);
        self.settings.active = self.list[self.current].name.clone();
    }
}

fn load_profiles(store: &Store, demo: bool) -> LoadedProfiles {
    let (settings, settings_problem) = match store.load_settings() {
        Ok(settings) => (settings, None),
        Err(e) => (
            Settings::default(),
            Some(format!("Can't read settings. {e}")),
        ),
    };
    let (mut list, bad) = store.load_all();
    let mut problems: Vec<_> = bad
        .iter()
        .map(|e| format!("{e}"))
        .collect();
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
    LoadedProfiles { settings, settings_problem, list, problems, current: 0 }
}

#[cfg(windows)]
fn load_startup(
    store: &Store,
    desktop: Option<&mut windows::Desktop>,
    settings: &mut Settings,
    unreadable: bool,
    problems: &mut Vec<String>,
) {
    if let Some(desktop) = desktop {
        if unreadable {
            desktop.show();
        } else {
            let before = settings.clone();
            if let Err(e) = desktop.load_startup(settings) {
                problems.push(format!("Could not set up launch at startup. {e}"));
            } else if *settings != before {
                if let Err(e) = store.save_settings(settings) {
                    problems.push(format!("Settings not saved. {e}"));
                }
            }
        }
    }
}
