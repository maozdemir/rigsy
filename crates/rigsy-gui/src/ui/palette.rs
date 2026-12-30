use eframe::egui;
use egui::{Color32, Theme, Ui};

#[derive(Clone, Copy)]
pub struct Palette {
    pub ground: Color32,
    pub nav: Color32,
    pub row: Color32,
    pub row_hover: Color32,
    pub line: Color32,
    pub control_line: Color32,
    pub ink: Color32,
    pub ink_soft: Color32,
    pub disabled_ink: Color32,
    pub disabled_line: Color32,
    pub own_fill: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_press: Color32,
    pub on_accent: Color32,
    pub selected: Color32,
    pub focus: Color32,
    pub selection: Color32,
    pub info_fill: Color32,
    pub warn: Color32,
    pub warn_fill: Color32,
    pub bad: Color32,
    pub bad_fill: Color32,
    pub bad_hover: Color32,
    pub bad_press: Color32,
    pub drawing_panel: Color32,
    pub drawing_ink: Color32,
    pub key_fill: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    let [_, r, g, b] = hex.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

impl Palette {
    pub const fn light() -> Self {
        Self {
            ground: rgb(0xf3f3f3),
            nav: rgb(0xeeeeee),
            row: rgb(0xffffff),
            row_hover: rgb(0xf9f9f9),
            line: rgb(0xe3e3e3),
            control_line: rgb(0x818181),
            ink: rgb(0x1b1b1b),
            ink_soft: rgb(0x5c5c5c),
            disabled_ink: rgb(0x777777),
            disabled_line: rgb(0xc4c4c4),
            own_fill: rgb(0xe8f3ff),
            accent: rgb(0x0f6cbd),
            accent_hover: rgb(0x115ea3),
            accent_press: rgb(0x0c4e88),
            on_accent: rgb(0xffffff),
            selected: rgb(0xe4e4e4),
            focus: rgb(0x005fb8),
            selection: rgb(0xc8e2ff),
            info_fill: rgb(0xe7f2fc),
            warn: rgb(0x684600),
            warn_fill: rgb(0xffedc2),
            bad: rgb(0x980f22),
            bad_fill: rgb(0xfde9ec),
            bad_hover: rgb(0xfad7dd),
            bad_press: rgb(0xf5c7d0),
            drawing_panel: rgb(0xe9eaed),
            drawing_ink: rgb(0x24262a),
            key_fill: rgb(0xffffff),
        }
    }

    pub const fn dark() -> Self {
        Self {
            ground: rgb(0x202020),
            nav: rgb(0x1c1c1c),
            row: rgb(0x2b2b2b),
            row_hover: rgb(0x323232),
            line: rgb(0x3a3a3a),
            control_line: rgb(0x9a9a9a),
            ink: rgb(0xffffff),
            ink_soft: rgb(0xc5c5c5),
            disabled_ink: rgb(0xa0a0a0),
            disabled_line: rgb(0x686868),
            own_fill: rgb(0x1a354d),
            accent: rgb(0x60b0f0),
            accent_hover: rgb(0x79bef4),
            accent_press: rgb(0x4a9bd9),
            on_accent: rgb(0x000000),
            selected: rgb(0x333333),
            focus: rgb(0x85c9ff),
            selection: rgb(0x244e72),
            info_fill: rgb(0x172f45),
            warn: rgb(0xffd070),
            warn_fill: rgb(0x422e13),
            bad: rgb(0xffb2bb),
            bad_fill: rgb(0x431e26),
            bad_hover: rgb(0x51242e),
            bad_press: rgb(0x612a35),
            drawing_panel: rgb(0x181818),
            drawing_ink: rgb(0xe5e5e5),
            key_fill: rgb(0x393939),
        }
    }

    pub fn of(ui: &Ui) -> Self {
        match ui.ctx().theme() {
            Theme::Light => Self::light(),
            Theme::Dark => Self::dark(),
        }
    }
}
