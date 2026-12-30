use eframe::egui::{self, Id, Ui};
use std::any::Any;

use super::{labelled_control, setting_content, slider_step, switch, ChangedRow, Row, SliderValue};

/// Offers a local undo that restores just this value through the caller's edit path.
#[derive(Default)]
pub struct RowEdit {
    changed: ChangedRow,
    values: Option<Box<dyn Any + Send + Sync>>,
}

impl RowEdit {
    pub fn track<T>(
        &mut self,
        ui: &mut Ui,
        id: Id,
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
        } else if let Some((before, _)) = self
            .values
            .as_ref()
            .and_then(|v| v.downcast_ref::<(T, T)>())
            .filter(|(_, after)| after == &next && self.changed.previous(id, now).is_some())
        {
            if self.changed.show(ui, id, now) {
                return before.clone();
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
        setting_content(ui, row, None, |ui, row| {
            labelled_control(ui, row, |ui| control(ui, &mut next));
            self.track(ui, id, value, next, label)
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
    ui: &mut Ui, name: &str, value: i32, range: std::ops::RangeInclusive<i32>, step: i32,
) -> Option<i32> {
    let id = ui.make_persistent_id(name);
    let draft = ui.data(|data| data.get_temp::<i32>(id));
    let mut edit = SliderValue::from_draft(draft);
    let next = slider_step(ui, name, value, range, &mut edit, step);
    ui.data_mut(|data| match edit.draft() {
        Some(draft) => {
            data.insert_temp(id, draft);
        }
        None => data.remove::<i32>(id),
    });
    next
}

pub fn scope_slot(_: &mut Ui) {}

pub fn page_width(available: f32) -> (f32, f32) {
    let side = if available < 640.0 { 12.0 } else { 24.0 };
    let width = (available - 2.0 * side).clamp(0.0, 1000.0);
    (side, width)
}

pub fn named_combo(id: &str) -> egui::ComboBox<'_> {
    use crate::ui::icons::Icon;
    egui::ComboBox::from_id_salt(id).icon(|ui, rect, visuals, open| {
        let icon = if open {
            Icon::ChevronUp
        } else {
            Icon::ChevronDown
        };
        icon.paint(ui.painter(), rect.center(), visuals.fg_stroke.color);
    })
}
