use super::{icons::Icon, palette::Palette, parts::*};
use eframe::egui::{self, Context, RawInput, Shape, Theme};

#[test]
fn page_width_leaves_the_requested_margins() {
    assert_eq!(page_width(639.0), (12.0, 615.0));
    assert_eq!(page_width(640.0), (24.0, 592.0));
    assert_eq!(page_width(1160.0), (24.0, 1000.0));
}

#[test]
fn drawn_page_text_has_glyphs_in_both_themes() {
    for theme in [Theme::Light, Theme::Dark] {
        let ctx = Context::default();
        super::install(&ctx);
        ctx.set_theme(theme);
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            let mut profile = rigsy_core::profile::Profile::new("Evening games");
            profile.apps.push("game.exe".into());
            let store = rigsy_core::profile::Store::open(std::path::PathBuf::from("profiles"));
            nav_entry(ui, true, "Home", Icon::Home, "", false);
            nav_entry(
                ui,
                false,
                "Pulsefire Dart",
                Icon::Mouse,
                "14%, charging",
                true,
            );
            page_header(ui, "Profiles", |ui| {
                icon_button(ui, Icon::Undo, "Undo");
            });
            crate::profiles::show(ui, &mut Default::default(), &mut [profile], 0, &[], &store);
            info_note(ui, Severity::Warning, "Not tested on real hardware");
            let mut row = ChangedRow::default();
            let id = egui::Id::unique("DPI");
            row.record(id, "1600 DPI", 0.0);
            row.show(ui, id, 1.0);
        });
        output.textures_delta.clear();
        assert!(output.shapes.iter().any(|shape| matches!(shape.shape, Shape::Text(_))));
        ctx.fonts_mut(|fonts| {
            for shape in &output.shapes {
                if let Shape::Text(text) = &shape.shape {
                    for section in &text.galley.job.sections {
                        let bytes = section.byte_range.start.0..section.byte_range.end.0;
                        let value = &text.galley.job.text[bytes];
                        for ch in value.chars().filter(|ch| !ch.is_control()) {
                            assert!(
                                fonts.has_glyph(&section.format.font_id, ch),
                                "Missing {ch:?} in {value:?}"
                            );
                        }
                    }
                }
            }
        });
    }
}

#[test]
fn device_grid_uses_one_border_per_panel_and_equalizes_wide_rows() {
    use super::{
        icons::Icon,
        parts::{button, device_grid, DevicePanel, DeviceStatus, Row},
    };
    use egui::{pos2, vec2, Context, RawInput, Rect, Shape, Theme};

    for (width, columns) in [(900.0, 2), (760.0, 2), (759.0, 1), (520.0, 1)] {
        let ctx = Context::default();
        super::install(&ctx);
        ctx.set_theme(Theme::Light);
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1180.0, 400.0))),
                ..Default::default()
            },
            |ui| {
                ui.set_max_width(width);
                let panels = [
                    DevicePanel {
                        name: "Pulsefire Dart Wireless",
                        icon: Icon::Mouse,
                        status: DeviceStatus::Usb,
                    },
                    DevicePanel {
                        name: "QuadCast S",
                        icon: Icon::Microphone,
                        status: DeviceStatus::Usb,
                    },
                ];
                device_grid(ui, &panels, |index, controls| {
                    if index == 0 {
                        controls.own_value(Row::new("DPI"), "1600", |ui| button(ui, "2400"));
                    } else {
                        controls.add(Row::new("Hear own voice"), |ui| button(ui, "Off"));
                    }
                });
            },
        );
        output.textures_delta.clear();
        let p = Palette::light();
        let frames: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                Shape::Rect(rect) if rect.fill == p.row && rect.stroke.color == p.line => {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();
        assert_eq!(frames.len(), 2, "{width}: {frames:?}");
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            Shape::Rect(rect) if rect.fill == p.own_fill && rect.stroke.width == 0.0)));
        if columns == 2 {
            assert_eq!(frames[0].top(), frames[1].top());
            assert_eq!(frames[0].height(), frames[1].height());
            assert!(frames[0].right() < frames[1].left());
        } else {
            assert_eq!(frames[0].left(), frames[1].left());
            assert!(frames[0].bottom() < frames[1].top());
        }
    }
}
