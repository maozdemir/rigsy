use super::*;
use crate::ui::parts::{Question, ScopeEdit, ScopedRows};
use apps::{EditError, EverywhereValue, Setting, SettingValue};

pub(super) struct BaselineEdit {
    edited: Profile,
    touched: Vec<(String, Setting)>,
    accepted: Vec<(String, Setting, SettingValue)>,
    device: String,
    question: Question,
}

impl App {
    pub(crate) fn scope_rows<R>(
        &mut self,
        ui: &mut Ui,
        id: &str,
        body: impl FnOnce(&mut Self, &mut Ui) -> R,
    ) -> (R, Option<ScopeEdit>) {
        let base = &self.list[self.current];
        let selected = self.app_scope.selected.clone();
        let last = self
            .app_scope
            .controller
            .last_app_before_rigsy()
            .and_then(|app| {
                base.app_settings
                    .iter()
                    .find(|entry| entry.enabled && entry.exe_names.contains(&app.exe))
            })
            .map_or(Scope::Everywhere, |app| Scope::App(app.name.clone()));
        let question = self
            .app_scope
            .edit
            .as_ref()
            .filter(|edit| edit.device == id || edit.question.setting == Setting::Macros)
            .map(|edit| edit.question.clone());
        let rows = ScopedRows::new(base, &selected, &last, id, question);
        ui.push_id(&selected, |ui| rows.show(ui, |ui| body(self, ui)))
            .inner
    }

    pub(crate) fn edit_scoped(
        &mut self,
        id: &str,
        status: &Status,
        before: &Profile,
        edited: Profile,
        action: Option<ScopeEdit>,
    ) {
        match action {
            Some(ScopeEdit::Cancel) => self.app_scope.edit = None,
            Some(ScopeEdit::Reset(setting)) => {
                self.commit();
                let result = apps::reset(
                    &mut self.list[self.current],
                    &self.app_scope.selected,
                    id,
                    setting,
                );
                if let Err(error) = result {
                    self.rejected_edit = Some(error);
                } else {
                    self.app_scope.edit = None;
                    self.push();
                    self.commit();
                }
            }
            Some(ScopeEdit::Undo(previous)) => self.undo_row(id, before, &edited, previous),
            Some(ScopeEdit::Save(answer)) => self.save_baseline(id, status, &answer),
            None if *before != edited => {
                let touched = apps::changed_settings(before, &edited);
                if touched.is_empty() && self.has_app_scope() {
                    return;
                }
                self.submit_scoped(id, status, edited, touched, Vec::new());
            }
            None => {}
        }
    }

    fn undo_row(
        &mut self,
        id: &str,
        before: &Profile,
        edited: &Profile,
        previous: Vec<(Setting, SettingValue)>,
    ) {
        let Scope::App(name) = &self.app_scope.selected else {
            return;
        };
        let mut next = self.list[self.current].clone();
        let Some(app) = next.app_settings.iter_mut().find(|app| app.name == *name) else {
            return;
        };
        let patch = app.devices.entry(id.into()).or_default();
        for (device, setting) in apps::changed_settings(before, edited) {
            if device == id {
                if let Some((_, value)) = previous.iter().find(|(key, _)| *key == setting) {
                    patch.insert(setting.key().into(), value.clone());
                } else {
                    patch.remove(setting.key());
                }
            }
        }
        if patch.is_empty() {
            app.devices.remove(id);
        }
        if let Err(error) = next.validate() {
            self.rejected_edit = Some(error);
        } else {
            self.commit();
            self.list[self.current] = next;
            self.app_scope.edit = None;
            self.push();
            self.commit();
        }
    }

    fn save_baseline(&mut self, id: &str, status: &Status, answer: &str) {
        let Some(mut edit) = self.app_scope.edit.take() else {
            return;
        };
        match apps::parse_setting_value(answer) {
            Ok(value) => {
                edit.accepted
                    .push((edit.device, edit.question.setting, value));
                self.submit_scoped(id, status, edit.edited, edit.touched, edit.accepted);
            }
            Err(error) => {
                self.rejected_edit = Some(error);
                self.app_scope.edit = Some(edit);
            }
        }
    }

    fn submit_scoped(
        &mut self,
        id: &str,
        status: &Status,
        edited: Profile,
        touched: Vec<(String, Setting)>,
        accepted: Vec<(String, Setting, SettingValue)>,
    ) {
        let selected = &self.app_scope.selected;
        let keys: Vec<_> = touched
            .iter()
            .map(|(id, setting)| (id.as_str(), *setting))
            .collect();
        let values: Vec<_> = accepted
            .iter()
            .map(|(id, setting, value)| EverywhereValue {
                device: id,
                setting: *setting,
                value: value.clone(),
            })
            .collect();
        let base = &mut self.list[self.current];
        let result = if values.is_empty() {
            apps::set_for_settings(base, selected, &edited, &keys)
        } else {
            apps::set_for_with_everywhere(
                base,
                selected,
                &edited,
                &keys,
                &values,
                Some((id, status)),
            )
        };
        match result {
            Ok(()) => {
                self.app_scope.edit = None;
                self.rejected_edit = None;
            }
            Err(EditError::NeedsEverywhere(setting, device, suggestion)) => {
                let suggested = suggestion
                    .or_else(|| apps::restoration_suggestion(setting, status))
                    .or_else(|| apps::everywhere_value(&edited, &device, setting));
                if let Some(suggested) = suggested {
                    self.app_scope.question_id += 1;
                    self.app_scope.edit = Some(BaselineEdit {
                        edited,
                        touched,
                        accepted,
                        device,
                        question: Question {
                            id: self.app_scope.question_id,
                            setting,
                            suggested,
                        },
                    });
                } else {
                    self.rejected_edit = Some(
                        EditError::NeedsEverywhere(setting, device, None).to_string(),
                    );
                }
            }
            Err(error) => self.rejected_edit = Some(error.to_string()),
        }
    }
}
