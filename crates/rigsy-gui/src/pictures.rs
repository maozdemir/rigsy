//! Optional pictures from the locally installed NGENUITY assembly.

use std::{
    collections::HashMap,
    io::Cursor,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

use eframe::egui::{self, ColorImage, Rect, TextureHandle, TextureOptions, Ui};
use image::{ImageFormat, ImageReader, Limits};
use rigsy_core::{
    manager::{Device, Status},
    pictures,
    profile::Settings,
};

use crate::{
    stage,
    theme::soft,
    widgets::{row, toggle},
};

pub struct Pictures {
    assembly: Option<PathBuf>,
    demo: bool,
    cache: HashMap<String, Cached>,
    loading: Option<Loading>,
}

struct Cached {
    max_side: u32,
    texture: Option<TextureHandle>,
}

struct Loading {
    name: String,
    max_side: u32,
    result: Receiver<Option<ColorImage>>,
}

impl Pictures {
    pub fn new(demo: bool) -> Self {
        Self {
            assembly: (!demo).then(pictures::installed_assembly).flatten(),
            demo,
            cache: HashMap::new(),
            loading: None,
        }
    }

    pub fn unavailable_reason(&self) -> Option<&'static str> {
        self.assembly.is_none().then_some(if self.demo {
            "Pictures are unavailable in demo mode."
        } else {
            "NGENUITY was not found on this PC."
        })
    }

    pub fn colour_choice(&self, ui: &mut Ui, d: &Device, settings: &mut Settings) {
        if !settings.device_pictures || self.assembly.is_none() || d.simulated {
            return;
        }
        let Some(set) = pictures::for_model(d.model.slug) else {
            return;
        };
        if set.colours.len() < 2 {
            return;
        }
        let current = settings
            .picture_colours
            .get(&d.id)
            .copied()
            .filter(|c| set.colours.contains(c));
        let mut choice = current;
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(22, 6))
            .show(ui, |ui| {
                row(ui, "Picture colour", |ui| {
                    egui::ComboBox::from_id_salt(("picture colour", &d.id))
                        .selected_text(choice.map_or("Automatic", |c| c.label()))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut choice, None, "Automatic");
                            for &colour in set.colours {
                                ui.selectable_value(&mut choice, Some(colour), colour.label());
                            }
                        });
                });
            });
        if choice != current {
            if let Some(colour) = choice {
                settings.picture_colours.insert(d.id.clone(), colour);
            } else {
                settings.picture_colours.remove(&d.id);
            }
        }
    }

    pub fn texture(
        &mut self,
        ui: &Ui,
        d: &Device,
        status: &Status,
        settings: &Settings,
        area: Rect,
    ) -> Option<&TextureHandle> {
        if !settings.device_pictures {
            // Turning pictures on again is a way to retry one that failed.
            self.cache.retain(|_, entry| entry.texture.is_some());
            return None;
        }
        if d.simulated || self.assembly.is_none() {
            return None;
        }
        let set = pictures::for_model(d.model.slug)?;
        let name = set.path(
            settings.picture_colours.get(&d.id).copied(),
            status.shell_colour,
        );
        let size = stage::body_size(d.model.layout(), area);
        let pixels = size.x.max(size.y) * ui.ctx().pixels_per_point();
        let max_side = (pixels.ceil() as u32).clamp(128, 1024).next_power_of_two();
        self.receive(ui.ctx());

        let settled = self
            .cache
            .get(&name)
            .is_some_and(|entry| entry.max_side >= max_side || entry.texture.is_none());
        if !settled && self.loading.is_none() {
            let assembly = self.assembly.clone()?;
            self.start(ui.ctx(), assembly, name.clone(), max_side);
        }
        // Keep showing a smaller picture while a larger one loads.
        self.cache.get(&name)?.texture.as_ref()
    }

    /// Remembers a finished load. A failed one keeps the picture already there.
    fn store(&mut self, name: String, max_side: u32, texture: Option<TextureHandle>) {
        let entry = self.cache.entry(name).or_insert(Cached { max_side, texture: None });
        entry.max_side = entry.max_side.max(max_side);
        if texture.is_some() {
            *entry = Cached { max_side, texture };
        }
    }

    fn start(&mut self, ctx: &egui::Context, assembly: PathBuf, name: String, max_side: u32) {
        let (send, result) = mpsc::channel();
        let ctx = ctx.clone();
        let resource = name.clone();
        let worker = thread::Builder::new()
            .name("device picture".into())
            .spawn(move || {
                let image = load_picture(&assembly, &resource, max_side);
                let _ = send.send(image);
                ctx.request_repaint();
            });
        if worker.is_ok() {
            self.loading = Some(Loading {
                name,
                max_side,
                result,
            });
        } else {
            self.store(name, max_side, None);
        }
    }

    fn receive(&mut self, ctx: &egui::Context) {
        let Some(pending) = &self.loading else { return };
        let image = match pending.result.try_recv() {
            Ok(image) => image,
            Err(TryRecvError::Disconnected) => None,
            Err(TryRecvError::Empty) => return,
        };
        if let Some(Loading { name, max_side, .. }) = self.loading.take() {
            let texture = image.map(|image| ctx.load_texture(&name, image, TextureOptions::LINEAR));
            self.store(name, max_side, texture);
        }
    }
}

pub fn show_toggle(ui: &mut Ui, settings: &mut Settings, reason: Option<&str>) {
    ui.add_enabled_ui(reason.is_none(), |ui| {
        toggle(
            ui,
            &mut settings.device_pictures,
            "Show pictures from the NGENUITY installed on this PC",
        );
    });
    if let Some(reason) = reason {
        ui.label(soft(reason));
    }
}

fn load_picture(assembly: &Path, name: &str, max_side: u32) -> Option<ColorImage> {
    let bytes = pictures::read_picture(assembly, name).ok()?;
    decode_picture(&bytes, max_side)
}

fn decode_picture(bytes: &[u8], max_side: u32) -> Option<ColorImage> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(80 * 1024 * 1024);
    reader.limits(limits);
    let mut image = reader.decode().ok()?;
    if image.width().max(image.height()) > max_side {
        image = image.thumbnail(max_side, max_side);
    }
    let rgba = image.into_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, RgbaImage};

    #[test]
    fn decoding_scales_to_fit_and_keeps_alpha() {
        let mut png = Cursor::new(Vec::new());
        let rgba = RgbaImage::from_pixel(16, 8, image::Rgba([255, 0, 0, 128]));
        DynamicImage::ImageRgba8(rgba)
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        let bytes = png.into_inner();
        let scaled = decode_picture(&bytes, 4).unwrap();
        assert_eq!(scaled.resolution(), [4, 2]);
        assert_eq!(scaled.pixels()[0].a(), 128);
        assert_eq!(decode_picture(&bytes, 32).unwrap().resolution(), [16, 8]);
        assert!(decode_picture(&bytes[..20], 4).is_none());
    }

    #[test]
    fn a_failed_larger_load_keeps_the_picture() {
        let ctx = egui::Context::default();
        let image = ColorImage::from_rgba_unmultiplied([1, 1], &[1, 2, 3, 255]);
        let texture = ctx.load_texture("p", image, TextureOptions::LINEAR);
        let mut pictures = Pictures::new(true);
        pictures.store("p".into(), 256, Some(texture));
        pictures.store("p".into(), 512, None);
        assert!(pictures.cache["p"].texture.is_some());
        assert_eq!(pictures.cache["p"].max_side, 512);
        drop(pictures);
        ctx.tex_manager().write().take_delta().clear();
    }

    #[test]
    fn demo_does_not_use_an_installation() {
        let pictures = Pictures::new(true);
        assert!(pictures.assembly.is_none());
        assert!(pictures.loading.is_none());
        assert!(pictures.cache.is_empty());
    }
}
