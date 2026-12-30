use eframe::egui::Ui;
use rigsy_core::apps::Scope;

use super::tab_button;

pub fn scope_bar(
    ui: &mut Ui,
    selected: &Scope,
    choices: &[(Scope, String)],
    menus: impl FnOnce(&mut Ui),
) -> Option<Scope> {
    ui.horizontal_wrapped(|ui| {
        ui.weak("Settings for");
        let mut picked = None;
        for (scope, label) in choices {
            let is_selected = scope == selected;
            let response = tab_button(ui, label, is_selected);
            response.widget_info(|| {
                eframe::egui::WidgetInfo::selected(
                    eframe::egui::Role::Tab,
                    true,
                    is_selected,
                    label,
                )
            });
            super::focus(ui, &response);
            if response.clicked() {
                picked = Some(scope.clone());
            }
        }
        menus(ui);
        picked
    })
    .inner
}
