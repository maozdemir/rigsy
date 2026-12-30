use super::*;

pub(crate) const HEADER_ACTIONS_WIDTH: f32 = DROP_DOWN_WIDTH + 188.0;

impl App {
    pub(super) fn header_actions(&mut self, ui: &mut Ui) {
        let choices: Vec<_> = self
            .list
            .iter()
            .enumerate()
            .map(|(index, p)| (index, p.name.as_str()))
            .collect();
        let mut picked = self.current;
        let can_undo = !self.undo.is_empty() || self.changed_at.is_some();
        let changed = header_controls(ui, &choices, &mut picked, can_undo, !self.redo.is_empty());
        if self.problem.is_none() && self.changed_at.is_some() {
            ui.weak("Saving...");
        }
        match changed {
            HeaderAction::Profile => self.choose(picked),
            HeaderAction::Undo => self.step_history(true),
            HeaderAction::Redo => self.step_history(false),
            HeaderAction::None => {}
        }
    }

    pub(super) fn banners(&mut self, ui: &mut Ui) {
        for reason in [&self.problem, &self.rejected_edit].into_iter().flatten() {
            info_note(ui, Severity::Error, &format!("Not applied. {reason}"));
        }
        for reason in self.save_errors.values().chain(&self.settings_save_error) {
            info_note(ui, Severity::Error, &format!("Not saved. {reason}"));
        }
        if !self.app_scope.warnings.is_empty() {
            info_note(ui, Severity::Warning, &self.app_scope.warnings.join("\n"));
        }
        if let Some((message, bad, _)) = &self.notice {
            if *bad {
                if info_bar(ui, Severity::Error, message, None).dismissed {
                    self.notice = None;
                }
            } else {
                ui.weak(message);
            }
        }
        if let Some(problem) = &self.settings_problem {
            info_note(ui, Severity::Warning, problem);
        }
        if let Some(updates) = &mut self.updates {
            updates.banner(ui);
        }
        if let Some(warning) = self.sound.status().output_warning {
            info_note(ui, Severity::Warning, warning);
        }
        #[cfg(windows)]
        self.startup_notice(ui);
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum HeaderAction {
    None,
    Profile,
    Undo,
    Redo,
}

pub(crate) fn header_controls(
    ui: &mut Ui,
    choices: &[(usize, &str)],
    picked: &mut usize,
    undo: bool,
    redo: bool,
) -> HeaderAction {
    let redo = ui
        .add_enabled_ui(redo, |ui| icon_button(ui, Icon::Redo, "Redo"))
        .inner;
    let undo = ui
        .add_enabled_ui(undo, |ui| icon_button(ui, Icon::Undo, "Undo"))
        .inner;
    let picker = drop_down(ui, "Profile", picked, choices);
    if redo.clicked() {
        HeaderAction::Redo
    } else if undo.clicked() {
        HeaderAction::Undo
    } else if picker.changed() {
        HeaderAction::Profile
    } else {
        HeaderAction::None
    }
}
