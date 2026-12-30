use eframe::egui;
use std::sync::Arc;

use egui::{Context, FontData, FontDefinitions, FontFamily, FontId, RichText, Style, TextStyle};

pub const PAGE_TITLE: f32 = 28.0;
pub const SECTION: f32 = 15.0;
pub const BODY: f32 = 15.0;
pub const SECONDARY: f32 = 13.5;
pub const LARGE_VALUE: f32 = 20.0;

fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn strong(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(semibold(size))
}

pub fn apply(style: &mut Style) {
    style.text_styles = [
        (TextStyle::Heading, semibold(PAGE_TITLE)),
        (TextStyle::Body, FontId::proportional(BODY)),
        (TextStyle::Button, FontId::proportional(BODY)),
        (TextStyle::Small, FontId::proportional(SECONDARY)),
        (TextStyle::Monospace, FontId::monospace(BODY)),
    ]
    .into();
}

pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let preferred = windows_fonts();
    let [regular, bold] = preferred.unwrap_or_else(|| {
        [
            FontData::from_static(include_bytes!("../../assets/fonts/Barlow-Regular.ttf")),
            FontData::from_static(include_bytes!("../../assets/fonts/Barlow-SemiBold.ttf")),
        ]
    });
    for (name, family, data) in [
        ("rigsy-regular", FontFamily::Proportional, regular),
        ("rigsy-semibold", FontFamily::Name("semibold".into()), bold),
        (
            "rigsy-medium",
            FontFamily::Name("medium".into()),
            FontData::from_static(include_bytes!("../../assets/fonts/Barlow-Medium.ttf")),
        ),
        (
            "rigsy-condensed",
            FontFamily::Name("condensed".into()),
            FontData::from_static(include_bytes!(
                "../../assets/fonts/BarlowSemiCondensed-Medium.ttf"
            )),
        ),
    ] {
        fonts.font_data.insert(name.into(), Arc::new(data));
        let mut chain = vec![name.into()];
        chain.extend(fallback.iter().cloned());
        fonts.families.insert(family, chain);
    }
    ctx.set_fonts(fonts);
}

#[cfg(windows)]
fn windows_fonts() -> Option<[FontData; 2]> {
    let folder = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
    let regular = std::fs::read(folder.join("segoeui.ttf")).ok()?;
    let bold = std::fs::read(folder.join("seguisb.ttf")).ok()?;
    Some([FontData::from_owned(regular), FontData::from_owned(bold)])
}

#[cfg(not(windows))]
fn windows_fonts() -> Option<[FontData; 2]> {
    None
}
