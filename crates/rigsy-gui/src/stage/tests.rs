use super::*;
use egui::{Event, Key, Modifiers};
use rigsy_core::layout::LayoutId;

#[test]
fn every_device_legend_exists_in_the_loaded_fonts() {
    let ctx = egui::Context::default();
    crate::ui::install(&ctx);
    use LayoutId::*;
    for layout in [
        PlainMouse,
        Origins,
        Elite2,
        OriginsCore,
        Origins60,
        Origins65,
        MouseLogo,
        MouseWheel,
        MouseLogoWheel,
        MouseSurge,
        MatTwoZone,
        MatTwenty,
        Microphone,
        Headset,
        AudioMicrophone,
    ] {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 450.0))),
                ..Default::default()
            },
            |ui| {
                let (area, _) = ui.allocate_exact_size(vec2(940.0, 400.0), Sense::hover());
                Stage {
                    layout: layout.get(),
                    frame: &[],
                    picked: &BTreeSet::new(),
                    pickable: false,
                    painting: false,
                    button: None,
                }
                .show(ui, area, None);
            },
        );
        output.textures_delta.clear();
        assert_glyphs(&ctx, &output);
    }
}

pub(crate) fn assert_glyphs(ctx: &egui::Context, output: &egui::FullOutput) {
    fn check(fonts: &mut egui::epaint::text::FontsView<'_>, shape: &egui::Shape) {
        match shape {
            egui::Shape::Text(text) => {
                let job = &text.galley.job;
                for section in &job.sections {
                    let font = &section.format.font_id;
                    for c in job.text[section.byte_range.start.0..section.byte_range.end.0]
                        .chars()
                        .filter(|c| !c.is_control())
                    {
                        assert!(
                            fonts.has_glyph(font, c),
                            "missing glyph {c:?} in {:?}",
                            job.text
                        );
                    }
                }
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| check(fonts, shape)),
            _ => {}
        }
    }
    ctx.fonts_mut(|fonts| {
        for clipped in &output.shapes {
            check(fonts, &clipped.shape);
        }
    });
}

#[test]
fn keyboard_moves_between_lights_and_selects_the_focused_light() {
    let ctx = egui::Context::default();
    crate::ui::install(&ctx);
    let layout = LayoutId::Origins.get();
    let draw = |key: Option<Key>| {
        let events = key
            .into_iter()
            .flat_map(|key| {
                [true, false].map(|pressed| Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
            })
            .collect();
        let mut result = None;
        ctx.run_ui(
            egui::RawInput {
                events,
                focused: true,
                ..Default::default()
            },
            |ui| {
                let (area, _) = ui.allocate_exact_size(vec2(530.0, 270.0), Sense::hover());
                result = Stage {
                    layout,
                    frame: &[],
                    picked: &BTreeSet::new(),
                    pickable: true,
                    painting: false,
                    button: None,
                }
                .show(ui, area, None);
            },
        )
        .drop_without_applying_deltas();
        result
    };
    draw(None);
    draw(Some(Key::Tab));
    draw(Some(Key::ArrowRight));
    let Some(Touch::Hit(lights)) = draw(Some(Key::Space)) else {
        panic!("Space should activate the focused light");
    };
    assert_eq!(lights, [layout.leds[1].name.as_str()]);
}
