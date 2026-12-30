//! The device drawing: live colours, picking LEDs, and pointing out buttons.

use std::collections::BTreeSet;

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, Painter, Pos2, Rect, Sense, Stroke, StrokeKind,
    TextureHandle, Ui, Vec2,
};
use rigsy_core::{
    layout::{Body, Layout, Led, Shape as LedShape},
    protocol::dart::Button,
    Rgb,
};

mod drawing;

pub use drawing::glyph;
use drawing::{headset, key, microphone, mouse, plain_mouse};

use crate::ui::{palette::Palette, parts::device_controls::rgb};

pub enum Touch {
    /// These LEDs were clicked, or swept over while painting.
    Hit(Vec<String>),
    /// A box was dragged round these LEDs.
    Box(Vec<String>),
}

pub struct Stage<'a> {
    pub layout: &'a Layout,
    /// Empty while Rigsy is not driving the lights.
    pub frame: &'a [Rgb],
    pub picked: &'a BTreeSet<String>,
    pub pickable: bool,
    /// Dragging reports every LED passed over instead of drawing a box.
    pub painting: bool,
    pub button: Option<Button>,
}

impl Stage<'_> {
    pub fn show(&self, ui: &mut Ui, area: Rect, picture: Option<&TextureHandle>) -> Option<Touch> {
        let unit = body_unit(self.layout, area);
        let size = vec2(self.layout.width, self.layout.height) * unit;
        let origin = area.center() - size / 2.0;
        let at = |x, y| origin + vec2(x, y) * unit;
        let painter = ui
            .painter()
            .with_clip_rect(area.expand(12.0).intersect(ui.clip_rect()));
        let palette = Palette::of(ui);
        painter.rect_filled(area.expand(8.0), 8, palette.drawing_panel);
        self.body(
            &painter,
            Rect::from_min_size(origin, size),
            &at,
            unit,
            picture,
            palette,
        );
        let led_rect = |led: &Led| Rect::from_min_size(at(led.x, led.y), vec2(led.w, led.h) * unit);
        for (index, led) in self.layout.leds.iter().enumerate() {
            let rect = led_rect(led);
            self.light(
                &painter,
                led,
                rect,
                unit,
                self.frame.get(index).copied(),
                palette,
            );
            if self.picked.contains(&led.name) {
                painter.rect_stroke(
                    rect,
                    4,
                    Stroke::new(2.0, palette.accent),
                    StrokeKind::Inside,
                );
            }
        }
        if self.pickable && !self.layout.leds.is_empty() {
            self.pick(ui, area, &painter, led_rect)
        } else {
            None
        }
    }

    fn body(
        &self,
        p: &Painter,
        rect: Rect,
        at: &impl Fn(f32, f32) -> Pos2,
        unit: f32,
        picture: Option<&TextureHandle>,
        palette: Palette,
    ) {
        let edge = Stroke::new(1.0, palette.control_line);
        match self.layout.body {
            Body::Keyboard => {
                p.rect(
                    rect.expand(unit * 0.22),
                    unit * 0.2,
                    palette.row_hover,
                    edge,
                    StrokeKind::Inside,
                );
            }
            Body::Mat => {
                p.rect(
                    rect,
                    unit * 0.3,
                    palette.row_hover,
                    edge,
                    StrokeKind::Inside,
                );
            }
            Body::Mouse if self.layout.leds.is_empty() => {
                plain_mouse(p, at, unit, palette);
            }
            Body::Mouse => {
                mouse(p, at, unit, self.button, palette);
            }
            Body::Microphone => {
                microphone(p, at, unit, palette);
            }
            Body::Headset => {
                draw_headset(p, rect, at, unit, picture, palette);
            }
        };
    }

    fn light(
        &self,
        painter: &Painter,
        led: &Led,
        rect: Rect,
        unit: f32,
        colour: Option<Rgb>,
        palette: Palette,
    ) {
        let fill = colour.map_or(palette.key_fill, rgb);
        match led.shape {
            LedShape::Key => key(painter, rect, &led.name, colour, unit, palette),
            LedShape::Strip => {
                painter.rect_filled(rect.shrink(1.0), 2, fill);
            }
            LedShape::Spot if self.layout.body == Body::Microphone => {
                let clip = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
                clip.rect_filled(rect, unit * 0.35, fill);
                let mut y = rect.min.y + 3.0;
                while y < rect.max.y {
                    clip.line_segment(
                        [pos2(rect.min.x, y), pos2(rect.max.x, y)],
                        Stroke::new(1.0, palette.control_line),
                    );
                    y += 6.0;
                }
            }
            LedShape::Spot => {
                painter.rect_filled(rect, rect.width().min(rect.height()) / 2.0, fill);
            }
        };
    }

    fn pick(
        &self,
        ui: &mut Ui,
        area: Rect,
        p: &Painter,
        led_rect: impl Fn(&Led) -> Rect,
    ) -> Option<Touch> {
        let response = ui.interact(area, ui.scope_id().with("stage"), Sense::click_and_drag());
        let palette = Palette::of(ui);
        let edge = Stroke::new(1.0, palette.accent);
        let hovered = response.hover_pos().and_then(|pos| {
            self.layout
                .leds
                .iter()
                .find(|led| led_rect(led).contains(pos))
                .map(|led| (pos, led))
        });
        if let Some((pos, led)) = hovered {
            p.rect_stroke(led_rect(led), 4.0, edge, StrokeKind::Inside);
            if led.shape != LedShape::Key {
                p.text(
                    pos + vec2(14.0, -10.0),
                    Align2::LEFT_BOTTOM,
                    &led.name,
                    egui::FontId::proportional(14.0),
                    palette.drawing_ink,
                );
            }
        }
        let hits = |test: &dyn Fn(Rect) -> bool| -> Vec<String> {
            self.layout
                .leds
                .iter()
                .filter(|led| test(led_rect(led)))
                .map(|led| led.name.clone())
                .collect()
        };
        let cursor = self.keyboard(ui, &response, p, &led_rect);
        if response.clicked() {
            return Some(Touch::Hit(match response.interact_pointer_pos() {
                Some(pos) => hits(&|rect| rect.contains(pos)),
                None => cursor.into_iter().collect(),
            }));
        }
        if self.painting {
            return paint_drag(ui, &response, &hits);
        }
        box_drag(ui, p, &response, &hits)
    }

    fn keyboard(
        &self,
        ui: &Ui,
        r: &egui::Response,
        p: &Painter,
        led_rect: &impl Fn(&Led) -> Rect,
    ) -> Option<String> {
        let lights = &self.layout.leds;
        let index = keyboard_index(ui, r, lights.len());
        if r.has_focus() {
            p.rect_stroke(
                led_rect(&lights[index]),
                4,
                Stroke::new(2.0, Palette::of(ui).focus),
                StrokeKind::Inside,
            );
        }
        let name = &lights[index].name;
        let action = if self.painting {
            "Paint or erase"
        } else {
            "Select"
        };
        let label = format!("{action} {name}");
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, r.enabled(), &label));
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_description(
                "Use arrow keys to move between lights. Press Space to use a light.",
            );
        });
        Some(name.clone())
    }
}

fn keyboard_index(ui: &Ui, r: &egui::Response, count: usize) -> usize {
    let key = r.id.with("focused light");

    let mut index = ui
        .data(|data| data.get_temp::<usize>(key))
        .unwrap_or(0)
        .min(count - 1);
    if r.has_focus() {
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                r.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            )
        });
        for (keys, forward) in [
            ([egui::Key::ArrowLeft, egui::Key::ArrowUp], false),
            ([egui::Key::ArrowRight, egui::Key::ArrowDown], true),
        ] {
            if ui.input_mut(|input| {
                keys.into_iter()
                    .any(|key| input.consume_key(egui::Modifiers::NONE, key))
            }) {
                index = if forward {
                    (index + 1) % count
                } else {
                    (index + count - 1) % count
                };
            }
        }
        ui.data_mut(|data| data.insert_temp(key, index));
    }
    index
}

fn draw_headset(
    p: &Painter,
    rect: Rect,
    at: &impl Fn(f32, f32) -> Pos2,
    unit: f32,
    picture: Option<&TextureHandle>,
    palette: Palette,
) {
    if let Some(picture) = picture {
        let pixels = picture.resolution_vec2();
        let scale = (rect.width() / pixels.x).min(rect.height() / pixels.y);
        p.image(
            picture.id(),
            Rect::from_center_size(rect.center(), pixels * scale),
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        headset(p, at, unit, palette);
    }
}

fn paint_drag(
    ui: &Ui,
    response: &egui::Response,
    hits: &impl Fn(&dyn Fn(Rect) -> bool) -> Vec<String>,
) -> Option<Touch> {
    let key = response.id.with("paint sweep");
    let mut pending = ui
        .data_mut(|data| data.remove_temp::<BTreeSet<String>>(key))
        .unwrap_or_default();
    if response.dragged() || response.drag_stopped() {
        if let Some(end) = response.interact_pointer_pos() {
            let from = if response.drag_started() {
                ui.input(|input| input.pointer.press_origin())
                    .unwrap_or(end)
            } else {
                end - response.drag_delta()
            };
            pending.extend(hits(&|rect| {
                (0..=8).any(|i| rect.contains(from.lerp(end, i as f32 / 8.0)))
            }));
        }
        if response.dragged() {
            ui.data_mut(|data| data.insert_temp(key, pending));
        } else if ui.input(|input| input.pointer.primary_released()) && !pending.is_empty() {
            return Some(Touch::Hit(pending.into_iter().collect()));
        }
    }
    None
}

fn box_drag(
    ui: &Ui,
    painter: &Painter,
    r: &egui::Response,
    hits: &impl Fn(&dyn Fn(Rect) -> bool) -> Vec<String>,
) -> Option<Touch> {
    let key = r.id.with("origin");
    if r.drag_started() {
        let origin = ui.input(|input| input.pointer.press_origin());
        ui.data_mut(|data| {
            data.remove::<Pos2>(key);
            if let Some(origin) = origin {
                data.insert_temp(key, origin);
            }
        });
    }
    let start = ui.data(|data| data.get_temp::<Pos2>(key));
    if let (Some(a), Some(b), true) = (
        start,
        r.interact_pointer_pos(),
        r.dragged() || r.drag_stopped(),
    ) {
        let sweep = Rect::from_two_pos(a, b);
        if r.drag_stopped() {
            ui.data_mut(|data| data.remove::<Pos2>(key));
            return Some(Touch::Box(hits(&|rect| rect.intersects(sweep))));
        }
        let palette = Palette::of(ui);
        painter.rect(
            sweep,
            2,
            palette.accent.gamma_multiply(0.15),
            Stroke::new(1.0, palette.accent),
            StrokeKind::Inside,
        );
    }
    None
}

pub fn body_size(layout: &Layout, area: Rect) -> Vec2 {
    vec2(layout.width, layout.height) * body_unit(layout, area)
}

fn body_unit(layout: &Layout, area: Rect) -> f32 {
    (area.width() / layout.width)
        .min(area.height() / layout.height)
        .min(58.0)
}

#[cfg(test)]
pub(crate) mod tests;
