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
fn rows_put_controls_under_the_text_at_narrow_widths() {
    use super::parts::{button, setting_row, Row};
    use egui::{pos2, vec2, Context, RawInput, Rect};
    let control_top = |width| {
        let ctx = Context::default();
        super::install(&ctx);
        let mut geometry = (0.0, 0.0);
        ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 400.0))),
                ..Default::default()
            },
            |ui| {
                let width = ui.available_width();
                let start = ui.next_widget_position().y;
                let control = setting_row(
                    ui,
                    Row {
                        description: Some("Set how often the mouse sends its position."),
                        ..Row::new("Report rate")
                    },
                    |ui| button(ui, "Change"),
                );
                geometry = (width, control.rect.top() - start);
            },
        )
        .textures_delta
        .clear();
        geometry
    };
    let narrow = control_top(520.0);
    let wide = control_top(680.0);
    assert!(narrow.1 > wide.1 + 15.0, "narrow {narrow:?}, wide {wide:?}");
}

#[test]
fn settings_row_is_named_as_one_accessible_group() {
    use super::parts::{button, setting_row, Row};
    use egui::{Context, RawInput, Role};
    let ctx = Context::default();
    ctx.enable_accesskit();
    let mut output = ctx.run_ui(RawInput::default(), |ui| {
        setting_row(
            ui,
            Row {
                disabled_reason: Some("Connect the mouse by USB."),
                ..Row::new("Save to mouse")
            },
            |ui| button(ui, "Save"),
        );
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
fn gallery_builds_in_both_themes_and_at_both_widths() {
    use egui::{pos2, vec2, Context, RawInput, Rect, ThemePreference};
    for (theme, width) in [
        (ThemePreference::Light, 1180.0),
        (ThemePreference::Dark, 520.0),
    ] {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let mut gallery = super::gallery::Gallery::new(&ctx, theme);
        let mut frame = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 800.0))),
                ..Default::default()
            },
            |ui| gallery.show(ui),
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
