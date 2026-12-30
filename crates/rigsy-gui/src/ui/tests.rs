use super::{palette::Palette, parts::ChangedRow};
use eframe::egui;

fn contrast(a: egui::Color32, b: egui::Color32) -> f64 {
    let luminance = |c: egui::Color32| {
        let channel = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn palette_contrast_covers_text_controls_and_focus() {
    for p in [Palette::light(), Palette::dark()] {
        let surfaces = [p.ground, p.nav, p.row, p.row_hover, p.selected];
        let check = |ink, fill, threshold| {
            let ratio = contrast(ink, fill);
            assert!(
                ratio >= threshold,
                "{ink:?} on {fill:?}: {ratio:.2} < {threshold}"
            );
        };
        for fill in surfaces {
            for ink in [p.ink, p.ink_soft, p.warn, p.bad, p.focus] {
                check(ink, fill, 4.5);
            }
            for line in [p.control_line, p.focus] {
                check(line, fill, 3.0);
            }
        }
        check(p.accent, p.selected, 3.0);
        check(p.accent, p.row, 3.0);
        for fill in [p.accent, p.accent_hover, p.accent_press] {
            check(p.on_accent, fill, 4.5);
        }
        for (ink, fill) in [
            (p.warn, p.warn_fill),
            (p.bad, p.bad_fill),
            (p.bad, p.bad_hover),
            (p.bad, p.bad_press),
            (p.ink, p.info_fill),
            (p.ink, p.selection),
            (p.drawing_ink, p.drawing_panel),
            (p.drawing_ink, p.key_fill),
        ] {
            check(ink, fill, 4.5);
        }
        for fill in [p.info_fill, p.warn_fill, p.bad_fill] {
            check(p.focus, fill, 3.0);
            check(p.control_line, fill, 3.0);
        }
        for ink in [p.ink, p.ink_soft] {
            check(ink, p.own_fill, 4.5);
        }
        for edge in [p.accent, p.control_line, p.focus] {
            check(edge, p.own_fill, 3.0);
        }
        for fill in [p.row, p.own_fill] {
            check(p.disabled_ink, fill, 3.0);
            assert!(contrast(p.disabled_ink, fill) < contrast(p.ink, fill));
            assert!(contrast(p.disabled_line, fill) < contrast(p.control_line, fill));
        }
    }
}

#[test]
fn undo_expires_and_the_latest_row_owns_it() {
    let mut page = ChangedRow::default();
    let dpi = egui::Id::unique("dpi");
    let brightness = egui::Id::unique("brightness");
    page.record(dpi, "1200", 10.0);
    assert_eq!(page.previous(dpi, 15.99), Some("1200"));
    assert_eq!(page.previous(dpi, 16.0), None);
    page.record(dpi, "1600", 20.0);
    page.record(brightness, "80", 21.0);
    assert!(!page.take(dpi, 21.0));
    assert!(page.take(brightness, 21.0));
    assert!(!page.take(brightness, 21.0));
}

#[test]
fn slider_commits_once_after_release_and_clamps_typed_values() {
    use super::parts::SliderValue;
    let mut edit = SliderValue::default();
    assert_eq!(edit.update(1200, 1500, true, &(200..=3200)), None);
    assert_eq!(edit.update(1200, 1600, true, &(200..=3200)), None);
    assert_eq!(edit.update(1200, 1600, false, &(200..=3200)), Some(1600));
    assert_eq!(edit.update(1600, 1600, false, &(200..=3200)), None);
    assert_eq!(edit.update(1600, 9999, false, &(200..=3200)), Some(3200));
}

#[test]
fn navigation_mark_moves_for_150_ms_and_respects_reduced_motion() {
    use super::parts::NavMotion;
    let mut motion = NavMotion::default();
    assert_eq!(motion.position(10.0, 1.0, false), 10.0);
    assert_eq!(motion.position(40.0, 2.0, false), 10.0);
    assert!((motion.position(40.0, 2.075, false) - 25.0).abs() < 0.01);
    assert_eq!(motion.position(40.0, 2.15, false), 40.0);
    assert_eq!(motion.position(70.0, 3.0, true), 70.0);
}

#[test]
fn following_the_system_uses_both_installed_styles() {
    use egui::{Context, RawInput, Theme, ThemePreference};
    let ctx = Context::default();
    super::install(&ctx);
    ctx.set_theme(ThemePreference::System);
    for (system_theme, p) in [
        (Theme::Light, Palette::light()),
        (Theme::Dark, Palette::dark()),
    ] {
        ctx.run_ui(
            RawInput {
                system_theme: Some(system_theme),
                ..Default::default()
            },
            |ui| {
                assert_eq!(Palette::of(ui).ground, p.ground);
                assert_eq!(ui.visuals().panel_fill, p.ground);
            },
        )
        .textures_delta
        .clear();
    }
}

#[test]
fn row_heights_follow_the_text_and_keep_controls_centered_and_aligned() {
    use super::parts::{button, setting_row, Row};
    use egui::{pos2, vec2, Context, RawInput, Rect};
    for width in [900.0, 520.0] {
        let ctx = Context::default();
        super::install(&ctx);
        let mut geometry = Vec::new();
        ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 400.0))),
                ..Default::default()
            },
            |ui| {
                let right = ui.max_rect().right();
                for description in [
                    None,
                    Some("How often the mouse sends its position."),
                    Some("The mouse uses this pointer speed in every app that does not have its own value. Connect the mouse by USB to save the current settings to on-board memory and use them on another computer without opening Rigsy."),
                ] {
                    let top = ui.next_widget_position().y;
                    let control = setting_row(
                        ui, Row { description, ..Row::new("Report rate") },
                        |ui| button(ui, "Change"),
                    );
                    let bottom = ui.min_rect().bottom();
                    geometry.push(bottom - top);
                    assert!((control.rect.center().y - (top + bottom) / 2.0).abs() <= 0.5,
                        "{width}: {control:?}, row {top} to {bottom}");
                    assert!((right - control.rect.right() - 14.0).abs() <= 0.5,
                        "{width}: expected 14 px of right padding, got {}", right - control.rect.right());
                }
            },
        )
        .textures_delta
        .clear();
        assert_eq!(geometry[0], 48.0, "{width}: {geometry:?}");
        assert!(
            (62.0..=66.0).contains(&geometry[1]),
            "{width}: {geometry:?}"
        );
        assert!(geometry[2] > geometry[1] + 10.0, "{width}: {geometry:?}");
    }
}

#[test]
fn settings_row_is_named_as_one_accessible_group() {
    use super::parts::{button, setting_row, Row};
    use egui::{Context, RawInput, Role};
    let ctx = Context::default();
    ctx.enable_accesskit();
    let mut output = ctx.run_ui(RawInput::default(), |ui| {
        let save = setting_row(
            ui,
            Row {
                disabled_reason: Some("Connect the mouse by USB."),
                ..Row::new("Save to mouse")
            },
            |ui| button(ui, "Save"),
        );
        assert!(!save.enabled());
    });
    output.textures_delta.clear();
    let tree = output.platform_output.accesskit_update.unwrap();
    let (_, group) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Group && node.label() == Some("Save to mouse"))
        .expect("the row has an accessible group");
    assert_eq!(group.description(), Some("Connect the mouse by USB."));
    assert!(group.is_disabled());
    assert!(!group.children().is_empty());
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
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 400.0))),
                ..Default::default()
            },
            |ui| {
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

#[test]
fn slider_rail_shrinks_and_value_field_lines_up_with_other_controls() {
    use super::parts::{button, setting_row, slider, Row, SliderValue};
    use egui::{pos2, vec2, Context, RawInput, Rect, Shape, Theme};

    for width in [900.0, 520.0] {
        let ctx = Context::default();
        super::install(&ctx);
        ctx.set_theme(Theme::Light);
        let mut right = 0.0;
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 200.0))),
                ..Default::default()
            },
            |ui| {
                setting_row(ui, Row::new("DPI"), |ui| {
                    slider(ui, "DPI", 1600, 200..=3200, &mut SliderValue::default());
                });
                right = setting_row(ui, Row::new("Save to mouse"), |ui| button(ui, "Save"))
                    .rect
                    .right();
            },
        );
        output.textures_delta.clear();
        let p = Palette::light();
        let rects: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                Shape::Rect(rect) => Some(rect),
                _ => None,
            })
            .collect();
        let rail = rects
            .iter()
            .find(|rect| rect.fill == p.control_line && rect.rect.height() == 4.0)
            .unwrap();
        let accent = rects
            .iter()
            .find(|rect| rect.fill == p.accent && rect.rect.height() == 4.0)
            .unwrap();
        assert_eq!(rail.rect.left(), accent.rect.left());
        assert!(accent.rect.right() < rail.rect.right());
        if width == 900.0 {
            assert_eq!(rail.rect.width(), 180.0);
        } else {
            assert!(rail.rect.width() < 180.0);
        }
        let field = rects
            .iter()
            .find(|rect| {
                rect.stroke.color == p.control_line
                    && rect.rect.left() > rail.rect.right()
                    && rect.rect.center().y == rail.rect.center().y
            })
            .unwrap();
        assert!(
            (field.rect.right() - right).abs() <= 0.5,
            "{width}: {:?}, {right}",
            field.rect
        );
    }
}

#[test]
fn scope_arrows_reach_apps_hidden_in_more() {
    use super::parts::scope_bar;
    use egui::{pos2, vec2, Context, Event, Key, Modifiers, PointerButton, RawInput, Rect, Shape};

    let ctx = Context::default();
    super::install(&ctx);
    let apps = [
        "Blender",
        "Microsoft Flight Simulator",
        "Visual Studio Code",
    ]
    .map(String::from);
    let mut selected = 0;
    let mut render = |events| {
        let mut frame = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(340.0, 200.0))),
                events,
                ..Default::default()
            },
            |ui| {
                scope_bar(ui, &apps, &mut selected);
            },
        );
        frame.textures_delta.clear();
        frame
    };
    let frame = render(vec![]);
    let bounds = |label: &str| {
        frame.shapes.iter().find_map(|shape| match &shape.shape {
            Shape::Text(text) if text.galley.job.text == label => {
                Some(Rect::from_min_size(text.pos, text.galley.size()))
            }
            _ => None,
        })
    };
    assert!(bounds("More").is_some());
    assert!(bounds(&apps[2]).is_none());
    let pos = bounds("Everywhere").unwrap().center();
    let pointer = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    render(vec![Event::PointerMoved(pos), pointer(true)]);
    render(vec![pointer(false)]);
    let arrow = |pressed| Event::Key {
        key: Key::ArrowLeft,
        physical_key: Some(Key::ArrowLeft),
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let changed = render(vec![arrow(true)]);
    assert_eq!(selected, 3);
    assert!(changed.shapes.iter().any(|shape| matches!(&shape.shape,
        Shape::Text(text) if text.galley.job.text.contains("Visual Studio Code uses Everywhere"))));
}

#[test]
fn every_gallery_page_fits_at_capture_size_in_both_themes() {
    use egui::{pos2, vec2, Context, RawInput, Rect, ThemePreference};
    for (theme, page) in [ThemePreference::Light, ThemePreference::Dark]
        .into_iter()
        .flat_map(|theme| (1..=super::gallery::PAGE_COUNT).map(move |page| (theme, page)))
    {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let mut gallery = super::gallery::Gallery::new(&ctx, theme, page);
        let mut frame = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1180.0, 800.0))),
                ..Default::default()
            },
            |ui| {
                let (content, visible) = gallery.show(ui);
                assert!(
                    content <= visible,
                    "{theme:?} page {page}: {content} > {visible}"
                );
            },
        );
        frame.textures_delta.clear();
        assert!(!frame.shapes.is_empty());
        let accesskit = frame.platform_output.accesskit_update.unwrap();
        assert!(accesskit
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some("Navigation")));
    }
}
