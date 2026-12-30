use super::{icons::Icon, palette::Palette, parts::*};
use eframe::egui::{self, Context, RawInput, Shape, Theme};

#[test]
fn page_edges_match_header_with_and_without_scrollbars() {
    use crate::window::{header_controls, RAIL_WIDTH};
    use egui::{pos2, vec2, Rect};

    for width in [900.0, 1180.0, 1600.0] {
        let ctx = Context::default();
        super::install(&ctx);
        ctx.set_theme(Theme::Light);
        let mut previous = None;
        for height in [32.0, 1200.0] {
            let mut edge = Rect::NOTHING;
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 800.0))),
                    ..Default::default()
                },
                |ui| {
                    egui::Panel::left("test rail")
                        .exact_size(RAIL_WIDTH)
                        .show(ui, |_| {});
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ui, |ui| {
                            page_scroll(ui, "page edge test", |ui| {
                                edge = ui.max_rect();
                                page_header(
                                    ui,
                                    "Pulsefire Dart (wireless)",
                                    crate::window::HEADER_ACTIONS_WIDTH,
                                    |ui| {
                                        header_controls(ui, &[(0, "Default")], &mut 0, true, true);
                                    },
                                );
                                setting_row(ui, Row::new("Light effect"), |ui| button(ui, "Wave"));
                                ui.add_space(height);
                            });
                        });
                },
            );
            output.textures_delta.clear();
            let p = Palette::light();
            let mut right = 0.0_f32;
            let mut row = None;
            for shape in &output.shapes {
                if let Shape::Rect(r) = &shape.shape {
                    if r.stroke.color == p.control_line && r.rect.width() == 34.0 {
                        right = right.max(r.rect.right());
                    }
                    if r.fill == p.row && r.stroke.color == p.line {
                        row = Some(r.rect);
                    }
                }
            }
            let row = row.expect("setting row");
            assert_eq!(
                (row.left(), row.right()),
                (edge.left(), edge.right()),
                "{width}"
            );
            assert_eq!(right, row.right(), "{width}");
            if let Some((left, right)) = previous {
                assert_eq!((row.left(), row.right()), (left, right), "{width}");
            }
            previous = Some((row.left(), row.right()));
        }
    }
}

#[test]
fn device_drawings_leave_room_for_three_rows_at_1180_by_800() {
    use crate::device_page::{drawing_frame, drawing_height};
    use egui::{pos2, vec2, Rect};
    use rigsy_core::layout::LayoutId;

    let ctx = Context::default();
    super::install(&ctx);
    for id in [
        LayoutId::Origins,
        LayoutId::Origins60,
        LayoutId::MouseLogoWheel,
        LayoutId::Headset,
        LayoutId::Microphone,
    ] {
        ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(280.0, 32.0), vec2(900.0, 768.0))),
                ..Default::default()
            },
            |ui| {
                page_scroll(ui, "drawing height test", |ui| {
                    page_header(ui, "Device", 0.0, |_| {});
                    ui.weak("Connected");
                    let panel = drawing_frame(Palette::of(ui)).show(ui, |ui| {
                        let width = ui.available_width();
                        let height = drawing_height(id.get(), width);
                        let (area, _) =
                            ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
                        let body = crate::stage::body_size(id.get(), area);
                        assert!((body.y - height).abs() < 0.1, "{id:?}");
                    });
                    if !matches!(id, LayoutId::Origins | LayoutId::Origins60) {
                        assert!(panel.response.rect.height() <= 200.0, "{id:?}");
                    }
                    tab_list(ui, "Sections", &mut 0, &[(0, "Lighting"), (1, "Audio")]);
                    section_heading(ui, "Lighting");
                    for name in ["Effect", "Colours", "Brightness"] {
                        setting_row(ui, Row::new(name), |ui| button(ui, "Adjust"));
                    }
                    assert!(ui.min_rect().bottom() <= 800.0, "{id:?}");
                });
            },
        )
        .drop_without_applying_deltas();
    }
}

#[test]
fn profile_actions_line_up_and_apps_stay_with_their_profile() {
    use egui::{pos2, vec2, Rect};

    let ctx = Context::default();
    super::install(&ctx);
    let mut state = crate::profiles::ProfilesUi::default();
    let store = rigsy_core::profile::Store::open(std::path::PathBuf::from("profiles"));
    let mut profiles = [
        rigsy_core::profile::Profile::new("Evening games"),
        rigsy_core::profile::Profile::new("Work"),
    ];
    let mut output = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(590.0, 480.0))),
            ..Default::default()
        },
        |ui| {
            crate::profiles::show(ui, &mut state, &mut profiles, 0, &[], &store);
        },
    );
    output.textures_delta.clear();
    let text = |label| {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            Shape::Text(text) if text.galley.job.text == label => {
                Some(Rect::from_min_size(text.pos, text.galley.size()))
            }
            _ => None,
        })
    };
    let title = text("Evening games").unwrap();
    let status = text("In use").unwrap();
    let use_button = text("Use").unwrap();
    let rename = text("Rename").unwrap();
    let more = text("More").unwrap();
    let apps = text("Apps for Evening games (0)").unwrap();
    let work = text("Work").unwrap();
    assert!(status.left() - title.right() < 16.0);
    assert!(status.right() < use_button.left());
    assert!(use_button.right() < rename.left() && rename.right() < more.left());
    assert!((title.center().y - more.center().y).abs() < 3.0);
    assert!(apps.left() > title.left() && apps.top() > title.bottom());
    assert!(work.top() > apps.bottom());
    assert!(text("Duplicate").is_none() && text("Export").is_none() && text("Delete").is_none());
}

#[test]
fn mouse_assignments_and_their_extra_choice_share_one_row() {
    use egui::{pos2, vec2, Rect};
    use rigsy_core::protocol::dart::{Binding, Button, Buttons, Click};
    let ctx = Context::default();
    super::install(&ctx);
    let mut buttons = Buttons::default();
    *buttons.get_mut(Button::Right) = Binding::Key(0x3a);
    *buttons.get_mut(Button::Middle) = Binding::Click(Click::Right);
    let mut device = rigsy_core::profile::DeviceConfig {
        buttons: Some(buttons),
        ..Default::default()
    };
    let mut output = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(590.0, 480.0))),
            ..Default::default()
        },
        |ui| {
            crate::pointer::buttons(ui, &mut device, &[]);
        },
    );
    output.textures_delta.clear();
    let position = |label| {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            Shape::Text(text) if text.galley.job.text == label => Some(text.pos),
            _ => None,
        })
    };
    let row = position(Button::Right.label()).unwrap();
    let assignment = position("Keyboard key").unwrap();
    let extra = position("F1").unwrap();
    assert!(row.x < extra.x && extra.x < assignment.x);
    assert!((row.y - extra.y).abs() < 3.0);
    assert!((row.y - assignment.y).abs() < 3.0);
    assert!(position("Assignment details").is_none());
}

#[test]
fn menu_picker_keeps_theme_copy_visible_and_commits_the_selected_value() {
    use egui::{pos2, vec2, Event, Modifiers, PointerButton, Rect};
    use rigsy_core::profile::Theme as Preference;

    let ctx = Context::default();
    super::install(&ctx);
    let mut picked = Preference::Follow;
    let mut changes = Vec::new();
    let mut frame = |events| {
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(590.0, 480.0))),
                events,
                ..Default::default()
            },
            |ui| {
                let response = drop_down(ui, "Theme", &mut picked, &crate::settings_page::THEMES);
                if response.changed() {
                    changes.push(picked);
                }
            },
        );
        output.textures_delta.clear();
        output
    };
    let text_bounds = |frame: &egui::FullOutput, label: &str| {
        frame.shapes.iter().find_map(|shape| match &shape.shape {
            Shape::Text(text) if text.galley.job.text == label => {
                assert!(!text.galley.elided, "{label}");
                Some(Rect::from_min_size(text.pos, text.galley.size()))
            }
            _ => None,
        })
    };
    let click = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let initial = frame(vec![]);
    let trigger = text_bounds(&initial, "Same as Windows").unwrap().center();
    frame(vec![Event::PointerMoved(trigger), click(trigger, true)]);
    frame(vec![click(trigger, false)]);
    let options = frame(vec![]);
    let dark = text_bounds(&options, "Dark").unwrap().center();
    frame(vec![Event::PointerMoved(dark), click(dark, true)]);
    frame(vec![click(dark, false)]);
    let after = frame(vec![]);
    assert!(text_bounds(&after, "Same as Windows").is_none());
    assert_eq!(changes, [Preference::Dark]);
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
            page_header(ui, "Profiles", 34.0, |ui| {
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
        assert!(output
            .shapes
            .iter()
            .any(|shape| matches!(shape.shape, Shape::Text(_))));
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
                        controls.add(Row::new("DPI"), |ui| button(ui, "2400"));
                        controls.add(Row::new("Brightness"), |ui| button(ui, "80%"));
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
