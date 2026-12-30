use super::*;

impl App {
    pub(super) fn new(
        demo: bool, dir: PathBuf, install_on_exit: Arc<Mutex<Option<Verified>>>, ctx: &egui::Context,
        #[cfg(windows)] mut desktop: Option<windows::Desktop>,
    ) -> Self {
        let store = Store::open(dir);
        let (mut settings, settings_problem) = match store.load_settings() {
            Ok(settings) => (settings, None),
            Err(e) => (Settings::default(), Some(format!("Can't read settings. {e}"))),
        };
        let (mut list, bad) = store.load_all();
        let mut problems: Vec<_> = bad.iter().map(ToString::to_string).collect();
        #[cfg(windows)]
        if let Some(desktop) = &mut desktop {
            if settings_problem.is_some() {
                desktop.show();
            } else {
                let before = settings.clone();
                if let Err(e) = desktop.load_startup(&mut settings) {
                    problems.push(format!("Could not set up launch at startup. {e}"));
                } else if settings != before {
                    if let Err(e) = store.save_settings(&settings) {
                        problems.push(format!("Settings not saved. {e}"));
                    }
                }
            }
        }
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
        #[cfg(windows)]
        let manager = {
            let mut manager = manager;
            if let Err(error) = manager.watch_session_end() {
                problems.push(format!("Can't listen for Windows sign-out. {error}"));
            }
            manager
        };
        manager.apply(&list[current]);
        let sound = rigsy_core::engine::Engine::start(demo);
        sound.apply(&list[current]);
        let pictures = pictures::Pictures::new(demo);
        let profiles_ui = ProfilesUi::new(demo, settings.check_updates, ctx);
        App {
            manager,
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
            notice: (!problems.is_empty()).then(|| (problems.join("\n"), true, Instant::now())),
            view: View::Device,
            device: None,
            tab: Tab::Lighting,
            light: LightUi::default(),
            macro_ui: MacroUi::default(),
            profiles_ui,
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
        self.profiles_ui.updates = None;
        self.commit();
        // An app's settings never stay behind on the devices.
        self.sound.restore(&self.saved, Duration::from_millis(750));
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
                self.manager.apply(&self.list[self.current]);
                self.sound.apply(&self.list[self.current]);
            }
            Err(e) => self.problem = Some(e),
        }
    }

    /// Saves pending edits as one undo step.
    pub(super) fn commit(&mut self) {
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

    pub(super) fn step_history(&mut self, back: bool) {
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

    pub(super) fn switch(&mut self, to: usize) {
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
        if let Err(e) = self.store.save_settings(&self.settings) {
            self.say(format!("Settings not saved. {e}"), true);
        }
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
                { self.profile_file = Some(dialog); }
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
}
