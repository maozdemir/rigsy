// Shared components are used by the gallery until the page branches adopt them.
#![allow(dead_code)]

use eframe::egui;
use egui::{vec2, Context, Stroke, Theme};
use palette::Palette;

pub mod gallery;
pub mod icons;
pub mod palette;
pub mod parts;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod page_tests;
#[path = "type.rs"]
pub mod typography;

pub fn install(ctx: &Context) {
    typography::install(ctx);
    for (theme, p) in [
        (Theme::Light, Palette::light()),
        (Theme::Dark, Palette::dark()),
    ] {
        let mut style = (*ctx.style_of(theme)).clone();
        typography::apply(&mut style);
        style.spacing.item_spacing = vec2(8.0, 4.0);
        style.spacing.interact_size = vec2(36.0, 32.0);
        style.spacing.button_padding = vec2(12.0, 4.0);
        style.spacing.slider_rail_height = 4.0;
        style.spacing.scroll = egui::style::ScrollStyle::solid();
        style.interaction.selectable_labels = false;

        let v = &mut style.visuals;
        v.panel_fill = p.ground;
        v.window_fill = p.row;
        v.window_stroke = Stroke::new(1.0, p.line);
        v.window_corner_radius = 5.into();
        v.menu_corner_radius = 5.into();
        v.extreme_bg_color = p.row;
        v.text_edit_bg_color = Some(p.row);
        v.faint_bg_color = p.row_hover;
        v.weak_text_color = Some(p.ink_soft);
        v.hyperlink_color = p.focus;
        v.warn_fg_color = p.warn;
        v.error_fg_color = p.bad;
        v.selection.bg_fill = p.selection;
        v.selection.stroke = Stroke::new(2.0, p.ink);
        v.text_cursor.stroke = Stroke::new(1.5, p.ink);
        v.slider_trailing_fill = true;
        v.disabled_alpha = 1.0;
        let w = &mut v.widgets;
        for (state, fill, edge, stroke_width) in [
            (&mut w.noninteractive, p.ground, p.line, 1.0),
            (&mut w.inactive, p.row, p.control_line, 1.0),
            (&mut w.hovered, p.row_hover, p.control_line, 1.0),
            (&mut w.active, p.selected, p.focus, 2.0),
            (&mut w.open, p.selected, p.control_line, 1.0),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(stroke_width, edge);
            state.fg_stroke = Stroke::new(1.5, p.ink);
            state.corner_radius = 5.into();
            state.expansion = 0.0;
        }
        w.inactive.bg_fill = p.control_line;
        ctx.set_style_of(theme, style);
    }
}
