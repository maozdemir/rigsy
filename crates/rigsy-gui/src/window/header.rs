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
        if let Some(problem) = self.problem.as_deref().or_else(|| self.save_error()) {
            ui.add(egui::Label::new(
                egui::RichText::new("Save failed").color(Palette::of(ui).bad),
            ))
            .on_hover_text(problem);
        } else if self.changed_at.is_some() {
            ui.weak("Saving...");
        }
        match changed {
            HeaderAction::Profile => self.choose(picked),
            HeaderAction::Undo => self.step_history(true),
            HeaderAction::Redo => self.step_history(false),
            HeaderAction::None => {}
        }
    }

    pub(super) fn save_error(&self) -> Option<&str> {
        self.notice.as_ref().and_then(|(message, bad, _)| {
            (*bad
                && (message.starts_with("Not saved.")
                    || message.starts_with("Settings not saved.")))
            .then_some(message.as_str())
        })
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
