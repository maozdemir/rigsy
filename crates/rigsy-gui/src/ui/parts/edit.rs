use eframe::egui::{self, Id, Ui};
use rigsy_core::apps::{Setting, SettingValue};
use std::any::Any;

use super::{labelled_control, setting_content, slider_step, switch, ChangedRow, Row, SliderValue};

/// Offers a local undo that restores just this value through the caller's edit path.
#[derive(Default)]
pub struct RowEdit {
    changed: ChangedRow,
    values: Option<Box<dyn Any + Send + Sync>>,
    overrides: Option<Vec<(Setting, SettingValue)>>,
}

impl RowEdit {
    pub fn track<T>(
        &mut self,
        ui: &mut Ui,
        id: Id,
        setting: Option<Setting>,
        old: T,
        next: T,
        label: impl FnOnce(&T) -> String,
    ) -> T
    where
        T: Clone + PartialEq + Send + Sync + 'static,
    {
        let now = ui.input(|i| i.time);
        if old != next {
            self.changed.record(id, label(&old), now);
            self.values = Some(Box::new((old, next.clone())));
            self.overrides = setting.and_then(|_| super::scoped_overrides(ui));
        } else if let Some((before, _)) = self
            .values
            .as_ref()
            .and_then(|v| v.downcast_ref::<(T, T)>())
            .filter(|(_, after)| after == &next && self.changed.previous(id, now).is_some())
        {
            if self.changed.show(ui, id, now) {
                let before = before.clone();
                self.values = None;
                if let Some(previous) = self.overrides.take() {
                    super::undo_scoped(ui, previous);
                }
                return before;
            }
        }
        next
    }

    pub fn setting<T>(
        &mut self,
        ui: &mut Ui,
        row: Row<'_>,
        value: T,
        control: impl FnOnce(&mut Ui, &mut T),
        label: impl FnOnce(&T) -> String,
    ) -> T
    where
        T: Clone + PartialEq + Send + Sync + 'static,
    {
        let id = ui.make_persistent_id(row.title);
        let mut next = value.clone();
        setting_content(ui, row, |ui, row| {
            labelled_control(ui, row, |ui| control(ui, &mut next));
            self.track(ui, id, row.setting, value, next, label)
        })
    }
}

pub fn on_off(value: &bool) -> String {
    if *value { "On" } else { "Off" }.into()
}

pub fn switch_value(ui: &mut Ui, name: &str, value: &mut bool) {
    switch(ui, name, value);
}

pub fn slider_value(
    ui: &mut Ui,
    name: &str,
    value: i32,
    range: std::ops::RangeInclusive<i32>,
) -> Option<i32> {
    stepped_slider_value(ui, name, value, range, 1)
}

pub fn stepped_slider_value(
    ui: &mut Ui,
    name: &str,
    value: i32,
    range: std::ops::RangeInclusive<i32>,
    step: i32,
) -> Option<i32> {
    let id = ui.make_persistent_id(name);
    let frame = ui.ctx().cumulative_frame_nr();
    let draft = ui.data(|data| data.get_temp::<(u64, i32, i32)>(id))
        .filter(|(last, saved, _)| frame <= last + 1 && *saved == value)
        .map(|(_, _, draft)| draft);
    let mut edit = SliderValue::from_draft(draft);
    let next = slider_step(ui, name, value, range, &mut edit, step);
    ui.data_mut(|data| match edit.draft() {
        Some(draft) => {
            data.insert_temp(id, (frame, value, draft));
        }
        None => data.remove::<(u64, i32, i32)>(id),
    });
    next
}

pub fn page_scroll(ui: &mut Ui, id: impl egui::AsIdSalt, body: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        ui.spacing_mut().scroll.floating = true;
        egui::ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink(false)
            .show(ui, |ui| {
                let available = ui.available_width();
                let side = if available < 640.0 { 16.0 } else { 24.0 };
                let width = (available - 2.0 * side).clamp(0.0, 1000.0);
                let inner = ui
                    .max_rect()
                    .shrink2(egui::vec2((available - width) / 2.0, 0.0));
                let mut page = ui.new_child(egui::UiBuilder::new().max_rect(inner));
                page.set_width(width);
                // Keep nested scrolling lists on the normal solid scroll style.
                page.spacing_mut().scroll.floating = false;
                page.add_space(12.0);
                body(&mut page);
                page.add_space(16.0);
                ui.advance_cursor_after_rect(page.min_rect());
            });
    });
}
