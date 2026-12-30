use eframe::egui::{
    epaint::PathShape, vec2, Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2,
};
use rigsy_core::{layout::Body, protocol::dart::Button, Rgb};

use crate::ui::{icons::Icon, palette::Palette, parts::device_controls::rgb};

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

/// A keycap with a muted fill and the live colour at its edge.
pub(super) fn key(
    p: &Painter,
    r: Rect,
    name: &str,
    color: Option<Rgb>,
    unit: f32,
    palette: Palette,
) {
    let cap = r.shrink(unit * 0.035);
    let round = unit * 0.12;
    let base = palette.key_fill;
    let face = color.map_or(base, |led| {
        rgb(Rgb(base.r(), base.g(), base.b()).mix(led, 0.22))
    });
    let edge = color.map_or(palette.control_line, rgb);
    p.rect(cap, round, face, Stroke::new(1.0, edge), StrokeKind::Inside);
    let arrow = match name {
        "Up" => Some(Icon::ChevronUp),
        "Down" => Some(Icon::ChevronDown),
        "Left" => Some(Icon::ChevronLeft),
        "Right" => Some(Icon::ChevronRight),
        _ => None,
    };
    if let Some(icon) = arrow {
        let clip = p.with_clip_rect(cap.intersect(p.clip_rect()));
        icon.paint(&clip, cap.center(), palette.drawing_ink);
        return;
    }
    let text = legend(name);
    let size = unit * if text.chars().count() > 1 { 0.3 } else { 0.42 };
    if size >= 6.0 {
        let font = eframe::egui::FontId::proportional(size);
        p.text(
            cap.center(),
            Align2::CENTER_CENTER,
            text,
            font,
            palette.drawing_ink,
        );
    }
}

fn poly(p: &Painter, points: Vec<Pos2>, fill: Color32, line: Stroke) {
    p.add(Shape::Path(PathShape {
        points,
        closed: true,
        fill,
        stroke: line.into(),
    }));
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

const MOUSE_OUTLINE: [(f32, f32); 12] = [
    (0.7, 1.0),
    (2.4, 0.45),
    (5.1, 0.7),
    (5.6, 2.4),
    (5.8, 5.7),
    (5.5, 8.4),
    (4.7, 10.1),
    (3.0, 10.65),
    (1.45, 10.1),
    (0.75, 8.85),
    (0.45, 4.25),
    (0.45, 2.55),
];
const MOUSE_REST: [(f32, f32); 5] = [
    (0.55, 5.8),
    (1.2, 6.6),
    (1.5, 9.2),
    (0.15, 8.9),
    (0.15, 8.0),
];

pub(super) fn plain_mouse(
    p: &Painter,
    at: &impl Fn(f32, f32) -> Pos2,
    unit: f32,
    palette: Palette,
) {
    let line = Stroke::new(1.2, palette.control_line);
    poly(
        p,
        MOUSE_REST.map(|(x, y)| at(x, y)).to_vec(),
        palette.key_fill,
        line,
    );
    poly(
        p,
        MOUSE_OUTLINE.map(|(x, y)| at(x, y)).to_vec(),
        palette.row_hover,
        line,
    );
    p.line_segment([at(3.15, 0.55), at(3.15, 4.1)], line);
    p.line_segment([at(0.55, 4.1), at(5.7, 4.1)], line);
    let wheel = Rect::from_min_max(at(2.82, 1.35), at(3.47, 3.0));
    p.rect(
        wheel,
        unit * 0.28,
        palette.key_fill,
        line,
        StrokeKind::Inside,
    );
    for y in [4.7, 5.65] {
        let side = Rect::from_min_size(at(0.38, y), vec2(0.73, 0.65) * unit);
        p.rect(
            side,
            unit * 0.18,
            palette.key_fill,
            line,
            StrokeKind::Inside,
        );
    }
}

pub(super) fn mouse(
    p: &Painter,
    at: &impl Fn(f32, f32) -> Pos2,
    unit: f32,
    lit: Option<Button>,
    palette: Palette,
) {
    let line = Stroke::new(1.2, palette.control_line);
    let on = |b: Button| lit == Some(b);
    let mark = palette.accent;
    // Side buttons sit proud of the shell on the thumb side.
    for (b, y) in [(Button::Forward, 3.75), (Button::Back, 5.2)] {
        let r = Rect::from_min_size(at(0.42, y), vec2(0.62, 1.25) * unit);
        p.rect(
            r,
            unit * 0.15,
            if on(b) { mark } else { palette.key_fill },
            line,
            StrokeKind::Inside,
        );
    }
    poly(p, shell(at, 0.0), palette.row_hover, line);
    for (b, dx) in [(Button::Left, 0.45), (Button::Right, 3.15)] {
        if on(b) {
            let clip = Rect::from_min_max(at(dx - 0.2, 0.3), at(dx + 2.6, 4.1));
            poly(
                &p.with_clip_rect(clip.intersect(p.clip_rect())),
                shell(at, -0.12),
                mark,
                Stroke::NONE,
            );
        }
    }
    mouse_top(p, at, unit, lit, palette);
}

fn mouse_top(
    p: &Painter,
    at: &impl Fn(f32, f32) -> Pos2,
    unit: f32,
    lit: Option<Button>,
    palette: Palette,
) {
    let line = Stroke::new(1.2, palette.control_line);
    let on = |button| lit == Some(button);
    let mark = palette.accent;
    let seam = Stroke::new(1.2, palette.control_line);
    p.line_segment([at(3.0, 0.62), at(3.0, 4.1)], seam);
    p.line_segment([at(0.78, 4.1), at(5.22, 4.1)], seam);
    let well = Rect::from_min_max(at(2.55, 1.3), at(3.45, 3.4));
    p.rect(
        well,
        unit * 0.4,
        if on(Button::Middle) {
            mark
        } else {
            palette.drawing_panel
        },
        line,
        StrokeKind::Inside,
    );
    let wheel = Rect::from_min_max(at(2.7, 1.5), at(3.3, 3.2));
    p.rect_filled(wheel, unit * 0.3, palette.key_fill);
    let dpi = Rect::from_min_max(at(2.68, 4.35), at(3.32, 4.95));
    p.rect(
        dpi,
        unit * 0.14,
        if on(Button::Dpi) {
            mark
        } else {
            palette.key_fill
        },
        line,
        StrokeKind::Inside,
    );
}

pub(super) fn microphone(p: &Painter, at: &impl Fn(f32, f32) -> Pos2, unit: f32, palette: Palette) {
    let line = Stroke::new(1.2, palette.control_line);
    let r = |x0, y0, x1, y1| Rect::from_min_max(at(x0, y0), at(x1, y1));
    p.rect(
        r(1.75, 7.3, 2.25, 9.4),
        0.0,
        palette.key_fill,
        line,
        StrokeKind::Inside,
    );
    p.rect(
        r(0.4, 9.3, 3.6, 9.8),
        unit * 0.22,
        palette.row_hover,
        line,
        StrokeKind::Inside,
    );
    p.rect(
        r(0.5, 0.4, 3.5, 7.6),
        unit * 0.9,
        palette.row_hover,
        line,
        StrokeKind::Inside,
    );
}

pub(super) fn headset(p: &Painter, at: &impl Fn(f32, f32) -> Pos2, unit: f32, palette: Palette) {
    let line = Stroke::new(1.2, palette.control_line);
    let arc = |rx: f32, ry: f32| -> Vec<Pos2> {
        (0..=48)
            .map(|i| {
                let a = std::f32::consts::PI * (1.0 + i as f32 / 48.0);
                at(5.0 + rx * a.cos(), 4.9 + ry * a.sin())
            })
            .collect()
    };
    p.line(
        arc(3.7, 4.3),
        Stroke::new(unit * 0.52, palette.control_line),
    );
    p.line(arc(3.7, 4.3), Stroke::new(unit * 0.44, palette.key_fill));
    p.line(arc(3.35, 3.85), Stroke::new(unit * 0.3, palette.row_hover));
    for x in [0.75, 7.35] {
        let cup = Rect::from_min_size(at(x, 4.1), vec2(1.9, 3.7) * unit);
        p.rect(cup, unit * 0.8, palette.row_hover, line, StrokeKind::Inside);
        p.rect(
            cup.shrink(unit * 0.38),
            unit * 0.5,
            palette.key_fill,
            line,
            StrokeKind::Inside,
        );
    }
    // Boom microphone.
    let boom: Vec<Pos2> = (0..=16)
        .map(|i| {
            let t = i as f32 / 16.0;
            at(
                1.5 + 2.6 * t,
                7.6 + 0.95 * (t * std::f32::consts::FRAC_PI_2).sin(),
            )
        })
        .collect();
    let tip = *boom.last().expect("boom has points");
    p.line(boom, Stroke::new(unit * 0.12, palette.control_line));
    p.rect_filled(
        Rect::from_center_size(tip, Vec2::new(0.8, 0.36) * unit),
        unit * 0.18,
        palette.control_line,
    );
}

/// Small device pictogram for the sidebar.
pub fn glyph(p: &Painter, r: Rect, body: Body, ink: Color32) {
    let icon = match body {
        Body::Keyboard => Icon::Keyboard,
        Body::Mouse => Icon::Mouse,
        Body::Mat => Icon::MouseMat,
        Body::Microphone => Icon::Microphone,
        Body::Headset => Icon::Headset,
    };
    icon.paint(p, r.center(), ink);
}
