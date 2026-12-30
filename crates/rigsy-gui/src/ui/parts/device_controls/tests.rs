use super::*;
use egui::{pos2, vec2, Context, Event, Modifiers, PointerButton, RawInput, Rect, Shape};

fn pointer(pos: egui::Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn slider_keeps_pointer_moves_in_a_draft_until_release() {
    let ctx = Context::default();
    crate::ui::install(&ctx);
    let mut saved = 50.0;
    let mut commits = Vec::new();
    let mut frame = |events| {
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(540.0, 120.0))),
                events,
                ..Default::default()
            },
            |ui| {
                if let Some(value) = number(ui, "Brightness", saved, 0.0..=100.0, 1.0, "%") {
                    saved = value;
                    commits.push(value);
                }
            },
        );
        output.textures_delta.clear();
        (output, commits.clone())
    };
    let (initial, _) = frame(vec![]);
    let rail = initial
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            Shape::Rect(rect) if rect.rect.width() == 180.0 && rect.rect.height() == 4.0 => {
                Some(rect.rect)
            }
            _ => None,
        })
        .expect("brightness rail");
    let start = rail.center();
    let end = pos2(rail.right() - 24.0, start.y);
    assert!(
        frame(vec![Event::PointerMoved(start), pointer(start, true)])
            .1
            .is_empty()
    );
    assert!(frame(vec![Event::PointerMoved(end)]).1.is_empty());
    let (_, values) = frame(vec![pointer(end, false)]);
    assert_eq!(values.len(), 1);
    assert!(values[0] > 50.0);
    assert_eq!(frame(vec![]).1, values);
}

#[test]
fn visible_device_section_text_uses_loaded_glyphs() {
    use rigsy_core::{
        effects::{Effect, Lighting},
        manager::{Manager, Source},
        profile::{DeviceConfig, HeadsetPrefs, Pointer},
    };
    let manager = Manager::start(Source::Demo);
    manager.settle();
    let devices = manager.devices();
    let ctx = Context::default();
    crate::ui::install(&ctx);

    for device in &devices {
        let mut config = DeviceConfig {
            lighting: Some(Lighting::single(Effect::preset("wave", &[]).unwrap())),
            pointer: Some(Pointer::default()),
            headset: Some(HeadsetPrefs {
                equalizer: Some([0.0; 10]),
                ..Default::default()
            }),
            ..Default::default()
        };
        let status = device.status();
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(550.0, 2800.0))),
                ..Default::default()
            },
            |ui| draw_sections(ui, device, &status, &mut config),
        );
        output.textures_delta.clear();
        crate::stage::tests::assert_glyphs(&ctx, &output);
    }
}

fn draw_sections(
    ui: &mut Ui,
    device: &rigsy_core::manager::Device,
    status: &rigsy_core::manager::Status,
    config: &mut rigsy_core::profile::DeviceConfig,
) {
    ui.push_id("lighting", |ui| {
        crate::lighting::show(ui, &mut Default::default(), config, device.model.layout());
    });
    ui.push_id("sensitivity", |ui| {
        crate::pointer::sensitivity(ui, config, status, true);
    });
    ui.push_id("buttons", |ui| {
        crate::pointer::buttons(ui, config, &[]);
    });
    ui.push_id("audio", |ui| crate::audio::show(ui, config, device, status));
    ui.push_id("equaliser", |ui| {
        crate::audio::equaliser(ui, config, device)
    });
    ui.push_id("live pointer", |ui| {
        crate::live_pointer::show(ui, config, device, status, "Everywhere");
    });
}
