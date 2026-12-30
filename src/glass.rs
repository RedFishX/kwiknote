//! Verre dépoli : une image livrée avec l'app, déjà floutée, sous un voile clair.

use crate::theme;
use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, TextureOptions, pos2, vec2};

const IMAGE: &[u8] = include_bytes!("../assets/fond.png");
/// Opacité du voile : assez pour lire le texte partout sur l'image.
const VEIL: f32 = 0.62;

fn load() -> image::ImageResult<ColorImage> {
    let image = image::load_from_memory_with_format(IMAGE, image::ImageFormat::Png)?.to_rgb8();
    Ok(ColorImage::from_rgb([image.width() as usize, image.height() as usize], image.as_raw()))
}

pub struct Glass(TextureHandle);

impl Glass {
    pub fn new(ctx: &egui::Context) -> Self {
        let image = load().unwrap_or_else(|_| ColorImage::filled([1, 1], theme::GLASS));
        Self(ctx.load_texture("verre", image, TextureOptions::LINEAR))
    }

    pub fn paint(&self, ui: &egui::Ui, rect: Rect) {
        let uv = cover(self.0.aspect_ratio(), rect.aspect_ratio());
        ui.painter().image(self.0.id(), rect, uv, Color32::WHITE);
        ui.painter().rect_filled(rect, 0.0, theme::GLASS.gamma_multiply(VEIL));
    }
}

/// Partie centrale de l'image qui remplit la zone sans déformation.
fn cover(image: f32, zone: f32) -> Rect {
    let shown = if image > zone { vec2(zone / image, 1.0) } else { vec2(1.0, image / zone) };
    Rect::from_center_size(pos2(0.5, 0.5), shown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_is_not_stretched() {
        assert_eq!(cover(2.0, 2.0).size(), vec2(1.0, 1.0));
        assert_eq!(cover(1.0, 0.5).size(), vec2(0.5, 1.0));
        assert_eq!(cover(1.0, 2.0).size(), vec2(1.0, 0.5));
    }

    #[test]
    fn text_is_readable_everywhere() {
        let luminance = |c: [f32; 3]| {
            let l = c.map(|v| {
                let v = v / 255.0;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            });
            0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2]
        };
        let rgb = |c: Color32| [c.r(), c.g(), c.b()].map(f32::from);
        let (text, veil) = (luminance(rgb(theme::TEXT)), rgb(theme::GLASS));
        let worst = load().unwrap().pixels().iter().fold(f32::MAX, |worst, &p| {
            let p = rgb(p);
            let seen = luminance([0, 1, 2].map(|i| p[i] * (1.0 - VEIL) + veil[i] * VEIL));
            worst.min((seen + 0.05) / (text + 0.05))
        });
        assert!(worst >= 4.5, "contraste {worst}");
    }
}
