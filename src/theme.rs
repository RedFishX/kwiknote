//! Couleurs, polices et petits composants du design : une colonne de verre
//! dépoli, une feuille blanche, et le moins de cadres possible.

use crate::lang::tr;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Rect, Response, Sense, Shadow,
    Stroke, StrokeKind, Ui, pos2, vec2,
};
use std::sync::Arc;

pub const PAPER: Color32 = Color32::WHITE;
/// Voile posé sur le fond d'écran.
pub const GLASS: Color32 = Color32::from_rgb(0xF4, 0xF8, 0xFC);
pub const SOFT: Color32 = Color32::from_rgb(0xF3, 0xF5, 0xF8);
pub const SOFT_HOVER: Color32 = Color32::from_rgb(0xE8, 0xEC, 0xF1);
pub const INK: Color32 = Color32::from_rgb(0x0F, 0x17, 0x2A);
pub const TEXT: Color32 = Color32::from_rgb(0x33, 0x41, 0x55);
/// Sur fond blanc uniquement.
pub const MUTED: Color32 = Color32::from_rgb(0x64, 0x74, 0x8B);
pub const LINK: Color32 = Color32::from_rgb(0x03, 0x69, 0xA1);
pub const DANGER: Color32 = Color32::from_rgb(0xB9, 0x1C, 0x1C);
pub const MARK: Color32 = Color32::from_rgb(0xFD, 0xE6, 0x8A);

pub mod icon {
    pub const ADD: char = '\u{e145}';
    pub const CHECKED: char = '\u{e9de}';
    pub const UNCHECKED: char = '\u{e835}';
    pub const DELETE: char = '\u{e92e}';
    pub const PIN: char = '\u{f027}';
    pub const SEARCH: char = '\u{ef7a}';
    pub const TUNE: char = '\u{e429}';
}

/// Encre translucide, pour les survols et les sélections sur le verre.
pub fn shade(opacity: f32) -> Color32 {
    INK.gamma_multiply(opacity)
}

pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("moyen".into()))
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("gras".into()))
}
pub fn icons(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icones".into()))
}

pub fn install(ctx: &egui::Context, system_font: Option<Vec<u8>>) {
    let mut fonts = FontDefinitions::default();
    let mut fallback = fonts.families[&FontFamily::Proportional].clone();
    if let Some(data) = system_font {
        fonts.font_data.insert("systeme".into(), Arc::new(FontData::from_owned(data)));
        fallback.insert(0, "systeme".into());
    }
    let mut add = |family: FontFamily, name: &str, data: &'static [u8]| {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(data)));
        let list = std::iter::once(name.to_owned()).chain(fallback.iter().cloned()).collect();
        fonts.families.insert(family, list);
    };
    add(FontFamily::Proportional, "inter", include_bytes!("../assets/fonts/Inter-Regular.ttf"));
    add(FontFamily::Monospace, "jetbrains", include_bytes!("../assets/fonts/JetBrainsMono.ttf"));
    add(FontFamily::Name("moyen".into()), "inter-moyen", include_bytes!("../assets/fonts/Inter-Medium.ttf"));
    add(FontFamily::Name("gras".into()), "inter-gras", include_bytes!("../assets/fonts/Inter-SemiBold.ttf"));
    add(FontFamily::Name("icones".into()), "icones", include_bytes!("../assets/fonts/Icons.ttf"));
    ctx.set_fonts(fonts);

    // Le design n'existe qu'en clair.
    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|style| {
        use egui::TextStyle::{Body, Button, Heading, Monospace, Small};
        style.text_styles.insert(Body, body(14.0));
        style.text_styles.insert(Button, medium(14.0));
        style.text_styles.insert(Heading, bold(18.0));
        style.text_styles.insert(Monospace, mono(13.0));
        style.text_styles.insert(Small, body(12.0));
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(12.0, 8.0);

        let v = &mut style.visuals;
        v.override_text_color = None;
        v.panel_fill = Color32::TRANSPARENT;
        v.window_fill = PAPER;
        v.window_stroke = Stroke::NONE;
        v.window_corner_radius = CornerRadius::same(16);
        v.menu_corner_radius = CornerRadius::same(10);
        v.window_shadow = Shadow { offset: [0, 16], blur: 48, spread: 0, color: shade(0.25) };
        v.popup_shadow = Shadow { offset: [0, 6], blur: 24, spread: 0, color: shade(0.18) };
        v.selection.bg_fill = Color32::from_rgb(0xBA, 0xE6, 0xFD);
        v.selection.stroke = Stroke::new(1.0, INK);
        v.hyperlink_color = LINK;
        v.error_fg_color = DANGER;
        v.extreme_bg_color = PAPER;
        v.text_cursor.stroke = Stroke::new(1.5, INK);
        let w = &mut v.widgets;
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.noninteractive.bg_stroke = Stroke::new(1.0, SOFT_HOVER);
        for (state, fill) in
            [(&mut w.inactive, SOFT), (&mut w.hovered, SOFT_HOVER), (&mut w.active, SOFT_HOVER), (&mut w.open, SOFT_HOVER)]
        {
            state.weak_bg_fill = fill;
            state.bg_fill = fill;
            state.fg_stroke = Stroke::new(1.0, INK);
            state.bg_stroke = Stroke::NONE;
            state.corner_radius = CornerRadius::same(8);
            state.expansion = 0.0;
        }
    });
}

pub fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), font, INK).size().x
}

pub fn focus_ring(ui: &Ui, response: &Response, rect: Rect) {
    if response.has_focus() {
        ui.painter().rect_stroke(rect.shrink(1.0), 7.0, Stroke::new(1.5, INK), StrokeKind::Inside);
    }
}

/// Feuille blanche estompée : `top` et `bottom` sont les opacités.
pub fn paper_fade(ui: &Ui, rect: Rect, top: f32, bottom: f32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), PAPER.gamma_multiply(top));
    mesh.colored_vertex(rect.right_top(), PAPER.gamma_multiply(top));
    mesh.colored_vertex(rect.left_bottom(), PAPER.gamma_multiply(bottom));
    mesh.colored_vertex(rect.right_bottom(), PAPER.gamma_multiply(bottom));
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    ui.painter().add(mesh);
}

/// Estompe les bords d'une zone qui défile, seulement là où il reste du contenu.
pub fn fade_edges<R>(out: &egui::scroll_area::ScrollAreaOutput<R>, mut paint: impl FnMut(Rect, f32, f32)) {
    let view = out.inner_rect;
    let (above, below) = (out.state.clamped_offset().y, out.content_size.y - view.height() - out.state.clamped_offset().y);
    let strength = |hidden: f32| (hidden / 24.0).clamp(0.0, 1.0);
    if above > 1.0 {
        paint(Rect::from_min_max(view.min, pos2(view.max.x, view.min.y + 36.0)), strength(above), 0.0);
    }
    if below > 1.0 {
        paint(Rect::from_min_max(pos2(view.min.x, view.max.y - 48.0), view.max), 0.0, strength(below));
    }
}

/// Opacité d'une ligne de la liste, à `y` du haut de la zone visible : elle s'efface
/// près des bords là où il reste du contenu. Peindre par-dessus
/// cacherait l'image de fond.
pub fn edge_opacity(y: f32, height: f32, above: f32, below: f32) -> f32 {
    let edge = |distance: f32, size: f32, hidden: f32| {
        1.0 - (1.0 - (distance / size).clamp(0.0, 1.0)) * (hidden / 24.0).clamp(0.0, 1.0)
    };
    edge(y, 36.0, above).min(edge(height - y, 48.0, below))
}

pub fn icon_button(ui: &mut Ui, glyph: char, label: &str, color: Color32, pressed: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if pressed || response.hovered() {
        ui.painter().rect_filled(rect, 8.0, shade(0.09));
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, icons(20.0), color);
    focus_ring(ui, &response, rect);
    response.on_hover_text(label)
}

/// Texte cliquable, sans cadre.
pub fn text_button(ui: &mut Ui, text: &str, label: &str, font: FontId, color: Color32) -> Response {
    let width = text_width(ui, text, font.clone());
    let (rect, response) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let color = if response.hovered() || response.has_focus() { INK } else { color };
    ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, text, font, color);
    if response.has_focus() {
        ui.painter().hline(rect.x_range(), rect.max.y - 2.0, Stroke::new(1.5, INK));
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Bouton principal, noir.
pub fn primary_button(ui: &mut Ui, label: &str) -> Response {
    let text = egui::RichText::new(label).font(medium(14.0)).color(PAPER);
    ui.add(egui::Button::new(text).fill(INK).min_size(vec2(0.0, 44.0)))
}

/// Réglage oui / non : toute la ligne est cliquable.
pub fn check_row(ui: &mut Ui, value: &mut bool, label: &str) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *value, label));
    let glyph = if *value { icon::CHECKED } else { icon::UNCHECKED };
    ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, label, body(14.0), INK);
    ui.painter().text(rect.right_center(), Align2::RIGHT_CENTER, glyph, icons(22.0), INK);
    focus_ring(ui, &response, rect.expand2(vec2(6.0, 0.0)));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Caption {
    Minimize,
    Maximize,
    Restore,
    Close,
}

pub const CAPTION_WIDTH: f32 = 46.0;

/// Boutons de fenêtre, dessinés comme ceux de Windows.
pub fn caption_button(ui: &Ui, rect: Rect, kind: Caption) -> bool {
    let label = match kind {
        Caption::Minimize => tr("Minimize", "Réduire"),
        Caption::Maximize => tr("Maximize", "Agrandir"),
        Caption::Restore => tr("Restore", "Restaurer"),
        Caption::Close => tr("Close", "Fermer"),
    };
    let response = ui.interact(rect, ui.scope_id().with(label), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let mut color = INK;
    if response.hovered() {
        let red = kind == Caption::Close;
        ui.painter().rect_filled(rect, 0.0, if red { Color32::from_rgb(0xC4, 0x2B, 0x1C) } else { shade(0.07) });
        color = if red { PAPER } else { INK };
    }
    let (p, c, s) = (ui.painter(), rect.center(), Stroke::new(1.0, color));
    let square = |d| Rect::from_center_size(c + d, vec2(9.0, 9.0));
    match kind {
        Caption::Minimize => {
            p.hline(c.x - 5.0..=c.x + 5.0, c.y, s);
        }
        Caption::Maximize => {
            p.rect_stroke(square(vec2(0.0, 0.0)), 1.0, s, StrokeKind::Middle);
        }
        Caption::Restore => {
            p.rect_stroke(square(vec2(1.5, -1.5)), 1.0, s, StrokeKind::Middle);
            p.rect(square(vec2(-1.0, 1.0)), 1.0, if response.hovered() { SOFT_HOVER } else { PAPER }, s, StrokeKind::Middle);
        }
        Caption::Close => {
            p.line_segment([c - vec2(5.0, 5.0), c + vec2(5.0, 5.0)], s);
            p.line_segment([c + vec2(-5.0, 5.0), c + vec2(5.0, -5.0)], s);
        }
    }
    focus_ring(ui, &response, rect);
    response.clicked()
}
