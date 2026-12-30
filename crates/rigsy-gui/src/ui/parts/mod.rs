use eframe::egui;
use egui::{Color32, Response, Stroke, StrokeKind, Ui};

mod controls;
mod feedback;
mod navigation;
mod rows;

pub use controls::*;
pub use feedback::*;
pub use navigation::*;
pub use rows::*;

use super::palette::Palette;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Rest,
    Hover,
    Pressed,
    Focused,
    Disabled,
}

const PREVIEW: &str = "gallery-widget-state";

pub fn preview<R>(ui: &mut Ui, state: State, contents: impl FnOnce(&mut Ui) -> R) -> R {
    let key = egui::Id::unique(PREVIEW);
    ui.ctx().data_mut(|data| data.insert_temp(key, state));
    let response = ui.add_enabled_ui(state != State::Disabled, |ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        let fill = match state {
            State::Hover => widgets.hovered,
            State::Pressed => widgets.active,
            _ => widgets.inactive,
        };
        widgets.inactive = fill;
        widgets.noninteractive = fill;
        contents(ui)
    });
    ui.ctx().data_mut(|data| data.remove::<State>(key));
    response.inner
}

fn state(response: &Response) -> State {
    if !response.enabled() {
        State::Disabled
    } else if let Some(state) = response
        .ctx
        .data(|data| data.get_temp(egui::Id::unique(PREVIEW)))
    {
        state
    } else if response.is_pointer_button_down_on() {
        State::Pressed
    } else if response.hovered() {
        State::Hover
    } else {
        State::Rest
    }
}

fn focus(ui: &Ui, response: &Response) {
    if response.enabled() && (response.has_focus() || state(response) == State::Focused) {
        ui.painter().rect_stroke(
            response.rect.expand(2.0),
            6,
            Stroke::new(2.0, Palette::of(ui).focus),
            StrokeKind::Outside,
        );
    }
}

fn surface(p: Palette, state: State) -> Color32 {
    match state {
        State::Pressed => p.selected,
        State::Hover => p.row_hover,
        _ => p.row,
    }
}

fn describe(response: &Response, role: egui::Role, name: &str) {
    response.widget_info(|| egui::WidgetInfo::labeled(role, response.enabled(), name));
}
