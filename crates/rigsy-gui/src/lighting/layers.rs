use super::*;
use crate::ui::{
    icons::Icon,
    parts::{
        device_controls::{text_field, wide_setting},
        drop_down, icon_button, switch, Row,
    },
};

pub(super) fn show(ui: &mut Ui, s: &mut LightUi, lighting: &mut Lighting) {
    let names_key = ui.make_persistent_id("layer names");
    let mut names: Vec<String> = ui.data(|data| data.get_temp(names_key)).unwrap_or_default();
    names.resize_with(lighting.layers.len(), String::new);
    let mut add = "Choose";
    let choices = Effect::NAMES.map(|name| (name, name));
    if setting(
        ui,
        "Add layer",
        "Put another effect above the current lights.",
        |ui| drop_down(ui, "Add layer", &mut add, &choices).changed(),
    ) {
        lighting
            .layers
            .push(Layer::new(Effect::preset(add, &[]).expect("known effect")));
        names.push(String::new());
        s.layer = lighting.layers.len() - 1;
        s.picked.clear();
    }
    let n = lighting.layers.len();
    let mut action = None;
    for (i, (layer, name)) in lighting.layers.iter_mut().zip(&mut names).enumerate().rev() {
        ui.push_id(i, |ui| {
            if let Some(to) = layer_row(ui, s, layer, name, i, n) {
                action = Some((i, to));
            }
        });
    }
    if let Some((from, to)) = action {
        if from == to {
            lighting.layers.remove(from);
            names.remove(from);
            s.layer = (s.layer - usize::from(from < s.layer)).min(n.saturating_sub(2));
            s.picked.clear();
        } else {
            lighting.layers.swap(from, to);
            names.swap(from, to);
            s.layer = to;
        }
    }
    ui.data_mut(|data| data.insert_temp(names_key, names));
}

fn layer_row(
    ui: &mut Ui,
    s: &mut LightUi,
    layer: &mut Layer,
    name: &mut String,
    i: usize,
    n: usize,
) -> Option<usize> {
    let title = format!("Layer {}", i + 1);
    let scope = match (&layer.effect, &layer.only) {
        (Effect::Paint { leds }, _) => format!("{} painted lights", leds.len()),
        (_, Some(set)) => format!("{} lights", set.len()),
        _ => "all lights".into(),
    };
    let position = if n == 1 {
        "Only layer."
    } else if i == 0 {
        "Bottom layer."
    } else if i + 1 == n {
        "Top layer."
    } else {
        ""
    };
    let detail = format!("{} on {scope}. {position}", layer.effect.name());
    wide_setting(
        ui,
        Row {
            description: Some(detail.trim()),
            ..Row::new(&title)
        },
        |ui| {
            ui.horizontal_wrapped(|ui| {
                text_field(ui, &format!("{title} name"), name, 116.0);
                switch(ui, &format!("Show {title}"), &mut layer.enabled);
                if s.layer == i {
                    ui.label("Editing");
                } else if button(ui, "Edit").clicked() {
                    s.layer = i;
                    s.picked.clear();
                }
                order(ui, i, n)
            })
            .inner
        },
    )
}

fn order(ui: &mut Ui, i: usize, n: usize) -> Option<usize> {
    let mut action = None;
    for (to, icon, title) in [
        (i + 1, Icon::ChevronUp, "Move layer up"),
        (i.wrapping_sub(1), Icon::ChevronDown, "Move layer down"),
    ] {
        if ui
            .add_enabled_ui(to < n, |ui| icon_button(ui, icon, title).clicked())
            .inner
        {
            action = Some(to);
        }
    }
    if icon_button(ui, Icon::Cross, "Delete layer").clicked() {
        action = Some(i);
    }
    action
}
