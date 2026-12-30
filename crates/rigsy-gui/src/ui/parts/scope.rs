use eframe::egui;
use egui::{FocusDirection, Key, Label, Modifiers, RichText, Ui};

use super::{button_width, chip, describe};
use crate::ui::typography as ty;

pub struct ScopeResult {
    pub add_app: bool,
}

/// Selection zero is Everywhere. App selections use their position plus one.
pub fn scope_bar(ui: &mut Ui, apps: &[String], selected: &mut usize) -> ScopeResult {
    const MORE: &str = "More";
    *selected = (*selected).min(apps.len());
    let stack_label = ui.available_width() < 320.0;
    if stack_label {
        ui.label(ty::strong("Settings for", ty::BODY));
    }
    let result = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if !stack_label {
                ui.label(ty::strong("Settings for", ty::BODY));
            }
            let gap = ui.spacing().item_spacing.x;
            let budget = ui.available_width()
                - button_width(ui, "Everywhere", true)
                - gap
                - button_width(ui, "Add app", true);
            let widths = apps.iter().map(|app| gap + button_width(ui, app, true));
            let visible = if widths.clone().sum::<f32>() <= budget {
                apps.len()
            } else {
                let mut remaining = budget - button_width(ui, MORE, true) - gap;
                widths
                    .take_while(|width| {
                        remaining -= width;
                        remaining >= 0.0
                    })
                    .count()
            };
            let mut chips = Vec::with_capacity(visible + 1);
            for (index, label) in std::iter::once("Everywhere")
                .chain(apps[..visible].iter().map(String::as_str))
                .enumerate()
            {
                let response = ui
                    .push_id(index, |ui| chip(ui, label, *selected == index))
                    .inner;
                if response.clicked() {
                    *selected = index;
                    response.request_focus();
                }
                chips.push(response);
            }
            let more = (visible < apps.len()).then(|| {
                let more = chip(ui, MORE, *selected > visible);
                describe(&more, egui::Role::Button, "More");
                let popup = egui::Popup::menu(&more);
                let open = popup.is_open();
                ui.ctx().accesskit_node_builder(more.id, |node| {
                    node.set_has_popup(egui::accesskit::HasPopup::Menu);
                    node.set_expanded(open);
                    if *selected > visible {
                        node.set_value(&apps[*selected - 1]);
                    }
                });
                popup.show(|ui| {
                    for (offset, app) in apps[visible..].iter().enumerate() {
                        let index = visible + offset + 1;
                        if ui.selectable_label(*selected == index, app).clicked() {
                            *selected = index;
                            ui.close();
                            more.request_focus();
                        }
                    }
                });
                more
            });
            let add = chip(ui, "Add app", false);
            describe(&add, egui::Role::Button, "Add app");
            if chips.iter().chain(more.iter()).any(|chip| chip.has_focus()) {
                let steps = ui.input_mut(|input| {
                    input.count_and_consume_key(Modifiers::NONE, Key::ArrowRight) as isize
                        - input.count_and_consume_key(Modifiers::NONE, Key::ArrowLeft) as isize
                });
                if steps != 0 {
                    *selected =
                        (*selected as isize + steps).rem_euclid(apps.len() as isize + 1) as usize;
                    if let Some(next) = chips.get(*selected).or(more.as_ref()) {
                        next.request_focus();
                    }
                    ui.memory_mut(|mem| mem.move_focus(FocusDirection::None));
                    ui.ctx().request_repaint();
                }
            }
            ScopeResult {
                add_app: add.clicked(),
            }
        })
        .inner;
    let explanation = if *selected == 0 {
        "These settings apply to every app unless an app has its own value.".into()
    } else {
        format!(
            "{} uses Everywhere settings unless you set its own value.",
            apps[*selected - 1]
        )
    };
    ui.add(Label::new(RichText::new(&explanation).size(ty::SECONDARY).weak()).truncate())
        .on_hover_text(explanation);
    result
}
