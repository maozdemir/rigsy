use eframe::egui;
use egui::{pos2, vec2, Color32, Painter, Rect, Shape, Stroke, Ui, Vec2};

#[derive(Clone, Copy)]
pub enum Icon {
    Home,
    Keyboard,
    Mouse,
    Headset,
    Microphone,
    MouseMat,
    Memory,
    Profiles,
    Settings,
    Light,
    Sound,
    Battery,
    Plug,
    Warning,
    Info,
    Check,
    Cross,
    Plus,
    Minus,
    ChevronDown,
    ChevronUp,
    ChevronLeft,
    ChevronRight,
    Undo,
    Redo,
    More,
}

impl Icon {
    pub const ALL: [(Self, &'static str); 25] = [
        (Self::Home, "Home"),
        (Self::Keyboard, "Keyboard"),
        (Self::Mouse, "Mouse"),
        (Self::Headset, "Headset"),
        (Self::Microphone, "Microphone"),
        (Self::MouseMat, "Mouse mat"),
        (Self::Memory, "Memory"),
        (Self::Profiles, "Profiles"),
        (Self::Settings, "Settings"),
        (Self::Light, "Light"),
        (Self::Sound, "Sound"),
        (Self::Battery, "Battery"),
        (Self::Plug, "Plug"),
        (Self::Warning, "Warning"),
        (Self::Info, "Information"),
        (Self::Check, "Check"),
        (Self::Cross, "Close"),
        (Self::Plus, "Add"),
        (Self::Minus, "Remove"),
        (Self::ChevronDown, "Down"),
        (Self::ChevronUp, "Up"),
        (Self::ChevronLeft, "Left"),
        (Self::ChevronRight, "Right"),
        (Self::Undo, "Undo"),
        (Self::Redo, "Redo"),
    ];

    pub fn show(self, ui: &mut Ui, ink: Color32) {
        let (_, rect) = ui.allocate_space(Vec2::splat(20.0));
        self.paint(ui.painter(), rect.center(), ink);
    }

    pub fn paint(self, painter: &Painter, centre: egui::Pos2, ink: Color32) {
        let origin = centre - vec2(10.0, 10.0);
        let at = |(x, y)| pos2(origin.x + x, origin.y + y);
        let stroke = Stroke::new(1.5, ink);
        let path = |points: &[(f32, f32)]| {
            painter.add(Shape::line(
                points.iter().copied().map(at).collect(),
                stroke,
            ));
            for &point in points {
                painter.circle_filled(at(point), 0.75, ink);
            }
        };
        let rect = |a, b, radius| {
            painter.rect_stroke(
                Rect::from_min_max(at(a), at(b)),
                radius,
                stroke,
                egui::StrokeKind::Middle,
            );
        };
        let ring = |centre, r| {
            painter.circle_stroke(at(centre), r, stroke);
        };
        let dot = |centre| {
            painter.circle_filled(at(centre), 0.9, ink);
        };
        match self {
            Self::Home => path(&[
                (2., 9.),
                (10., 2.),
                (18., 9.),
                (16., 9.),
                (16., 17.),
                (12., 17.),
                (12., 12.),
                (8., 12.),
                (8., 17.),
                (4., 17.),
                (4., 9.),
                (2., 9.),
            ]),
            Self::Keyboard => {
                rect((2., 5.), (18., 15.), 2);
                for x in [5., 8., 11., 14.] {
                    dot((x, 8.));
                }
                path(&[(6., 12.), (14., 12.)]);
            }
            Self::Mouse => {
                rect((5., 2.), (15., 18.), 5);
                path(&[(10., 5.), (10., 8.)]);
            }
            Self::Headset => {
                path(&[
                    (3., 11.),
                    (3., 8.),
                    (5., 4.),
                    (8., 2.),
                    (12., 2.),
                    (15., 4.),
                    (17., 8.),
                    (17., 11.),
                ]);
                rect((3., 10.), (7., 16.), 2);
                rect((13., 10.), (17., 16.), 2);
            }
            Self::Microphone => {
                rect((7.5, 2.), (12.5, 12.), 3);
                path(&[
                    (5., 9.),
                    (5., 11.),
                    (7., 14.),
                    (10., 15.),
                    (13., 14.),
                    (15., 11.),
                    (15., 9.),
                ]);
                path(&[(10., 15.), (10., 18.)]);
                path(&[(7., 18.), (13., 18.)]);
            }
            Self::MouseMat => {
                rect((2., 4.), (18., 16.), 3);
                rect((8., 6.), (12., 14.), 2);
                dot((10., 8.));
            }
            Self::Memory => {
                rect((5., 5.), (15., 15.), 2);
                rect((8., 8.), (12., 12.), 1);
                for n in [7., 10., 13.] {
                    path(&[(n, 2.), (n, 5.)]);
                    path(&[(n, 15.), (n, 18.)]);
                    path(&[(2., n), (5., n)]);
                    path(&[(15., n), (18., n)]);
                }
            }
            Self::Profiles => {
                rect((3., 6.), (14., 17.), 2);
                path(&[(6., 3.), (16., 3.), (17., 4.), (17., 14.)]);
                path(&[(6., 10.), (11., 10.)]);
                path(&[(6., 13.), (11., 13.)]);
            }
            Self::Settings => {
                path(&[
                    (8., 2.),
                    (12., 2.),
                    (13., 5.),
                    (16., 5.),
                    (18., 8.),
                    (16., 10.),
                    (18., 12.),
                    (16., 15.),
                    (13., 15.),
                    (12., 18.),
                    (8., 18.),
                    (7., 15.),
                    (4., 15.),
                    (2., 12.),
                    (4., 10.),
                    (2., 8.),
                    (4., 5.),
                    (7., 5.),
                    (8., 2.),
                ]);
                ring((10., 10.), 2.5);
            }
            Self::Light => {
                ring((10., 9.), 3.);
                for (a, b) in [
                    ((10., 2.), (10., 3.)),
                    ((10., 15.), (10., 18.)),
                    ((3., 9.), (4., 9.)),
                    ((16., 9.), (17., 9.)),
                    ((5., 4.), (6., 5.)),
                    ((15., 4.), (14., 5.)),
                    ((5., 14.), (6., 13.)),
                    ((15., 14.), (14., 13.)),
                ] {
                    path(&[a, b]);
                }
            }
            Self::Sound => {
                path(&[
                    (3., 8.),
                    (6., 8.),
                    (10., 4.),
                    (10., 16.),
                    (6., 12.),
                    (3., 12.),
                    (3., 8.),
                ]);
                path(&[(13., 7.), (14., 10.), (13., 13.)]);
                path(&[(16., 5.), (18., 10.), (16., 15.)]);
            }
            Self::Battery => {
                rect((2., 5.), (16., 15.), 2);
                path(&[(18., 8.), (18., 12.)]);
            }
            Self::Plug => {
                path(&[(6., 3.), (6., 7.)]);
                path(&[(14., 3.), (14., 7.)]);
                path(&[(4., 7.), (16., 7.)]);
                path(&[
                    (5., 7.),
                    (5., 11.),
                    (7., 14.),
                    (10., 15.),
                    (13., 14.),
                    (15., 11.),
                    (15., 7.),
                ]);
                path(&[(10., 15.), (10., 18.)]);
            }
            Self::Warning => {
                path(&[(10., 2.5), (18., 17.), (2., 17.), (10., 2.5)]);
                path(&[(10., 8.), (10., 12.)]);
                dot((10., 14.5));
            }
            Self::Info => {
                ring((10., 10.), 7.5);
                dot((10., 6.));
                path(&[(10., 9.), (10., 14.)]);
            }
            Self::Check => path(&[(4., 10.), (8., 14.), (16., 6.)]),
            Self::Cross => {
                path(&[(5., 5.), (15., 15.)]);
                path(&[(15., 5.), (5., 15.)]);
            }
            Self::Plus | Self::Minus => {
                path(&[(4., 10.), (16., 10.)]);
                if matches!(self, Self::Plus) {
                    path(&[(10., 4.), (10., 16.)]);
                }
            }
            Self::ChevronDown => path(&[(5., 8.), (10., 13.), (15., 8.)]),
            Self::ChevronUp => path(&[(5., 12.), (10., 7.), (15., 12.)]),
            Self::ChevronLeft => path(&[(12., 5.), (7., 10.), (12., 15.)]),
            Self::ChevronRight => path(&[(8., 5.), (13., 10.), (8., 15.)]),
            Self::Undo | Self::Redo => {
                let arrow = |points: &[(f32, f32)]| {
                    let points: Vec<_> = points
                        .iter()
                        .map(|&(x, y)| {
                            (
                                if matches!(self, Self::Redo) {
                                    20.0 - x
                                } else {
                                    x
                                },
                                y,
                            )
                        })
                        .collect();
                    path(&points);
                };
                arrow(&[(7., 4.), (3., 8.), (7., 12.)]);
                arrow(&[(3., 8.), (13., 8.), (16., 10.), (17., 13.), (16., 16.)]);
            }
            Self::More => {
                for x in [5., 10., 15.] {
                    dot((x, 10.));
                }
            }
        }
    }
}
