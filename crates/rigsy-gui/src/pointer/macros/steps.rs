use super::*;
use crate::ui::parts::{
    device_controls::{disclosure, number},
    setting_row, switch, Row,
};
use rigsy_core::protocol::dart::MAX_DELAY_MS;

pub(super) fn show(ui: &mut Ui, m: &mut Macro, follow: bool) {
    if m.steps.is_empty() {
        return;
    }
    let count = m.steps.len();
    let mut action = None;
    egui::ScrollArea::vertical()
        .max_height(320.0)
        .id_salt("steps")
        .stick_to_bottom(follow)
        .show(ui, |ui| {
            for (i, step) in m.steps.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    let kind = match step {
                        Step::Keys { .. } => "Keys",
                        Step::Click { .. } => "Click",
                        Step::Scroll { .. } => "Scroll",
                    };
                    disclosure(ui, &format!("{}. {kind}", i + 1), |ui| {
                        controls(ui, step);
                        if let Some(next) = order(ui, i, count) {
                            action = Some((i, next));
                        }
                        if setting(
                            ui,
                            "Delete step",
                            "Remove this step from the macro.",
                            |ui| icon_button(ui, Icon::Cross, "Delete step").clicked(),
                        ) {
                            action = Some((i, i));
                        }
                    });
                });
            }
        });
    if let Some((from, to)) = action {
        if from == to {
            m.steps.remove(from);
        } else {
            m.steps.swap(from, to);
        }
    }
}

fn controls(ui: &mut Ui, step: &mut Step) {
    match step {
        Step::Keys {
            modifiers,
            keys: held,
            hold_ms,
            wait_ms,
        } => {
            key_controls(ui, modifiers, held);
            millis(ui, hold_ms, "Hold", "Set how long to hold the keys.");
            millis(ui, wait_ms, "Wait", "Pause before the next step.");
        }
        Step::Click {
            button,
            hold_ms,
            wait_ms,
        } => {
            setting(ui, "Mouse click", "Choose which button to click.", |ui| {
                drop_down(
                    ui,
                    "Mouse click",
                    button,
                    &Click::ALL.map(|click| (click, click.label())),
                );
            });
            millis(ui, hold_ms, "Hold", "Set how long to hold the button.");
            millis(ui, wait_ms, "Wait", "Pause before the next step.");
        }
        Step::Scroll { notches, wait_ms } => scroll(ui, notches, wait_ms),
    }
}

fn scroll(ui: &mut Ui, notches: &mut i8, wait_ms: &mut u32) {
    let mut up = *notches > 0;
    setting(
        ui,
        "Scroll direction",
        "Choose which way the wheel moves.",
        |ui| {
            drop_down(
                ui,
                "Scroll direction",
                &mut up,
                &[(true, "Up"), (false, "Down")],
            );
        },
    );
    let count = f32::from(notches.unsigned_abs().max(1));
    let count = setting(ui, "Scroll amount", "Set how far the wheel moves.", |ui| {
        number(ui, "Scroll amount", count, 1.0..=20.0, 1.0, " notches")
    })
    .unwrap_or(count) as i8;
    *notches = if up { count } else { -count };
    millis(ui, wait_ms, "Wait", "Pause before the next step.");
}

fn key_controls(ui: &mut Ui, modifiers: &mut u8, held: &mut Vec<u8>) {
    for (name, bit) in keys::MODIFIERS {
        let mut on = *modifiers & bit != 0;
        if setting(
            ui,
            name,
            "Hold this modifier while sending the keys.",
            |ui| switch(ui, name, &mut on).changed(),
        ) {
            *modifiers ^= bit;
        }
    }
    if held.is_empty() {
        held.push(0x04);
    }
    for (i, key) in held.iter_mut().enumerate() {
        let name = format!("Key {}", i + 1);
        setting(ui, &name, "Choose a key to press.", |ui| {
            super::super::buttons::key_choice(ui, &name, key)
        });
    }
}

fn millis(ui: &mut Ui, value: &mut u32, label: &str, description: &str) {
    if let Some(next) = setting(ui, label, description, |ui| {
        number(
            ui,
            label,
            *value as f32,
            0.0..=MAX_DELAY_MS as f32,
            1.0,
            " ms",
        )
    }) {
        *value = next as u32;
    }
}

fn order(ui: &mut Ui, i: usize, count: usize) -> Option<usize> {
    let mut next = None;
    for (to, title, description, reason, icon) in [
        (
            i.wrapping_sub(1),
            "Move earlier",
            "Play this step earlier.",
            "Already first.",
            Icon::ChevronUp,
        ),
        (
            i + 1,
            "Move later",
            "Play this step later.",
            "Already last.",
            Icon::ChevronDown,
        ),
    ] {
        if setting_row(
            ui,
            Row {
                description: Some(description),
                disabled_reason: (to >= count).then_some(reason),
                ..Row::new(title)
            },
            |ui| icon_button(ui, icon, title).clicked(),
        ) {
            next = Some(to);
        }
    }
    next
}
