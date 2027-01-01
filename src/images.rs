//! Images des fiches : conversion, chargement en arrière-plan et affichage.

use crate::lang::tr;
use crate::markdown::{self, Doc};
use crate::store::{Picture, Store};
use crate::theme::{self, icon};
use eframe::egui::{
    self, Align2, Color32, ColorImage, Galley, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions,
    Vec2, vec2,
};
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage, metadata::Orientation};
use std::collections::HashMap;
use std::io::Cursor;
use std::ops::Range;
use std::sync::mpsc::{Receiver, Sender, channel};

/// Côté le plus long d'une image enregistrée ; les cartes graphiques ont une limite.
const MAX_SIDE: u32 = 4096;
/// Au-delà, une image sans transparence passe en JPEG.
const LARGE: usize = 1024 * 1024;
const MAX_HEIGHT: f32 = 420.0;
const GAP: f32 = 8.0;
/// Images gardées en mémoire.
const KEPT: usize = 24;

/// Enregistre des pixels RVBA au plus juste.
pub fn encode(width: u32, height: u32, rgba: Vec<u8>) -> Option<Picture> {
    compress(RgbaImage::from_raw(width, height, rgba)?.into())
}

fn compress(mut image: DynamicImage) -> Option<Picture> {
    if image.width() == 0 || image.height() == 0 {
        return None;
    }
    if image.width().max(image.height()) > MAX_SIDE {
        image = image.resize(MAX_SIDE, MAX_SIDE, image::imageops::FilterType::Triangle);
    }
    let rgba = image.to_rgba8();
    let opaque = rgba.pixels().all(|p| p.0[3] == 255);
    if opaque {
        image = image.to_rgb8().into();
    }
    let mut data = Vec::new();
    image.write_to(&mut Cursor::new(&mut data), image::ImageFormat::Png).ok()?;
    if opaque && data.len() > LARGE {
        let mut jpeg = Vec::new();
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 88);
        if image.write_with_encoder(encoder).is_ok() && jpeg.len() < data.len() {
            data = jpeg;
        }
    }
    Some(Picture { data, width: image.width(), height: image.height() })
}

/// Lit un fichier image. Un PNG ou un JPEG raisonnable est gardé tel quel.
pub fn read(data: &[u8]) -> Option<Picture> {
    let reader = ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?;
    let usual = matches!(reader.format(), Some(image::ImageFormat::Png | image::ImageFormat::Jpeg));
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    let (width, height) = (image.width(), image.height());
    if usual && orientation == Orientation::NoTransforms && width.max(height) <= MAX_SIDE && data.len() <= 4 * LARGE {
        return Some(Picture { data: data.to_owned(), width, height });
    }
    image.apply_orientation(orientation);
    compress(image)
}

fn decode(data: &[u8]) -> Option<ColorImage> {
    let image = image::load_from_memory(data).ok()?.to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([image.width() as usize, image.height() as usize], image.as_raw()))
}

enum Texture {
    Loading,
    Ready(TextureHandle),
    Broken,
}

pub struct Images {
    sizes: HashMap<i64, (u32, u32)>,
    textures: HashMap<i64, Texture>,
    sender: Sender<(i64, Option<ColorImage>)>,
    receiver: Receiver<(i64, Option<ColorImage>)>,
    /// Image agrandie sur toute la fenêtre.
    pub zoomed: Option<i64>,
}

impl Images {
    pub fn new(store: &Store) -> Self {
        let (sender, receiver) = channel();
        let sizes = store.image_sizes().unwrap_or_default().into_iter().collect();
        Self { sizes, textures: HashMap::new(), sender, receiver, zoomed: None }
    }

    /// Enregistre l'image et renvoie son numéro.
    pub fn add(&mut self, store: &Store, picture: &Picture) -> rusqlite::Result<i64> {
        let id = store.add_image(picture)?;
        self.sizes.insert(id, (picture.width, picture.height));
        Ok(id)
    }

    /// Après un import.
    pub fn reload_sizes(&mut self, store: &Store) {
        self.sizes.extend(store.image_sizes().unwrap_or_default());
    }

    /// Taille à l'écran : réelle, ou réduite pour tenir dans la fiche.
    fn shown(&self, id: i64, width: f32, scale: f32) -> Vec2 {
        let Some(&(w, h)) = self.sizes.get(&id) else { return vec2(width.min(220.0), 48.0) };
        let size = vec2(w as f32, h as f32) / scale;
        size * (width / size.x).min(MAX_HEIGHT / size.y).min(1.0)
    }

    /// Hauteur à réserver dans le texte.
    pub fn line_height(&self, id: i64, width: f32, scale: f32) -> f32 {
        (self.shown(id, width, scale).y + 2.0 * GAP).max(26.0)
    }

    fn texture(&mut self, ctx: &egui::Context, store: &Store, id: i64) -> Option<TextureHandle> {
        for (id, image) in self.receiver.try_iter() {
            let load = |i| ctx.load_texture(format!("image-{id}"), i, TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)));
            self.textures.insert(id, image.map_or(Texture::Broken, |i| Texture::Ready(load(i))));
        }
        if let Some(known) = self.textures.get(&id) {
            return if let Texture::Ready(t) = known { Some(t.clone()) } else { None };
        }
        if self.textures.len() >= KEPT {
            self.textures.clear();
        }
        let Some(picture) = store.image(id).ok().flatten() else {
            self.textures.insert(id, Texture::Broken);
            return None;
        };
        self.textures.insert(id, Texture::Loading);
        let (sender, ctx) = (self.sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = sender.send((id, decode(&picture.data)));
            ctx.request_repaint();
        });
        None
    }

    /// Dessine les images par-dessus la place réservée par `markdown::layout`.
    /// Un clic agrandit ; renvoie la ligne à retirer si la corbeille est cliquée.
    #[expect(clippy::too_many_arguments)]
    pub fn paint(
        &mut self,
        ui: &mut egui::Ui,
        store: &Store,
        text: &str,
        doc: &Doc,
        galley: &Galley,
        origin: Pos2,
        width: f32,
        editable: bool,
    ) -> Option<Range<usize>> {
        let mut removed = None;
        for (i, (line, id)) in doc.images.iter().enumerate() {
            let size = self.shown(*id, width, ui.ctx().pixels_per_point());
            let top = markdown::position(text, line.start, galley, origin).center().y - size.y / 2.0;
            let rect = Rect::from_min_size(Pos2::new(origin.x, top), size);
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let texture = self.texture(ui.ctx(), store, *id);
            if let Some(texture) = &texture {
                egui::Image::new(texture).corner_radius(8).paint_at(ui, rect);
            } else {
                ui.painter().rect_filled(rect, 8.0, theme::SOFT);
                if matches!(self.textures.get(id), Some(Texture::Broken)) {
                    let center = rect.center();
                    ui.painter().text(center, Align2::CENTER_CENTER, tr("Image not found", "Image introuvable"), theme::body(14.0), theme::MUTED);
                }
            }
            ui.painter().rect_stroke(rect, 8.0, Stroke::new(1.0, theme::shade(0.12)), StrokeKind::Inside);
            let response = ui.interact(rect, ui.scope_id().with(("image", i)), Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Enlarge image", "Agrandir l'image")));
            theme::focus_ring(ui, &response, rect);
            if texture.is_some() && response.clicked() {
                self.zoomed = Some(*id);
            }
            let trash = Rect::from_min_size(rect.right_top() + vec2(-42.0, 6.0), vec2(36.0, 36.0));
            if editable && (ui.rect_contains_pointer(rect) || response.has_focus()) {
                ui.painter().rect_filled(trash, 8.0, theme::PAPER);
                let button = egui::UiBuilder::new().max_rect(trash);
                let clicked = ui.scope_builder(button, |ui| {
                    theme::icon_button(ui, icon::DELETE, tr("Remove image", "Retirer l'image"), theme::TEXT, false).clicked()
                });
                if clicked.inner {
                    removed = Some(line.clone());
                }
            }
            response.on_hover_cursor(egui::CursorIcon::ZoomIn);
        }
        removed
    }

    /// Image agrandie, par-dessus tout ; un clic la referme.
    pub fn zoom(&mut self, ctx: &egui::Context, store: &Store) {
        let Some(id) = self.zoomed else { return };
        let Some(texture) = self.texture(ctx, store, id) else { return };
        let all = ctx.content_rect();
        let area = egui::Area::new(egui::Id::unique("image-agrandie")).order(egui::Order::Foreground).fixed_pos(all.min);
        area.show(ctx, |ui| {
            let response = ui.allocate_rect(all, Sense::click()).on_hover_cursor(egui::CursorIcon::ZoomOut);
            ui.painter().rect_filled(all, 0.0, theme::INK.gamma_multiply(0.9));
            let room = all.shrink(28.0).size();
            let size = texture.resolution_vec2() / ctx.pixels_per_point();
            let size = size * (room.x / size.x).min(room.y / size.y).min(1.0);
            let rect = Rect::from_center_size(all.center(), size);
            ui.painter().rect_filled(rect, 0.0, Color32::WHITE);
            egui::Image::new(&texture).paint_at(ui, rect);
            if response.clicked() {
                self.zoomed = None;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_compressed_and_read_back() {
        let p = encode(2, 1, vec![9, 8, 7, 255, 1, 2, 3, 0]).unwrap();
        assert_eq!((p.width, p.height), (2, 1));
        assert_eq!(read(&p.data).as_ref(), Some(&p));
        assert_eq!(decode(&p.data).unwrap().resolution(), [2, 1]);
        assert!(encode(0, 0, vec![]).is_none() && encode(2, 2, vec![0]).is_none() && read(b"texte").is_none());
    }

    #[test]
    fn large_pictures_are_reduced() {
        // Du bruit : le pire cas pour un PNG.
        let mut seed = 1u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        };
        let pixels = (0..5000 * 300).flat_map(|_| [noise(), noise(), noise(), 255]).collect();
        let p = encode(5000, 300, pixels).unwrap();
        assert_eq!((p.width, p.height), (4096, 246));
        assert!(p.data.starts_with(&[0xFF, 0xD8]) && decode(&p.data).is_some());
    }
}
