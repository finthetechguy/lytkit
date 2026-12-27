//! Pictures of texture files, and their export and replacement.

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use lytkit_convert::{format_name, pixel_format, texture_formats, texture_to_png};
use lytkit_format::{Flavor, Texture, TextureFormat};
use lytkit_session::Session;
use lytkit_texture::{Image, decode_texture};

use crate::fields;
use crate::host::OpenedFile;

/// What the user wants to do with a texture file.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Ask {
    /// Replace it with an image, in another format if one is given.
    Replace(String, Option<TextureFormat>),
    /// Write it to a PNG file.
    Export(OpenedFile),
}

/// The textures that were shown, and the formats chosen for new images.
#[derive(Default)]
pub(crate) struct Textures {
    shown: BTreeMap<String, Shown>,
    formats: BTreeMap<String, TextureFormat>,
}

struct Shown {
    data: Arc<[u8]>,
    picture: Result<Picture, String>,
}

struct Picture {
    handle: TextureHandle,
    texture: Texture,
}

impl Textures {
    /// Shows a texture file, and returns what the user asks for.
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: &Session,
        path: &str,
    ) -> Result<Option<Ask>, String> {
        let data = session.bytes(path).map_err(|error| error.to_string())?;
        let known = self.shown.get(path);
        if known.is_none_or(|shown| !Arc::ptr_eq(&shown.data, &data) && shown.data != data) {
            let picture = load(ui.ctx(), session, path);
            self.shown.insert(path.into(), Shown { data, picture });
        }
        let picture = match &self.shown[path].picture {
            Ok(picture) => picture,
            Err(error) => {
                ui.colored_label(ui.visuals().error_fg_color, error);
                return Ok(None);
            }
        };
        let texture = &picture.texture;
        let format = pixel_format(texture);
        let size = egui::vec2(texture.width.into(), texture.height.into());
        // Small textures are shown larger, in whole steps.
        let room = egui::vec2(ui.available_width().min(256.0), 160.0);
        let fit = (room / size.max(egui::Vec2::splat(1.0))).min_elem();
        let scale = if fit >= 1.0 {
            fit.floor().min(4.0)
        } else {
            fit
        };
        let image = egui::Image::new((picture.handle.id(), size * scale));
        // Black and white textures can both be seen on gray.
        ui.add(image.bg_fill(egui::Color32::from_gray(96)));
        let name = format_name(format).unwrap_or("unknown format");
        ui.label(format!("{} × {}, {name}", texture.width, texture.height));

        let mut ask = None;
        let flavor = match texture.gx2() {
            Some(_) => Flavor::Cafe,
            None => Flavor::Ctr,
        };
        let same = (None, format!("Same format ({name})"));
        let others = texture_formats(flavor).into_iter();
        let others = others.filter(|(_, other)| *other != format);
        let others = others.map(|(name, format)| (Some(format), name.to_string()));
        let options: Vec<_> = std::iter::once(same).chain(others).collect();
        let mut chosen = self.formats.get(path).copied().filter(|f| *f != format);
        ui.horizontal(|ui| {
            ui.label("New images as");
            if fields::choice(ui, &format!("Format of {path}"), &mut chosen, &options) {
                match chosen {
                    Some(format) => self.formats.insert(path.into(), format),
                    None => self.formats.remove(path),
                };
            }
        });
        ui.horizontal(|ui| {
            let replace = ui.button("Replace with PNG…");
            fields::name(&replace, &format!("Replace {path}"));
            if replace.clicked() {
                ask = Some(Ok(Ask::Replace(path.into(), chosen)));
            }
            let export = ui.button("Export PNG…");
            fields::name(&export, &format!("Export {path}"));
            if export.clicked() {
                ask = Some(self.export(path));
            }
        });
        ask.transpose()
    }

    fn export(&self, path: &str) -> Result<Ask, String> {
        let picture = self.shown[path].picture.as_ref();
        let texture = &picture.map_err(String::clone)?.texture;
        let data = texture_to_png(texture).map_err(|error| format!("{path}: {error}"))?;
        let file = path.rsplit('/').next().unwrap_or(path);
        let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
        Ok(Ask::Export(OpenedFile {
            name: format!("{stem}.png"),
            path: None,
            data,
        }))
    }
}

fn load(context: &egui::Context, session: &Session, path: &str) -> Result<Picture, String> {
    let texture = session.texture(path).map_err(|error| error.to_string())?;
    let image = decode_texture(&texture).map_err(|error| format!("{path}: {error}"))?;
    let limit = context.input(|i| i.max_texture_side);
    let handle = context.load_texture(path, shrink(&image, limit), TextureOptions::NEAREST);
    Ok(Picture { handle, texture })
}

/// The image, with pixels left out if it is larger than the graphics system allows.
fn shrink(image: &Image, limit: usize) -> ColorImage {
    let step = image.width.max(image.height).div_ceil(limit).max(1);
    let size = [image.width.div_ceil(step), image.height.div_ceil(step)];
    let mut pixels = Vec::with_capacity(size[0] * size[1] * 4);
    for y in 0..size[1] {
        for x in 0..size[0] {
            pixels.extend(image.pixel(x * step, y * step));
        }
    }
    ColorImage::from_rgba_unmultiplied(size, &pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_images_are_shrunk() {
        let image = Image {
            width: 5,
            height: 2,
            pixels: (0..40).map(|i| if i % 4 == 3 { 255 } else { i }).collect(),
        };
        assert_eq!(shrink(&image, 5).resolution(), [5, 2]);
        let small = shrink(&image, 3);
        assert_eq!(small.resolution(), [3, 1]);
        assert_eq!(small.pixels()[1].b(), image.pixel(2, 0)[2]);
    }
}
