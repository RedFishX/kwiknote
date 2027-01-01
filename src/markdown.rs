//! Mise en forme du texte des fiches pendant la frappe : titres (`#`), blocs de
//! code (```), code en ligne (`…`) et cases à cocher (`- [ ]`). Le texte
//! enregistré n'est jamais modifié par l'affichage : les symboles sont seulement
//! masqués, sauf à l'endroit où se trouve le curseur.

use crate::lang::tr;
use crate::theme::{self, icon};
use eframe::egui::{
    self, Align2, Color32, FontId, Galley, Margin, Pos2, Rect, Shape, TextFormat,
    text::{CCursor, LayoutJob},
    vec2,
};
use std::borrow::Cow;
use std::ops::Range;

/// Durée d'affichage de « Copié », en secondes.
const COPIED: f64 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Text,
    /// Symboles de mise en forme, affichés discrètement.
    Marker,
    Heading(u8),
    CodeLine,
    InlineCode,
    /// `- [ ] `, remplacé à l'écran par une case.
    Check,
    /// `![](img:3)`, remplacé à l'écran par l'image.
    Image(i64),
}

#[derive(Debug, Default)]
pub struct Doc {
    runs: Vec<(Range<usize>, Kind)>,
    /// Blocs de code, délimiteurs compris.
    code: Vec<Range<usize>>,
    /// Position du caractère entre crochets, et état.
    checks: Vec<(usize, bool)>,
    /// Lignes qui sont une image, sans le retour à la ligne, et numéro de l'image.
    pub images: Vec<(Range<usize>, i64)>,
}

const IMAGE: &str = "![](img:";

pub fn image_mark(id: i64) -> String {
    format!("{IMAGE}{id})")
}

/// Numéro de l'image si la ligne en est une.
fn image_line(line: &str) -> Option<i64> {
    line.trim_end().strip_prefix(IMAGE)?.strip_suffix(')')?.parse().ok()
}

pub fn image_ids(text: &str) -> impl Iterator<Item = i64> {
    text.lines().filter_map(image_line)
}

/// Le texte sans les images : pour chercher, résumer et copier.
pub fn without_images(text: &str) -> Cow<'_, str> {
    if !text.contains(IMAGE) {
        return text.into();
    }
    text.split_inclusive('\n').filter(|l| image_line(l).is_none()).collect::<String>().into()
}

/// Remplace chaque image par ce que donne `change`, ou garde la ligne.
pub fn map_images(text: &str, mut change: impl FnMut(i64) -> Option<String>) -> String {
    let line = |l: &str| {
        let new = image_line(l).and_then(&mut change);
        new.map_or_else(|| l.to_owned(), |n| n + &l[l.trim_end().len()..])
    };
    text.split_inclusive('\n').map(line).collect()
}

/// Garde chaque image seule sur sa ligne quand on écrit juste à côté.
/// `cursor` est compté en caractères ; renvoie sa nouvelle position.
pub fn isolate_images(text: &mut String, mut cursor: usize) -> usize {
    let mut from = 0;
    while let Some(start) = text[from..].find(IMAGE).map(|i| from + i) {
        let digits = start + IMAGE.len();
        let count = text[digits..].bytes().take_while(u8::is_ascii_digit).count();
        from = digits + count;
        if count == 0 || !text[from..].starts_with(')') {
            continue;
        }
        from += 1;
        let before = !text[..start].is_empty() && !text[..start].ends_with('\n');
        let after = !text[from..].is_empty() && !text[from..].starts_with(['\n', '\r']);
        // D'abord la fin : elle ne déplace pas le début.
        for at in [after.then_some(from), before.then_some(start)].into_iter().flatten() {
            if text[..at].chars().count() < cursor {
                cursor += 1;
            }
            text.insert(at, '\n');
            from += 1;
        }
    }
    cursor
}

pub fn parse(text: &str) -> Doc {
    let mut doc = Doc::default();
    let mut fence: Option<usize> = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let range = at..at + line.len();
        at = range.end;
        let content_end = range.start + line.trim_end_matches(['\n', '\r']).len();
        if line.trim_start().starts_with("```") {
            doc.runs.push((range.clone(), Kind::Marker));
            fence = match fence {
                Some(start) => {
                    doc.code.push(start..content_end);
                    None
                }
                None => Some(range.start),
            };
            continue;
        }
        if fence.is_some() {
            doc.runs.push((range, Kind::CodeLine));
            continue;
        }
        if let Some(id) = image_line(line) {
            doc.images.push((range.start..content_end, id));
            doc.runs.push((range.start..content_end, Kind::Image(id)));
            // À part : la ligne suivante, si elle est vide, prend la hauteur de ce retour.
            if content_end < range.end {
                doc.runs.push((content_end..range.end, Kind::Text));
            }
            continue;
        }
        let level = line.bytes().take_while(|&b| b == b'#').count();
        if (1..=3).contains(&level) && line[level..].starts_with(' ') {
            doc.runs.push((range.start..range.start + level + 1, Kind::Marker));
            doc.runs.push((range.start + level + 1..range.end, Kind::Heading(level as u8)));
            continue;
        }
        let mut start = range.start;
        let state = match line.get(..6) {
            Some("- [ ] ") => Some(false),
            Some("- [x] " | "- [X] ") => Some(true),
            _ => None,
        };
        if let Some(checked) = state {
            doc.checks.push((start + 3, checked));
            doc.runs.push((start..start + 6, Kind::Check));
            start += 6;
        }
        // Code en ligne : paires d'accents graves sur la même ligne.
        while let Some(open) = text[start..range.end].find('`').map(|i| start + i) {
            let Some(len) = text[open + 1..range.end].find('`').filter(|&n| n > 0) else { break };
            let close = open + 1 + len;
            doc.runs.push((start..open, Kind::Text));
            doc.runs.push((open..open + 1, Kind::Marker));
            doc.runs.push((open + 1..close, Kind::InlineCode));
            doc.runs.push((close..close + 1, Kind::Marker));
            start = close + 1;
        }
        doc.runs.push((start..range.end, Kind::Text));
    }
    if let Some(start) = fence {
        doc.code.push(start..text.len());
    }
    doc.runs.retain(|r| !r.0.is_empty());
    doc
}

fn format(kind: Kind) -> TextFormat {
    let base = |font: FontId, color: Color32, line: f32| TextFormat {
        font_id: font,
        color,
        line_height: Some(line),
        valign: egui::Align::Center,
        ..Default::default()
    };
    match kind {
        Kind::Text => base(theme::body(16.0), theme::TEXT, 26.0),
        Kind::Marker => base(theme::mono(12.0), theme::MUTED, 26.0),
        Kind::Heading(1) => base(theme::bold(21.0), theme::INK, 44.0),
        Kind::Heading(2) => base(theme::bold(17.0), theme::INK, 40.0),
        Kind::Heading(_) => base(theme::bold(15.5), theme::INK, 34.0),
        Kind::CodeLine => base(theme::mono(14.0), theme::INK, 22.0),
        Kind::InlineCode => TextFormat {
            background: theme::SOFT_HOVER,
            background_corner_radius: 4.into(),
            background_margin: Margin::symmetric(3, 1),
            ..base(theme::mono(14.0), theme::INK, 26.0)
        },
        // Assez étroit pour laisser juste la place de la case.
        Kind::Check => base(theme::mono(8.0), Color32::TRANSPARENT, 30.0),
        // Voir `layout` : la hauteur dépend de l'image.
        Kind::Image(_) => hidden(false),
    }
}

/// Symbole masqué : il garde sa place dans le texte, mais ne se voit pas.
fn hidden(fence: bool) -> TextFormat {
    TextFormat {
        // Largeur nulle : l'espacement compense la chasse des caractères.
        font_id: theme::mono(1.0),
        extra_letter_spacing: -0.6,
        color: Color32::TRANSPARENT,
        // Une ligne ``` masquée sert de marge au bloc de code.
        line_height: Some(if fence { 11.0 } else { 26.0 }),
        valign: egui::Align::Center,
        ..Default::default()
    }
}

/// Lignes, ou bloc de code entier, où les symboles restent visibles.
fn revealed(text: &str, doc: &Doc, cursor: Option<usize>) -> Range<usize> {
    let Some(at) = cursor.filter(|&c| text.is_char_boundary(c)) else { return 0..0 };
    if let Some(code) = doc.code.iter().find(|c| (c.start..=c.end).contains(&at)) {
        return code.clone();
    }
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    start..text[at..].find('\n').map_or(text.len(), |i| at + i)
}

/// `cursor` : position du curseur pendant la saisie, en octets.
/// `image_height` : hauteur à réserver à chaque image.
pub fn layout(
    text: &str,
    doc: &Doc,
    marks: &[Range<usize>],
    width: f32,
    cursor: Option<usize>,
    image_height: impl Fn(i64) -> f32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    if text.is_empty() {
        job.append("", 0.0, format(Kind::Text));
    }
    let shown = revealed(text, doc, cursor);
    let mut next_mark = 0;
    for (run, kind) in &doc.runs {
        let image = if let Kind::Image(id) = kind { Some(image_height(*id)) } else { None };
        let hide = image.is_some() || *kind == Kind::Marker && !shown.contains(&run.start);
        let mut plain = if hide { hidden(in_code(doc, run.start)) } else { format(*kind) };
        plain.line_height = image.or(plain.line_height);
        let mut indent = if in_code(doc, run.start) { 16.0 } else { 0.0 };
        let mut at = run.start;
        while at < run.end {
            while marks.get(next_mark).is_some_and(|m| m.end <= at) {
                next_mark += 1;
            }
            let (end, marked) = match marks.get(next_mark) {
                Some(m) if m.start <= at => (m.end.min(run.end), true),
                Some(m) => (m.start.min(run.end), false),
                None => (run.end, false),
            };
            let mut format = plain.clone();
            if marked && !hide && *kind != Kind::Check {
                format.background = theme::MARK;
                format.background_corner_radius = 3.into();
            }
            job.append(&text[at..end], std::mem::take(&mut indent), format);
            at = end;
        }
    }
    job
}

fn in_code(doc: &Doc, at: usize) -> bool {
    doc.code.iter().any(|c| c.contains(&at))
}

pub fn position(text: &str, byte: usize, galley: &Galley, origin: Pos2) -> Rect {
    galley.pos_from_cursor(CCursor::new(text[..byte].chars().count())).translate(origin.to_vec2())
}

fn code_rect(text: &str, code: &Range<usize>, galley: &Galley, origin: Pos2, width: f32) -> Rect {
    let (top, bottom) = (position(text, code.start, galley, origin), position(text, code.end, galley, origin));
    Rect::from_min_max(Pos2::new(origin.x, top.min.y), Pos2::new(origin.x + width, bottom.max.y))
}

/// Fonds des blocs de code, à peindre sous le texte.
pub fn code_boxes(text: &str, doc: &Doc, galley: &Galley, origin: Pos2, width: f32) -> Shape {
    let boxes = doc.code.iter().map(|c| {
        Shape::rect_filled(code_rect(text, c, galley, origin, width), 8.0, theme::SOFT)
    });
    Shape::Vec(boxes.collect())
}

/// Contenu d'un bloc, sans les lignes ```.
fn code_content<'a>(text: &'a str, code: &Range<usize>) -> &'a str {
    let block = &text[code.clone()];
    let Some(first) = block.find('\n') else { return "" };
    let inside = &block[first + 1..];
    match inside.rfind('\n') {
        Some(last) if inside[last + 1..].trim_start().starts_with("```") => inside[..last].trim_end_matches('\r'),
        None if inside.trim_start().starts_with("```") => "",
        _ => inside,
    }
}

/// Bouton « Copier » de chaque bloc de code.
pub fn copy_buttons(ui: &egui::Ui, text: &str, doc: &Doc, galley: &Galley, origin: Pos2, width: f32) {
    for (i, code) in doc.code.iter().enumerate() {
        let content = code_content(text, code);
        let block = code_rect(text, code, galley, origin, width);
        let rect = Rect::from_min_size(Pos2::new(block.max.x - 74.0, block.min.y + 6.0), vec2(68.0, 32.0));
        if content.trim().is_empty() || !ui.is_rect_visible(rect) {
            continue;
        }
        let id = ui.scope_id().with((tr("copy", "copier"), i));
        let response = ui.interact(rect, id, egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Copy", "Copier")));
        let now = ui.input(|i| i.time);
        if response.clicked() {
            ui.ctx().copy_text(content.to_owned());
            ui.data_mut(|d| d.insert_temp(id, now));
        }
        let copied = ui.data(|d| d.get_temp::<f64>(id)).is_some_and(|at| now - at < COPIED);
        if copied {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(COPIED));
        }
        // Opaque : une longue ligne de code peut passer dessous.
        ui.painter().rect_filled(rect, 6.0, if response.hovered() { theme::SOFT_HOVER } else { theme::SOFT });
        let label = if copied { tr("Copied", "Copié") } else { tr("Copy", "Copier") };
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, theme::medium(13.0), theme::TEXT);
        theme::focus_ring(ui, &response, rect);
    }
}

/// Dessine les cases ; renvoie la position de celle qui vient d'être cliquée.
pub fn checkboxes(ui: &egui::Ui, text: &str, doc: &Doc, galley: &Galley, origin: Pos2) -> Option<(usize, bool)> {
    let mut clicked = None;
    for (i, &(at, checked)) in doc.checks.iter().enumerate() {
        let row = position(text, at - 3, galley, origin);
        let rect = Rect::from_min_size(Pos2::new(row.min.x - 1.0, row.center().y - 11.0), vec2(22.0, 22.0));
        if !ui.is_rect_visible(rect) {
            continue;
        }
        let response = ui
            .interact(rect, ui.scope_id().with(("case", i)), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, checked, tr("Checkbox", "Case à cocher")));
        let (glyph, color) = if checked { (icon::CHECKED, theme::INK) } else { (icon::UNCHECKED, theme::TEXT) };
        ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, glyph, theme::icons(21.0), color);
        if response.clicked() {
            clicked = Some((at, checked));
        }
    }
    clicked
}

/// Coche ou décoche la case dont le caractère d'état est à `at`.
pub fn toggle(text: &mut String, at: usize, checked: bool) {
    text.replace_range(at..at + 1, if checked { " " } else { "x" });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<(&str, Kind)> {
        parse(text).runs.into_iter().map(|(r, k)| (&text[r], k)).collect()
    }

    #[test]
    fn styles_cover_every_byte_in_order() {
        for text in [
            "",
            "é\n",
            "# Été\n#pas un titre\n```\ncode é\n```\nfin `a` et `b\n- [x] œuf `c`\n",
            "```\nnon fermé",
            "``` ```\r\n``",
            "- [ ]",
            "- [é] a",
            "a\n![](img:3)\r\n![](img:x)\n![](img:4)",
        ] {
            let doc = parse(text);
            let mut at = 0;
            for (r, _) in &doc.runs {
                assert_eq!(r.start, at, "{text:?}");
                at = r.end;
            }
            assert_eq!(at, text.len(), "{text:?}");
            // Le texte mis en page reste identique au texte saisi.
            let whole = 0..text.len();
            assert_eq!(layout(text, &doc, &[], 100.0, None, |_| 9.0).text, text);
            assert_eq!(layout(text, &doc, &[whole], 100.0, Some(0), |_| 9.0).text, text);
        }
    }

    #[test]
    fn recognises_each_element() {
        assert_eq!(kinds("## A"), [("## ", Kind::Marker), ("A", Kind::Heading(2))]);
        assert_eq!(kinds("#rh"), [("#rh", Kind::Text)]);
        assert_eq!(
            kinds("a `b`"),
            [("a ", Kind::Text), ("`", Kind::Marker), ("b", Kind::InlineCode), ("`", Kind::Marker)]
        );
        let doc = parse("x\n```\n# c\n```\ny");
        assert_eq!(doc.code, [2..13]);
    }

    #[test]
    fn toggles_checkboxes() {
        let mut text = "é\n- [ ] a\n- [x] b".to_owned();
        let checks = parse(&text).checks;
        assert_eq!(checks.iter().map(|c| c.1).collect::<Vec<_>>(), [false, true]);
        for (at, checked) in checks {
            toggle(&mut text, at, checked);
        }
        assert_eq!(text, "é\n- [x] a\n- [ ] b");
    }

    #[test]
    fn marks_split_runs() {
        let text = "ab `cd` ef";
        let job = layout(text, &parse(text), &[1..5, 8..10], 100.0, Some(0), |_| 9.0);
        let marked: String =
            job.sections.iter().filter(|s| s.format.background == theme::MARK).map(|s| &text[s.byte_range.start.0..s.byte_range.end.0]).collect();
        assert_eq!(marked, "b `cef");
    }

    #[test]
    fn markers_show_only_around_the_cursor() {
        let text = "## A\n`b`\n```\nc\n```\nd";
        let seen = |cursor| -> String {
            let job = layout(text, &parse(text), &[], 100.0, cursor, |_| 9.0);
            let shown = job.sections.iter().filter(|s| s.format.color != Color32::TRANSPARENT);
            shown.map(|s| &text[s.byte_range.start.0..s.byte_range.end.0]).collect()
        };
        assert_eq!(seen(None), "A\nb\nc\nd");
        assert_eq!(seen(Some(4)), "## A\nb\nc\nd");
        assert_eq!(seen(Some(6)), "A\n`b`\nc\nd");
        assert_eq!(seen(Some(13)), "A\nb\n```\nc\n```\nd");
        assert_eq!(seen(Some(text.len())), "A\nb\nc\nd");
    }

    #[test]
    fn images_stay_alone_on_their_line() {
        let isolated = |text: &str, cursor| {
            let mut text = text.to_owned();
            let cursor = isolate_images(&mut text, cursor);
            (text, cursor)
        };
        // Écrit après l'image, puis avant : le curseur suit la lettre tapée.
        assert_eq!(isolated("é\n![](img:1)b", 13), ("é\n![](img:1)\nb".into(), 14));
        assert_eq!(isolated("é![](img:1)", 1), ("é\n![](img:1)".into(), 1));
        assert_eq!(isolated("![](img:1)![](img:2)", 0), ("![](img:1)\n![](img:2)".into(), 0));
        for text in ["![](img:1)\r\na", "![](img:)x", "![](img:1", "a"] {
            assert_eq!(isolated(text, 1), (text.to_owned(), 1));
        }
    }

    #[test]
    fn images_are_listed_and_replaced() {
        let text = "a\n![](img:3)\r\nb ![](img:4)\n![](img:5)";
        assert_eq!(image_ids(text).collect::<Vec<_>>(), [3, 5]);
        assert_eq!(without_images(text), "a\nb ![](img:4)\n");
        let new = map_images(text, |id| (id == 3).then(|| image_mark(9)));
        assert_eq!(new, "a\n![](img:9)\r\nb ![](img:4)\n![](img:5)");
    }

    #[test]
    fn code_is_copied_without_its_fences() {
        for (text, expected) in [
            ("```\na\n b\n```", "a\n b"),
            ("```sh\r\na\r\n```", "a"),
            ("```\na", "a"),
            ("```\n```", ""),
            ("```", ""),
        ] {
            assert_eq!(code_content(text, &parse(text).code[0]), expected, "{text:?}");
        }
    }
}
