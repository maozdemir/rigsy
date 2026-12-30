//! Where each LED sits, and which hardware slot drives it.
//!
//! Positions are in key units (one letter key = 1.0), origin top-left. Effects
//! and the on-screen device drawing both work from the same geometry.

use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Key,
    /// A segment of a light bar or underglow strip.
    Strip,
    /// A round or logo-like light.
    Spot,
}

#[derive(Clone, Debug)]
pub struct Led {
    /// Stable name used in saved profiles.
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Index in the hardware colour buffer.
    pub slot: usize,
    pub shape: Shape,
}

impl Led {
    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    Keyboard,
    Mouse,
    Mat,
    Microphone,
    Headset,
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub body: Body,
    pub width: f32,
    pub height: f32,
    pub leds: Vec<Led>,
}

impl Layout {
    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.leds.iter().position(|l| l.name.eq_ignore_ascii_case(name))
    }
}

/// Parses rows of `Name:slot` or `Name:slot:width` tokens; `_` or `_1.5` is a
/// gap. Rows after the first sit 1.25 units down when `fn_gap` is set.
fn keyboard(rows: &[&str], fn_gap: bool) -> Layout {
    let mut leds = Vec::new();
    let (mut width, mut y) = (0.0f32, 0.0f32);
    for (r, row) in rows.iter().enumerate() {
        let mut x = 0.0;
        for tok in row.split_whitespace() {
            if let Some(gap) = tok.strip_prefix('_') {
                x += if gap.is_empty() { 1.0 } else { gap.parse().expect("gap width") };
                continue;
            }
            let mut it = tok.split('|');
            let name = it.next().expect("key name");
            let slot = it.next().expect("key slot").parse().expect("slot number");
            let w: f32 = it.next().map_or(1.0, |w| w.parse().expect("key width"));
            // The numpad's + and Enter span two rows.
            let h = if matches!(name, "Num+" | "NumEnter") { 2.0 } else { 1.0 };
            leds.push(Led { name: name.into(), x, y, w, h, slot, shape: Shape::Key });
            x += w;
        }
        width = width.max(x);
        y += if r == 0 && fn_gap { 1.25 } else { 1.0 };
    }
    Layout { body: Body::Keyboard, width, height: y, leds }
}

static ORIGINS: LazyLock<Layout> = LazyLock::new(|| {
    keyboard(
        &[
            "Esc|0 _ F1|12 F2|18 F3|24 F4|30 _0.5 F5|36 F6|42 F7|48 F8|54 _0.5 F9|60 F10|66 F11|72 F12|78 _0.25 PrtSc|84 ScrLk|90 Pause|96",
            "`|1 1|7 2|13 3|19 4|25 5|31 6|37 7|43 8|49 9|55 0|61 -|67 =|73 Backspace|79|2 _0.25 Ins|85 Home|91 PgUp|97 _0.25 NumLk|103 Num/|109 Num*|115 Num-|121",
            "Tab|2|1.5 Q|8 W|14 E|20 R|26 T|32 Y|38 U|44 I|50 O|56 P|62 [|68 ]|74 \\|80|1.5 _0.25 Del|86 End|92 PgDn|98 _0.25 Num7|104 Num8|110 Num9|116 Num+|122",
            "Caps|3|1.75 A|9 S|15 D|21 F|27 G|33 H|39 J|45 K|51 L|57 ;|63 '|69 Enter|81|2.25 _3.5 Num4|105 Num5|111 Num6|117",
            "LShift|4|2.25 Z|10 X|16 C|22 V|28 B|34 N|40 M|46 ,|52 .|58 /|64 RShift|82|2.75 _1.25 Up|94 _1.25 Num1|106 Num2|112 Num3|118 NumEnter|125",
            "LCtrl|5|1.25 LWin|11|1.25 LAlt|17|1.25 Space|35|6.25 RAlt|53|1.25 Fn|65|1.25 Menu|77|1.25 RCtrl|83|1.25 _0.25 Left|89 Down|95 Right|101 _0.25 Num0|107|2 Num.|119",
        ],
        true,
    )
});

static ELITE2: LazyLock<Layout> = LazyLock::new(|| {
    let mut l = keyboard(
        &[
            "Esc|0 _ F1|12 F2|18 F3|24 F4|30 _0.5 F5|36 F6|42 F7|48 F8|54 _0.5 F9|60 F10|66 F11|72 F12|78 _0.25 PrtSc|84 ScrLk|90 Pause|96 _0.25 MediaPrev|120 MediaPlay|123 MediaNext|124 MediaMute|114",
            "`|1 1|7 2|13 3|19 4|25 5|31 6|37 7|43 8|49 9|55 0|61 -|67 =|73 Backspace|79|2 _0.25 Ins|85 Home|91 PgUp|97 _0.25 NumLk|103 Num/|109 Num*|115 Num-|121",
            "Tab|2|1.5 Q|8 W|14 E|20 R|26 T|32 Y|38 U|44 I|50 O|56 P|62 [|68 ]|74 \\|80|1.5 _0.25 Del|86 End|92 PgDn|98 _0.25 Num7|104 Num8|110 Num9|116 Num+|122",
            "Caps|3|1.75 A|9 S|15 D|21 F|27 G|33 H|39 J|45 K|51 L|57 ;|63 '|69 Enter|81|2.25 _3.5 Num4|105 Num5|111 Num6|117",
            "LShift|4|2.25 Z|10 X|16 C|22 V|28 B|34 N|40 M|46 ,|52 .|58 /|64 RShift|82|2.75 _1.25 Up|94 _1.25 Num1|106 Num2|112 Num3|118 NumEnter|125",
            "LCtrl|5|1.25 LWin|11|1.25 LAlt|17|1.25 Space|35|6.25 RAlt|53|1.25 RWin|65|1.25 Menu|59|1.25 RCtrl|83|1.25 _0.25 Left|89 Down|95 Right|101 _0.25 Num0|107|2 Num.|119",
        ],
        true,
    );
    // An 18-segment light bar runs above the function row.
    for led in &mut l.leds {
        led.y += 0.6;
    }
    l.height += 0.6;
    let w = l.width / 18.0;
    for i in 0..18 {
        l.leds.push(Led {
            name: format!("Bar{}", i + 1),
            x: i as f32 * w,
            y: 0.0,
            w,
            h: 0.35,
            slot: 126 + i,
            shape: Shape::Strip,
        });
    }
    l
});

static ORIGINS_CORE: LazyLock<Layout> = LazyLock::new(|| {
    keyboard(
        &[
            "Esc|0 _ F1|1 F2|2 F3|3 F4|4 _0.5 F5|5 F6|6 F7|7 F8|48 _0.5 F9|49 F10|50 F11|51 F12|52 _0.25 PrtSc|53 ScrLk|54 Pause|55",
            "`|8 1|9 2|10 3|11 4|12 5|13 6|14 7|15 8|16 9|56 0|57 -|58 =|59 Backspace|60|2 _0.25 Ins|61 Home|62 PgUp|63",
            "Tab|17|1.5 Q|18 W|19 E|20 R|21 T|22 Y|23 U|24 I|64 O|65 P|66 [|67 ]|68 \\|69|1.5 _0.25 Del|70 End|71 PgDn|72",
            "Caps|25|1.75 A|26 S|27 D|28 F|29 G|30 H|31 J|32 K|73 L|74 ;|75 '|76 Enter|78|2.25",
            "LShift|33|2.25 Z|35 X|36 C|37 V|38 B|39 N|40 M|79 ,|80 .|81 /|82 RShift|84|2.75 _1.25 Up|85",
            "LCtrl|41|1.25 LWin|42|1.25 LAlt|43|1.25 Space|45|6.25 RAlt|86|1.25 Fn|87|1.25 Menu|88|1.25 RCtrl|89|1.25 _0.25 Left|90 Down|91 Right|92",
        ],
        true,
    )
});

static ORIGINS_60: LazyLock<Layout> = LazyLock::new(|| {
    keyboard(
        &[
            "Esc|1 1|2 2|3 3|4 4|5 5|6 6|7 7|8 8|9 9|10 0|11 -|12 =|13 Backspace|15|2",
            "Tab|16|1.5 Q|17 W|18 E|19 R|20 T|21 Y|22 U|23 I|24 O|25 P|26 [|27 ]|28 \\|29|1.5",
            "Caps|30|1.75 A|31 S|32 D|33 F|34 G|35 H|36 J|37 K|38 L|39 ;|40 '|41 Enter|43|2.25",
            "LShift|44|2.25 Z|46 X|47 C|48 V|49 B|50 N|51 M|52 ,|53 .|54 /|55 RShift|57|2.75",
            "LCtrl|58|1.25 LWin|59|1.25 LAlt|60|1.25 SpaceL|61|2 Space|62|2.25 SpaceR|63|2 RAlt|64|1.25 Menu|65|1.25 RCtrl|66|1.25 Fn|70|1.25",
        ],
        false,
    )
});

static ORIGINS_65: LazyLock<Layout> = LazyLock::new(|| {
    keyboard(
        &[
            "Esc|1 1|2 2|3 3|4 4|5 5|6 6|7 7|8 8|9 9|10 0|11 -|12 =|13 Backspace|15|2 Home|69",
            "Tab|16|1.5 Q|17 W|18 E|19 R|20 T|21 Y|22 U|23 I|24 O|25 P|26 [|27 ]|28 \\|29|1.5 Del|70",
            "Caps|30|1.75 A|31 S|32 D|33 F|34 G|35 H|36 J|37 K|38 L|39 ;|40 '|41 Enter|43|2.25 PgUp|71",
            "LShift|44|2.25 Z|46 X|47 C|48 V|49 B|50 N|51 M|52 ,|53 .|54 /|55 RShift|57|1.75 Up|73 PgDn|72",
            "LCtrl|58|1.25 LWin|59|1.25 LAlt|60|1.25 SpaceL|61|2 Space|62|2.25 SpaceR|63|2 RAlt|64|1.5 Fn|68|1.5 Left|74 Down|75 Right|76",
        ],
        false,
    )
});

fn spot(name: &str, x: f32, y: f32, w: f32, h: f32, slot: usize, shape: Shape) -> Led {
    Led { name: name.into(), x, y, w, h, slot, shape }
}

fn mouse(leds: Vec<Led>) -> Layout {
    Layout { body: Body::Mouse, width: 6.0, height: 10.0, leds }
}

static MOUSE_LOGO: LazyLock<Layout> =
    LazyLock::new(|| mouse(vec![spot("Logo", 2.3, 6.6, 1.4, 1.4, 0, Shape::Spot)]));
static MOUSE_WHEEL: LazyLock<Layout> =
    LazyLock::new(|| mouse(vec![spot("Wheel", 2.7, 1.5, 0.6, 1.7, 0, Shape::Spot)]));
static MOUSE_LOGO_WHEEL: LazyLock<Layout> = LazyLock::new(|| {
    mouse(vec![
        spot("Logo", 2.3, 6.6, 1.4, 1.4, 0, Shape::Spot),
        spot("Wheel", 2.7, 1.5, 0.6, 1.7, 1, Shape::Spot),
    ])
});
static MOUSE_SURGE: LazyLock<Layout> = LazyLock::new(|| {
    // 32 segments run round the shell, with the logo on the palm rest.
    let mut leds: Vec<Led> = (0..32)
        .map(|i| {
            let a = std::f32::consts::TAU * (i as f32 + 0.5) / 32.0 - std::f32::consts::FRAC_PI_2;
            let (x, y) = (3.0 + 2.75 * a.cos(), 5.0 + 4.7 * a.sin());
            spot(&format!("Ring{}", i + 1), x - 0.22, y - 0.22, 0.44, 0.44, i, Shape::Strip)
        })
        .collect();
    leds.push(spot("Logo", 2.3, 6.6, 1.4, 1.4, 32, Shape::Spot));
    mouse(leds)
});

fn mat(leds: Vec<Led>) -> Layout {
    Layout { body: Body::Mat, width: 20.0, height: 9.0, leds }
}

static MAT_TWO_ZONE: LazyLock<Layout> = LazyLock::new(|| {
    mat(vec![
        spot("Left", 0.0, 0.0, 10.0, 0.4, 0, Shape::Strip),
        spot("Right", 10.0, 0.0, 10.0, 0.4, 1, Shape::Strip),
    ])
});
static MAT_TWENTY: LazyLock<Layout> = LazyLock::new(|| {
    // 15 underglow LEDs along the sides and front, 5 in the rear strip.
    let mut leds = Vec::new();
    for i in 0..15 {
        let (x, y, w, h) = match i {
            0..=3 => (0.0, 0.4 + i as f32 * 2.05, 0.4, 2.05),
            4..=10 => (0.4 + (i - 4) as f32 * 2.743, 8.6, 2.743, 0.4),
            _ => (19.6, 0.4 + (14 - i) as f32 * 2.05, 0.4, 2.05),
        };
        leds.push(spot(&format!("Edge{}", i + 1), x, y, w, h, i, Shape::Strip));
    }
    for i in 0..5 {
        leds.push(spot(&format!("Rear{}", i + 1), i as f32 * 4.0, 0.0, 4.0, 0.4, 15 + i, Shape::Strip));
    }
    mat(leds)
});

static MICROPHONE: LazyLock<Layout> = LazyLock::new(|| Layout {
    body: Body::Microphone,
    width: 4.0,
    height: 10.0,
    leds: vec![
        spot("Upper", 0.8, 0.9, 2.4, 2.9, 0, Shape::Spot),
        spot("Lower", 0.8, 3.9, 2.4, 2.9, 1, Shape::Spot),
    ],
});

static AUDIO_MICROPHONE: LazyLock<Layout> =
    LazyLock::new(|| Layout { body: Body::Microphone, width: 5.0, height: 9.0, leds: Vec::new() });

static HEADSET: LazyLock<Layout> =
    LazyLock::new(|| Layout { body: Body::Headset, width: 10.0, height: 9.0, leds: Vec::new() });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutId {
    PlainMouse,
    Origins,
    Elite2,
    OriginsCore,
    Origins60,
    Origins65,
    MouseLogo,
    MouseWheel,
    MouseLogoWheel,
    MouseSurge,
    MatTwoZone,
    MatTwenty,
    Microphone,
    Headset,
    AudioMicrophone,
}

static PLAIN_MOUSE: LazyLock<Layout> =
    LazyLock::new(|| Layout { body: Body::Mouse, width: 6.0, height: 11.0, leds: Vec::new() });

impl LayoutId {
    pub fn get(self) -> &'static Layout {
        match self {
            LayoutId::PlainMouse => &PLAIN_MOUSE,
            LayoutId::Origins => &ORIGINS,
            LayoutId::Elite2 => &ELITE2,
            LayoutId::OriginsCore => &ORIGINS_CORE,
            LayoutId::Origins60 => &ORIGINS_60,
            LayoutId::Origins65 => &ORIGINS_65,
            LayoutId::MouseLogo => &MOUSE_LOGO,
            LayoutId::MouseWheel => &MOUSE_WHEEL,
            LayoutId::MouseLogoWheel => &MOUSE_LOGO_WHEEL,
            LayoutId::MouseSurge => &MOUSE_SURGE,
            LayoutId::MatTwoZone => &MAT_TWO_ZONE,
            LayoutId::MatTwenty => &MAT_TWENTY,
            LayoutId::Microphone => &MICROPHONE,
            LayoutId::AudioMicrophone => &AUDIO_MICROPHONE,
            LayoutId::Headset => &HEADSET,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn slots_and_names_are_unique_and_keys_do_not_overlap() {
        use LayoutId::*;
        for id in [
            Origins, Elite2, OriginsCore, Origins60, Origins65, MouseLogo, MouseWheel,
            MouseLogoWheel, MouseSurge, MatTwoZone, MatTwenty, Microphone, Headset, AudioMicrophone,
        ] {
            let l = id.get();
            let slots: HashSet<_> = l.leds.iter().map(|x| x.slot).collect();
            let names: HashSet<_> = l.leds.iter().map(|x| x.name.to_lowercase()).collect();
            assert_eq!(slots.len(), l.leds.len(), "{id:?} reuses a slot");
            assert_eq!(names.len(), l.leds.len(), "{id:?} reuses a name");
            let keys: Vec<_> = l.leds.iter().filter(|k| k.shape == Shape::Key).collect();
            for (i, a) in keys.iter().enumerate() {
                assert!(a.x + a.w <= l.width + 0.01 && a.y + a.h <= l.height + 0.01, "{id:?} {}", a.name);
                for b in &keys[i + 1..] {
                    let hit = a.x + a.w > b.x + 0.01
                        && b.x + b.w > a.x + 0.01
                        && a.y + a.h > b.y + 0.01
                        && b.y + b.h > a.y + 0.01;
                    assert!(!hit, "{id:?}: {} overlaps {}", a.name, b.name);
                }
            }
        }
    }

    #[test]
    fn key_counts_match_the_hardware() {
        assert_eq!(ORIGINS.leds.len(), 104);
        assert_eq!(ORIGINS_CORE.leds.len(), 87);
        assert_eq!(ORIGINS_60.leds.len(), 63);
        assert_eq!(ORIGINS_65.leds.len(), 69);
        assert_eq!(ELITE2.leds.len(), 104 + 4 + 18);
    }
}
