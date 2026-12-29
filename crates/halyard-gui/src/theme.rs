//! Halyard's look: a pale bench-instrument chassis around a dark stage, so
//! that device lighting is the only saturated colour on screen.

use std::sync::Arc;

use eframe::egui::{
    self, epaint::CornerRadius, Color32, FontData, FontDefinitions, FontFamily, FontId, Margin,
    Stroke, TextStyle,
};

pub const CHASSIS: Color32 = Color32::from_rgb(0xd3, 0xdb, 0xd7);
pub const PANEL: Color32 = Color32::from_rgb(0xec, 0xf0, 0xee);
pub const WELL: Color32 = Color32::from_rgb(0xfb, 0xfc, 0xfb);
pub const INK: Color32 = Color32::from_rgb(0x15, 0x1f, 0x1c);
pub const INK_SOFT: Color32 = Color32::from_rgb(0x46, 0x55, 0x50);
pub const LINE: Color32 = Color32::from_rgb(0xb3, 0xbf, 0xb9);
pub const ACCENT: Color32 = Color32::from_rgb(0x0a, 0x5c, 0x52);
pub const ACCENT_TINT: Color32 = Color32::from_rgb(0xc3, 0xdd, 0xd6);
pub const WARN: Color32 = Color32::from_rgb(0x86, 0x47, 0x00);
pub const BAD: Color32 = Color32::from_rgb(0x9d, 0x1f, 0x1f);

pub const STAGE: Color32 = Color32::from_rgb(0x10, 0x17, 0x15);
pub const STAGE_BODY: Color32 = Color32::from_rgb(0x1d, 0x27, 0x24);
pub const STAGE_KEY: Color32 = Color32::from_rgb(0x2b, 0x37, 0x33);
pub const STAGE_LINE: Color32 = Color32::from_rgb(0x46, 0x57, 0x51);
pub const STAGE_TEXT: Color32 = Color32::from_rgb(0xdd, 0xe7, 0xe3);
pub const STAGE_SOFT: Color32 = Color32::from_rgb(0x9b, 0xad, 0xa6);

pub const RADIUS: u8 = 5;

pub fn medium() -> FontFamily {
    FontFamily::Name("medium".into())
}
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}
/// For key legends and tight readouts.
pub fn condensed(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("condensed".into()))
}
pub fn title(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).font(FontId::new(17.0, semibold())).color(INK)
}
pub fn soft(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).color(INK_SOFT)
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (name, bytes) in [
        ("regular", include_bytes!("../assets/fonts/Barlow-Regular.ttf") as &'static [u8]),
        ("medium", include_bytes!("../assets/fonts/Barlow-Medium.ttf")),
        ("semibold", include_bytes!("../assets/fonts/Barlow-SemiBold.ttf")),
        ("condensed", include_bytes!("../assets/fonts/BarlowSemiCondensed-Medium.ttf")),
    ] {
        let file = format!("barlow-{name}");
        fonts.font_data.insert(file.clone(), Arc::new(FontData::from_static(bytes)));
        let mut chain = vec![file];
        chain.extend(fallback.iter().cloned());
        let family = match name {
            "regular" => FontFamily::Proportional,
            other => FontFamily::Name(other.into()),
        };
        fonts.families.insert(family, chain);
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Light);

    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, FontId::new(23.0, semibold())),
            (TextStyle::Body, FontId::new(15.5, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(15.0, medium())),
            (TextStyle::Small, FontId::new(13.5, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(14.0, FontFamily::Monospace)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(10.0, 6.0);
        s.spacing.button_padding = egui::vec2(12.0, 5.0);
        s.spacing.interact_size = egui::vec2(36.0, 30.0);
        s.spacing.slider_width = 190.0;
        s.spacing.slider_rail_height = 5.0;
        s.spacing.combo_width = 170.0;
        s.spacing.menu_margin = Margin::same(6);
        s.interaction.selectable_labels = false;
        s.animation_time = 0.14;

        let v = &mut s.visuals;
        let radius = CornerRadius::same(RADIUS);
        v.panel_fill = PANEL;
        v.window_fill = WELL;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.window_corner_radius = CornerRadius::same(8);
        v.menu_corner_radius = CornerRadius::same(6);
        v.extreme_bg_color = WELL;
        v.faint_bg_color = CHASSIS;
        v.override_text_color = None;
        v.weak_text_color = Some(INK_SOFT);
        v.hyperlink_color = ACCENT;
        v.warn_fg_color = WARN;
        v.error_fg_color = BAD;
        v.selection.bg_fill = ACCENT_TINT;
        v.selection.stroke = Stroke::new(1.5, ACCENT);
        v.slider_trailing_fill = true;
        v.popup_shadow.offset = [0, 6];
        v.popup_shadow.blur = 18;
        v.popup_shadow.color = Color32::from_black_alpha(46);
        let w = &mut v.widgets;
        for (state, fill, line, text) in [
            (&mut w.noninteractive, PANEL, LINE, INK),
            (&mut w.inactive, WELL, LINE, INK),
            (&mut w.hovered, Color32::WHITE, ACCENT, INK),
            (&mut w.active, ACCENT_TINT, ACCENT, INK),
            (&mut w.open, ACCENT_TINT, ACCENT, INK),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, line);
            state.fg_stroke = Stroke::new(1.2, text);
            state.corner_radius = radius;
            state.expansion = 0.0;
        }
        // Slider rails and checkbox boxes need to stand off the panel.
        w.inactive.bg_fill = Color32::from_rgb(0xc6, 0xd0, 0xcb);
        w.hovered.bg_fill = Color32::from_rgb(0xb8, 0xc6, 0xc0);
    });
}
