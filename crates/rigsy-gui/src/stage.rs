//! The device drawing: live colours, picking LEDs, and pointing out buttons.

use std::collections::BTreeSet;

use eframe::egui::{
    self, epaint::PathShape, pos2, vec2, Align2, Color32, Painter, Pos2, Rect, Sense, Shape,
    Stroke, StrokeKind, TextureHandle, Ui, Vec2,
};
use rigsy_core::{
    layout::{Body, Layout, Led, Shape as LedShape},
    protocol::dart::Button,
    Rgb,
};

use crate::{theme::*, widgets::color32};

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
        let l = self.layout;
        let unit = body_unit(l, area);
        let size = vec2(l.width, l.height) * unit;
        let origin = area.center() - size / 2.0;
        let at = |x: f32, y: f32| origin + vec2(x, y) * unit;
        let p = ui.painter().with_clip_rect(area.expand(24.0));
        let led_rect = |led: &Led| Rect::from_min_size(at(led.x, led.y), vec2(led.w, led.h) * unit);

        match l.body {
            Body::Keyboard => {
                let case = Rect::from_min_size(origin, size).expand(unit * 0.22);
                p.rect(case, unit * 0.2, STAGE_BODY, Stroke::new(1.0, STAGE_LINE), StrokeKind::Inside);
            }
            Body::Mouse if self.layout.leds.is_empty() => plain_mouse(&p, &at, unit),
            Body::Mouse => mouse(&p, &at, unit, self.button),
            Body::Mat => {
                let r = Rect::from_min_size(origin, size);
                p.rect(r, unit * 0.3, STAGE_BODY, Stroke::new(1.0, STAGE_LINE), StrokeKind::Inside);
            }
            Body::Microphone => microphone(&p, &at, unit),
            Body::Headset => {
                if let Some(picture) = picture {
                    let pixels = picture.resolution_vec2();
                    let scale = (size.x / pixels.x).min(size.y / pixels.y);
                    let rect = Rect::from_center_size(area.center(), pixels * scale);
                    p.image(picture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                } else {
                    headset(&p, &at, unit);
                }
            }
        }

        for (i, led) in l.leds.iter().enumerate() {
            let color = self.frame.get(i).copied();
            let r = led_rect(led);
            match led.shape {
                LedShape::Key => key(&p, r, &led.name, color, unit),
                LedShape::Strip => {
                    let c = color.map_or(STAGE_KEY, color32);
                    p.rect_filled(r.shrink(1.0), 2.0, c);
                }
                LedShape::Spot => {
                    let c = color.map_or(STAGE_KEY, color32);
                    let round = r.width().min(r.height()) / 2.0;
                    if l.body == Body::Microphone {
                        // Light shining through a grille.
                        let clip = p.with_clip_rect(r.intersect(p.clip_rect()));
                        clip.rect_filled(r, unit * 0.35, c.gamma_multiply(0.55));
                        let mut y = r.min.y + 3.0;
                        while y < r.max.y {
                            clip.line_segment([pos2(r.min.x, y), pos2(r.max.x, y)], Stroke::new(2.0, c));
                            y += 6.0;
                        }
                    } else {
                        p.rect_filled(r, round, c);
                    }
                }
            }
            if self.picked.contains(&led.name) {
                p.rect_stroke(r, 4.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Inside);
            }
        }

        if !self.pickable || l.leds.is_empty() {
            return None;
        }
        self.pick(ui, area, &p, led_rect)
    }

    fn pick(&self, ui: &mut Ui, area: Rect, p: &Painter, led_rect: impl Fn(&Led) -> Rect) -> Option<Touch> {
        let r = ui.interact(area, ui.scope_id().with("stage"), Sense::click_and_drag());
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::GenericContainer, true, "Device lights: click or drag to pick")
        });
        let pointer = r.interact_pointer_pos();
        let hits = |test: &dyn Fn(Rect) -> bool| -> Vec<String> {
            self.layout.leds.iter().filter(|l| test(led_rect(l))).map(|l| l.name.clone()).collect()
        };
        if let Some(h) = r.hover_pos() {
            if let Some(led) = self.layout.leds.iter().find(|l| led_rect(l).contains(h)) {
                let edge = Stroke::new(1.0, STAGE_TEXT);
                p.rect_stroke(led_rect(led), 4.0, edge, StrokeKind::Inside);
                if led.shape != LedShape::Key {
                    p.text(h + vec2(14.0, -10.0), Align2::LEFT_BOTTOM, &led.name, condensed(14.0), STAGE_TEXT);
                }
            }
        }
        if r.clicked() {
            let q = pointer?;
            return Some(Touch::Hit(hits(&|r| r.contains(q))));
        }
        if self.painting {
            if r.dragged() {
                let q = pointer?;
                // Cover the ground since last frame, so quick strokes have no gaps.
                let from = q - r.drag_delta();
                return Some(Touch::Hit(hits(&|r| {
                    (0..=8).any(|i| r.contains(from.lerp(q, i as f32 / 8.0)))
                })));
            }
            return None;
        }
        // The pointer forgets where it was pressed by the time it is released.
        let key = r.id.with("origin");
        if r.drag_started() {
            if let Some(o) = ui.input(|i| i.pointer.press_origin()) {
                ui.data_mut(|d| d.insert_temp(key, o));
            }
        }
        let start = ui.data(|d| d.get_temp::<Pos2>(key));
        if let (Some(a), Some(b), true) = (start, pointer, r.dragged() || r.drag_stopped()) {
            let sweep = Rect::from_two_pos(a, b);
            if r.drag_stopped() {
                return Some(Touch::Box(hits(&|r| r.intersects(sweep))));
            }
            p.rect(
                sweep, 2.0, Color32::from_white_alpha(18), Stroke::new(1.0, STAGE_TEXT), StrokeKind::Inside,
            );
        }
        None
    }
}

pub fn body_size(layout: &Layout, area: Rect) -> Vec2 {
    vec2(layout.width, layout.height) * body_unit(layout, area)
}

fn body_unit(layout: &Layout, area: Rect) -> f32 {
    (area.width() / layout.width).min(area.height() / layout.height).min(58.0)
}

fn legend(name: &str) -> &str {
    match name {
        "Backspace" => "Back",
        "LShift" | "RShift" => "Shift",
        "LCtrl" | "RCtrl" => "Ctrl",
        "LAlt" | "RAlt" => "Alt",
        "LWin" | "RWin" => "Win",
        "Space" | "SpaceL" | "SpaceR" => "",
        "PrtSc" => "Prt",
        "ScrLk" => "Scr",
        "Pause" => "Pse",
        "NumLk" => "Num",
        "NumEnter" => "Ent",
        "MediaPrev" => "Prev",
        "MediaPlay" => "Play",
        "MediaNext" => "Next",
        "MediaMute" => "Mute",
        n => n.strip_prefix("Num").filter(|s| !s.is_empty()).unwrap_or(n),
    }
}

/// A dark keycap with light leaking round its edge and through the legend.
fn key(p: &Painter, r: Rect, name: &str, color: Option<Rgb>, unit: f32) {
    let cap = r.shrink(unit * 0.035);
    let round = unit * 0.12;
    let (halo, face, ink) = match color {
        Some(c) => {
            let lum = 0.3 * f32::from(c.0) + 0.59 * f32::from(c.1) + 0.11 * f32::from(c.2);
            // Dark colours still need a readable legend.
            let ink = if lum < 90.0 { c.mix(Rgb(0xb8, 0xc6, 0xc0), 0.6) } else { c.mix(Rgb::WHITE, 0.25) };
            (color32(c), color32(Rgb(0x1b, 0x23, 0x21).mix(c, 0.2)), color32(ink))
        }
        None => (STAGE_KEY, STAGE_KEY, STAGE_SOFT),
    };
    p.rect_filled(cap, round, halo);
    p.rect_filled(cap.shrink(unit * 0.065), round * 0.8, face);
    let text = legend(name);
    let size = unit * if text.chars().count() > 1 { 0.3 } else { 0.42 };
    if size >= 6.0 {
        p.text(cap.center(), Align2::CENTER_CENTER, text, condensed(size), ink);
    }
}

fn poly(p: &Painter, points: Vec<Pos2>, fill: Color32, line: Stroke) {
    p.add(Shape::Path(PathShape { points, closed: true, fill, stroke: line.into() }));
}

/// Top view of a mouse: a rounded shell with a slight waist.
fn shell(at: &impl Fn(f32, f32) -> Pos2, grow: f32) -> Vec<Pos2> {
    (0..96)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / 96.0;
            let (s, c) = a.sin_cos();
            let waist = 1.0 - 0.07 * (-((s + 0.1) / 0.35).powi(2)).exp();
            let x = c.abs().powf(0.62) * c.signum() * (2.42 + grow) * waist;
            let y = s.abs().powf(0.82) * s.signum() * (4.4 + grow);
            at(3.0 + x, 5.0 + y)
        })
        .collect()
}

fn plain_mouse(p: &Painter, at: &impl Fn(f32, f32) -> Pos2, unit: f32) {
    let line = Stroke::new(1.2, STAGE_LINE);
    let outline = [
        (0.7, 1.0), (2.4, 0.45), (5.1, 0.7), (5.6, 2.4), (5.8, 5.7), (5.5, 8.4),
        (4.7, 10.1), (3.0, 10.65), (1.45, 10.1), (0.75, 8.85), (0.45, 4.25), (0.45, 2.55),
    ];
    let rest = [(0.55, 5.8), (1.2, 6.6), (1.5, 9.2), (0.15, 8.9), (0.15, 8.0)];
    poly(p, rest.map(|(x, y)| at(x, y)).to_vec(), STAGE_KEY, line);
    poly(p, outline.map(|(x, y)| at(x, y)).to_vec(), STAGE_BODY, line);
    p.line_segment([at(3.15, 0.55), at(3.15, 4.1)], line);
    p.line_segment([at(0.55, 4.1), at(5.7, 4.1)], line);
    let wheel = Rect::from_min_max(at(2.82, 1.35), at(3.47, 3.0));
    p.rect(wheel, unit * 0.28, STAGE_KEY, line, StrokeKind::Inside);
    for y in [4.7, 5.65] {
        let side = Rect::from_min_size(at(0.38, y), vec2(0.73, 0.65) * unit);
        p.rect(side, unit * 0.18, STAGE_KEY, line, StrokeKind::Inside);
    }
}

fn mouse(p: &Painter, at: &impl Fn(f32, f32) -> Pos2, unit: f32, lit: Option<Button>) {
    let line = Stroke::new(1.2, STAGE_LINE);
    let on = |b: Button| lit == Some(b);
    let mark = Color32::from_rgb(0xbf, 0xe8, 0xdc);
    // Side buttons sit proud of the shell on the thumb side.
    for (b, y) in [(Button::Forward, 3.75), (Button::Back, 5.2)] {
        let r = Rect::from_min_size(at(0.42, y), vec2(0.62, 1.25) * unit);
        p.rect(r, unit * 0.15, if on(b) { mark } else { STAGE_KEY }, line, StrokeKind::Inside);
    }
    poly(p, shell(at, 0.0), STAGE_BODY, line);
    for (b, dx) in [(Button::Left, 0.45), (Button::Right, 3.15)] {
        if on(b) {
            let clip = Rect::from_min_max(at(dx - 0.2, 0.3), at(dx + 2.6, 4.1));
            poly(&p.with_clip_rect(clip.intersect(p.clip_rect())), shell(at, -0.12), mark, Stroke::NONE);
        }
    }
    let seam = Stroke::new(1.2, STAGE_LINE);
    p.line_segment([at(3.0, 0.62), at(3.0, 4.1)], seam);
    p.line_segment([at(0.78, 4.1), at(5.22, 4.1)], seam);
    let well = Rect::from_min_max(at(2.55, 1.3), at(3.45, 3.4));
    p.rect(well, unit * 0.4, if on(Button::Middle) { mark } else { STAGE }, line, StrokeKind::Inside);
    let wheel = Rect::from_min_max(at(2.7, 1.5), at(3.3, 3.2));
    p.rect_filled(wheel, unit * 0.3, STAGE_KEY);
    let dpi = Rect::from_min_max(at(2.68, 4.35), at(3.32, 4.95));
    p.rect(dpi, unit * 0.14, if on(Button::Dpi) { mark } else { STAGE_KEY }, line, StrokeKind::Inside);
}

fn microphone(p: &Painter, at: &impl Fn(f32, f32) -> Pos2, unit: f32) {
    let line = Stroke::new(1.2, STAGE_LINE);
    let r = |x0, y0, x1, y1| Rect::from_min_max(at(x0, y0), at(x1, y1));
    p.rect(r(1.75, 7.3, 2.25, 9.4), 0.0, STAGE_KEY, line, StrokeKind::Inside);
    p.rect(r(0.4, 9.3, 3.6, 9.8), unit * 0.22, STAGE_BODY, line, StrokeKind::Inside);
    p.rect(r(0.5, 0.4, 3.5, 7.6), unit * 0.9, STAGE_BODY, line, StrokeKind::Inside);
}

fn headset(p: &Painter, at: &impl Fn(f32, f32) -> Pos2, unit: f32) {
    let line = Stroke::new(1.2, STAGE_LINE);
    let arc = |rx: f32, ry: f32| -> Vec<Pos2> {
        (0..=48)
            .map(|i| {
                let a = std::f32::consts::PI * (1.0 + i as f32 / 48.0);
                at(5.0 + rx * a.cos(), 4.9 + ry * a.sin())
            })
            .collect()
    };
    p.line(arc(3.7, 4.3), Stroke::new(unit * 0.52, STAGE_LINE));
    p.line(arc(3.7, 4.3), Stroke::new(unit * 0.44, STAGE_KEY));
    p.line(arc(3.35, 3.85), Stroke::new(unit * 0.3, STAGE_BODY));
    for x in [0.75, 7.35] {
        let cup = Rect::from_min_size(at(x, 4.1), vec2(1.9, 3.7) * unit);
        p.rect(cup, unit * 0.8, STAGE_BODY, line, StrokeKind::Inside);
        p.rect(cup.shrink(unit * 0.38), unit * 0.5, STAGE_KEY, line, StrokeKind::Inside);
    }
    // Boom microphone.
    let boom: Vec<Pos2> = (0..=16)
        .map(|i| {
            let t = i as f32 / 16.0;
            at(1.5 + 2.6 * t, 7.6 + 0.95 * (t * std::f32::consts::FRAC_PI_2).sin())
        })
        .collect();
    let tip = *boom.last().expect("boom has points");
    p.line(boom, Stroke::new(unit * 0.12, STAGE_LINE));
    p.rect_filled(Rect::from_center_size(tip, Vec2::new(0.8, 0.36) * unit), unit * 0.18, STAGE_LINE);
}

/// Small device pictogram for the sidebar.
pub fn glyph(p: &Painter, r: Rect, body: Body, ink: Color32) {
    let s = Stroke::new(1.5, ink);
    let c = r.center();
    match body {
        Body::Keyboard => {
            let k = Rect::from_center_size(c, vec2(24.0, 13.0));
            p.rect_stroke(k, 2.5, s, StrokeKind::Inside);
            for i in 0..4 {
                p.circle_filled(pos2(k.min.x + 5.0 + i as f32 * 4.7, c.y - 2.0), 1.0, ink);
            }
            p.line_segment([pos2(c.x - 5.0, c.y + 3.0), pos2(c.x + 5.0, c.y + 3.0)], s);
        }
        Body::Mouse => {
            p.rect_stroke(Rect::from_center_size(c, vec2(14.0, 22.0)), 7.0, s, StrokeKind::Inside);
            p.line_segment([pos2(c.x, c.y - 7.0), pos2(c.x, c.y - 2.0)], s);
        }
        Body::Mat => {
            p.rect_stroke(Rect::from_center_size(c, vec2(24.0, 14.0)), 3.0, s, StrokeKind::Inside);
        }
        Body::Microphone => {
            p.rect_stroke(Rect::from_center_size(c - vec2(0.0, 3.0), vec2(9.0, 15.0)), 4.5, s, StrokeKind::Inside);
            p.line_segment([pos2(c.x, c.y + 4.5), pos2(c.x, c.y + 10.0)], s);
            p.line_segment([pos2(c.x - 5.0, c.y + 10.0), pos2(c.x + 5.0, c.y + 10.0)], s);
        }
        Body::Headset => {
            let arc = (0..=16)
                .map(|i| {
                    let a = std::f32::consts::PI * (1.0 + i as f32 / 16.0);
                    c + vec2(9.0 * a.cos(), 1.0 + 9.0 * a.sin())
                })
                .collect();
            p.line(arc, s);
            for x in [-9.0, 9.0] {
                p.rect_filled(Rect::from_center_size(c + vec2(x, 4.5), vec2(5.0, 9.0)), 2.0, ink);
            }
        }
    }
}
