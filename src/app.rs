//! Interface : une seule fenêtre, en barre rapide ou en mode complet.

use crate::exchange;
use crate::images::{self, Images};
use crate::lang::{self, tr, trf};
use crate::markdown;
use crate::platform::{self, Clip, Instance, Pick, Platform, Shortcut, Signals};
use crate::search::{Hits, Index, fold, highlights, split_tags};
use crate::store::{Note, Picture, Store, now};
use crate::glass::Glass;
use crate::theme::{self, Caption, icon};
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Key, Modifiers, Rect, RichText, Sense, Stroke, StrokeKind, ViewportCommand,
    pos2, scroll_area::ScrollBarVisibility, text::LayoutJob, vec2,
};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::window::Window;

const AUTOSAVE: Duration = Duration::from_millis(500);
const UNDO_DELAY: Duration = Duration::from_secs(12);
const QUICK_SIZE: (f64, f64) = (860.0, 532.0);
const FULL_SIZE: (f64, f64) = (1100.0, 680.0);
const SIDE_WIDTH: f32 = 300.0;
const ROW: f32 = 54.0;
const GROUP_HEADER: f32 = 30.0;
/// Bande du haut qui sert à déplacer la fenêtre.
const TITLE_BAR: f32 = 68.0;
/// Largeur, au bord de la fenêtre, où la souris la redimensionne.
const EDGE: f32 = 5.0;
/// Ctrl+Alt+K ne produit aucun caractère sur un clavier AZERTY ou QWERTY.
const HOTKEYS: [(&str, &str); 5] = [
    ("Ctrl + Alt + K", "ctrl+alt+KeyK"),
    ("Ctrl + Alt + F", "ctrl+alt+KeyF"),
    ("Ctrl + Shift + Space", "ctrl+shift+Space"),
    ("Alt + Space", "alt+Space"),
    ("F9", "F9"),
];
/// Créer une fiche avec ce qui vient d'être copié.
const CAPTURE_KEYS: [(&str, &str); 4] = [
    ("Ctrl + Alt + N", "ctrl+alt+KeyN"),
    ("Ctrl + Alt + J", "ctrl+alt+KeyJ"),
    ("Ctrl + Shift + F9", "ctrl+shift+F9"),
    ("F8", "F8"),
];

/// Nouvelles des fils en arrière-plan.
enum News {
    Picked(Pick, Vec<PathBuf>),
    BackupFailed(String),
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Quick,
    Full,
}

pub struct App {
    store: Store,
    index: Index,
    platform: Platform,
    glass: Glass,
    /// Demande du menu : passer à la fenêtre complète.
    open_full: bool,
    signals: Arc<Signals>,
    images: Images,
    news: (Sender<News>, Receiver<News>),

    mode: Mode,
    /// Mode à l'écran, et image pendant laquelle la fenêtre a encore l'ancienne taille.
    drawn: Mode,
    resized_in: Option<u64>,
    visible: bool,
    quitting: bool,
    /// La barre rapide a eu le focus depuis son ouverture.
    was_focused: bool,
    /// Position et taille de la fenêtre complète hors plein écran.
    full_place: Option<(PhysicalPosition<i32>, PhysicalSize<u32>)>,
    maximized: bool,

    query: String,
    hits: Hits,
    /// Sections de la liste.
    groups: Vec<(String, Range<usize>)>,
    /// Fiche affichée ; id 0 pour une nouvelle fiche.
    note: Option<Note>,
    /// Change à chaque fiche ouverte : l'historique d'annulation et le curseur
    /// des champs ne doivent jamais passer d'une fiche à l'autre.
    editor: u64,
    edited: Option<Instant>,
    deleted: Option<(Note, Instant)>,
    /// Erreur ou résultat, affiché en bas de la fenêtre.
    message: Option<String>,

    focus_search: bool,
    focus_title: bool,
    /// Saisie d'une étiquette en cours.
    new_tag: Option<String>,
    focus_tag: bool,
    scroll_list: bool,
    scroll_text: bool,

    settings_open: bool,
    hotkey: usize,
    hotkey_error: Option<String>,
    capture_key: usize,
    hide_on_blur: bool,
    autostart: bool,
    /// Dossier de sauvegarde choisi, et état de la base à la dernière copie.
    backup_dir: Option<PathBuf>,
    backed_up: Option<u64>,
    /// Fenêtre de choix à ouvrir.
    pick: Option<Pick>,
}

impl App {
    pub fn new(
        ctx: &egui::Context,
        instance: Instance,
        store: Store,
        notes: Vec<Note>,
        hidden: bool,
    ) -> Self {
        theme::install(ctx, platform::system_font());
        let signals = Arc::new(Signals::default());
        let mut platform = Platform::new(ctx, instance, &signals);
        let setting = |key| store.setting(key).ok().flatten();
        let hotkey = setting("hotkey").and_then(|k| HOTKEYS.iter().position(|h| h.1 == k)).unwrap_or(0);
        let hotkey_error = platform.set_hotkey(Shortcut::Quick, HOTKEYS[hotkey].1).err();
        let capture_key =
            setting("capture_key").and_then(|k| CAPTURE_KEYS.iter().position(|h| h.1 == k)).unwrap_or(0);
        let capture_error = platform.set_hotkey(Shortcut::Capture, CAPTURE_KEYS[capture_key].1).err();
        let backup_dir = setting("backup_dir").filter(|d| !d.is_empty()).map(PathBuf::from);
        let hide_on_blur = setting("hide_on_blur").as_deref() != Some("0");
        let failed = [(HOTKEYS[hotkey].0, &hotkey_error), (CAPTURE_KEYS[capture_key].0, &capture_error)];
        let message = failed.into_iter().find_map(|(name, e)| {
            let keys = lang::keys(name);
            Some(trf!("Shortcut {keys}: {}. Choose another one in the settings.", "Raccourci {keys} : {}. Choisis-en un autre dans les réglages.", e.as_ref()?))
        });
        let message = store.purge_images(&notes).err().map(|e| trf!("Could not clean up images: {e}", "Nettoyage des images : {e}")).or(message);
        let visible = !hidden || !platform.can_hide();
        if !visible {
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
        let mut app = Self {
            index: Index::new(notes),
            images: Images::new(&store),
            news: channel(),
            store,
            platform,
            glass: Glass::new(ctx),
            open_full: false,
            signals,
            mode: Mode::Full,
            drawn: Mode::Full,
            resized_in: None,
            visible,
            quitting: false,
            was_focused: false,
            full_place: None,
            maximized: false,
            query: String::new(),
            hits: Hits::default(),
            groups: Vec::new(),
            new_tag: None,
            focus_tag: false,
            note: None,
            editor: 0,
            edited: None,
            deleted: None,
            message,
            focus_search: true,
            focus_title: false,
            scroll_list: false,
            scroll_text: false,
            settings_open: false,
            hotkey,
            hotkey_error,
            capture_key,
            hide_on_blur,
            autostart: false,
            backup_dir,
            backed_up: None,
            pick: None,
        };
        app.search();
        app.select_row(0);
        app.back_up(ctx);
        app
    }

    // ---- Fenêtre ----

    fn show(&mut self, ctx: &egui::Context, window: Option<&Window>, mode: Mode) {
        if let Some(w) = window {
            if mode != self.mode {
                place(ctx, w, mode, self.full_place, self.maximized);
                self.resized_in = Some(ctx.cumulative_frame_nr());
            } else if mode == Mode::Quick && !self.visible {
                place(ctx, w, mode, None, false); // l'écran de la souris a pu changer
            }
        }
        self.mode = mode;
        self.scroll_list = true;
        self.search(); // « Aujourd'hui » a pu devenir « Hier »
        self.visible = true;
        self.was_focused = false;
        self.focus_search = true;
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn remember_place(&mut self, w: &Window) {
        if w.is_minimized().unwrap_or(false) {
            return;
        }
        self.maximized = w.is_maximized();
        if let (Ok(pos), false) = (w.outer_position(), self.maximized) {
            self.full_place = Some((pos, w.inner_size()));
        }
    }

    fn hide(&mut self, ctx: &egui::Context) {
        self.commit();
        if self.platform.can_hide() {
            self.back_up(ctx);
            self.visible = false;
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
    }

    /// Renvoie faux si l'enregistrement a échoué : ne pas perdre le texte en silence.
    fn quit(&mut self, ctx: &egui::Context) -> bool {
        self.commit();
        self.quitting = self.edited.is_none();
        if self.quitting {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        self.quitting
    }

    // ---- Sauvegarde et import ----

    /// Sauvegardes en arrière-plan : une par jour à côté de la base, et une copie à jour
    /// dans le dossier choisi si quelque chose a changé.
    fn back_up(&mut self, ctx: &egui::Context) {
        let changes = self.store.changes();
        if self.backed_up.replace(changes) == Some(changes) {
            return;
        }
        let (db, chosen) = (self.store.path().to_owned(), self.backup_dir.clone());
        let (news, ctx) = (self.news.0.clone(), ctx.clone());
        std::thread::spawn(move || {
            let daily = exchange::daily_backup(&db);
            let copy = chosen.map_or(Ok(()), |dir| exchange::back_up_to(&db, &dir));
            if let Err(e) = daily.and(copy) {
                let _ = news.send(News::BackupFailed(e.to_string()));
                ctx.request_repaint();
            }
        });
    }

    fn receive_news(&mut self, ctx: &egui::Context) {
        while let Ok(news) = self.news.1.try_recv() {
            match news {
                News::BackupFailed(e) => {
                    self.backed_up = None; // nouvel essai à la prochaine occasion
                    self.message = Some(trf!("Backup failed: {e}", "Sauvegarde impossible : {e}"));
                }
                News::Picked(_, paths) if paths.is_empty() => {}
                News::Picked(Pick::FilesToImport, files) => self.import(&files),
                News::Picked(Pick::BackupFolder, mut paths) => {
                    self.set_backup_dir(paths.pop());
                    self.back_up(ctx);
                }
            }
        }
    }

    fn set_backup_dir(&mut self, dir: Option<PathBuf>) {
        let text = dir.as_ref().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        self.save_setting("backup_dir", &text);
        self.backup_dir = dir;
        self.backed_up = None;
    }

    fn import(&mut self, files: &[PathBuf]) {
        self.commit();
        let done = match exchange::import(&self.store, self.index.notes(), files) {
            Ok(done) => done,
            Err(e) => {
                self.message = Some(trf!("Import failed. {e}", "Import impossible. {e}"));
                return;
            }
        };
        let count = |n: usize, one: &str, many: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {many}") };
        let mut text = match done.notes.len() {
            0 => tr("No new notes", "Aucune nouvelle fiche").to_owned(),
            n => count(n, tr("note imported", "fiche importée"), tr("notes imported", "fiches importées")),
        };
        if done.known > 0 {
            text += &format!(", {}", count(done.known, tr("already there", "déjà présente"), tr("already there", "déjà présentes")));
        }
        self.message = Some(text);
        self.images.reload_sizes(&self.store);
        done.notes.into_iter().for_each(|n| self.index.upsert(n));
        self.search();
    }

    // ---- Images et capture ----

    /// Ajoute une image à la fiche ouverte, à l'endroit du curseur.
    fn insert_image(&mut self, ctx: &egui::Context, picture: Option<Picture>) {
        let Some(note) = &mut self.note else { return };
        let added = picture.ok_or(tr("unknown format", "format non reconnu").to_owned());
        let id = match added.and_then(|p| self.images.add(&self.store, &p).map_err(|e| e.to_string())) {
            Ok(id) => id,
            Err(e) => {
                self.message = Some(trf!("Image not added: {e}", "Image non ajoutée : {e}"));
                return;
            }
        };
        let state = egui::TextEdit::load_state(ctx, body_id(self.editor));
        let total = note.body.chars().count();
        let at = state.as_ref().and_then(|s| s.cursor.char_range()).map_or(total, |r| r.primary.index.into());
        let byte = note.body.char_indices().nth(at).map_or(note.body.len(), |(i, _)| i);
        let before = if byte == 0 || note.body[..byte].ends_with('\n') { "" } else { "\n" };
        let text = format!("{before}{}\n", markdown::image_mark(id));
        note.body.insert_str(byte, &text);
        self.edited = Some(Instant::now());
        set_cursor(ctx, self.editor, at.min(total) + text.chars().count());
    }

    /// Nouvelle fiche avec ce qui vient d'être copié dans une autre application.
    fn capture(&mut self, ctx: &egui::Context, window: Option<&Window>) {
        let clip = platform::clipboard();
        self.show(ctx, window, Mode::Full);
        self.settings_open = false;
        self.images.zoomed = None;
        self.focus_search = false;
        let text = match &clip {
            Clip::Text(text) => text.replace("\r\n", "\n").trim_matches('\n').trim_end().to_owned(),
            _ => String::new(),
        };
        // Raccourci pressé deux fois : ne pas créer deux fois la même fiche.
        let same = |n: &Note| !text.is_empty() && n.title.is_empty() && n.body == text;
        if self.note.as_ref().is_some_and(same) {
            self.focus_title = true;
            return;
        }
        self.commit();
        if self.edited.is_some() {
            return;
        }
        self.query.clear();
        self.new_note("");
        if let Some(note) = self.note.as_mut().filter(|_| !text.is_empty()) {
            note.body = text;
            self.edited = Some(Instant::now());
        }
        if let Clip::Image(width, height, pixels) = clip {
            self.insert_image(ctx, images::encode(width, height, pixels));
        }
    }

    /// Images collées, et fichiers déposés sur la fenêtre.
    fn pasted_and_dropped(&mut self, ctx: &egui::Context) {
        if self.mode != Mode::Full || self.settings_open {
            return;
        }
        let mut pasted = Vec::new();
        ctx.input_mut(|i| {
            i.events.retain(|e| match e {
                egui::Event::PasteImage(image) => {
                    pasted.push(image.clone());
                    false
                }
                _ => true,
            });
        });
        for image in pasted {
            let [width, height] = image.resolution();
            let pixels = image.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
            self.insert_image(ctx, images::encode(width as u32, height as u32, pixels));
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
        let (notes, pictures): (Vec<_>, Vec<_>) = dropped.into_iter().partition(|p| has_extension(p, &["db", "md", "txt"]));
        if !notes.is_empty() {
            self.import(&notes);
        }
        for file in pictures {
            if self.note.is_none() {
                self.new_note("");
            }
            let picture = std::fs::read(&file).ok().and_then(|data| images::read(&data));
            self.insert_image(ctx, picture);
        }
    }

    fn handle_signals(&mut self, ctx: &egui::Context, window: Option<&Window>) {
        if self.signals.take_capture() {
            self.capture(ctx, window);
        }
        if self.signals.take_quit() && !self.quit(ctx) {
            self.show(ctx, window, Mode::Full);
        }
        if self.signals.take_show_full() {
            self.show(ctx, window, Mode::Full);
        }
        if self.signals.take_toggle_quick() {
            let focused = window.is_some_and(Window::has_focus);
            if self.visible && self.mode == Mode::Quick && focused {
                self.hide(ctx);
            } else if self.visible && self.mode == Mode::Full {
                self.show(ctx, window, Mode::Full); // déjà ouverte : aller à la recherche
            } else {
                self.show(ctx, window, Mode::Quick);
            }
        }
    }

    // ---- Fiches ----

    fn search(&mut self) {
        self.hits = self.index.search(&self.query);
        let ids = &self.hits.ids;
        self.groups = if self.query.trim().is_empty() {
            let days = Days::now();
            let mut groups: Vec<(String, Range<usize>)> = Vec::new();
            for (i, note) in ids.iter().enumerate().filter_map(|(i, &id)| Some((i, self.index.get(id)?))) {
                let name = if note.pinned { tr("Pinned", "Épinglées") } else { days.name(note.updated) };
                match groups.last_mut() {
                    Some(last) if last.0 == name => last.1.end = i + 1,
                    _ => groups.push((name.to_owned(), i..i + 1)),
                }
            }
            groups
        } else {
            let name = match ids.len() {
                _ if self.hits.corrected => trf!("Results for “{}”", "Résultats pour « {} »", self.hits.terms.join(" ")),
                1 => tr("1 result", "1 résultat").to_owned(),
                n => trf!("{n} results", "{n} résultats"),
            };
            vec![(name, 0..ids.len())]
        };
    }

    fn selected(&self) -> Option<i64> {
        self.note.as_ref().map(|n| n.id)
    }

    fn open(&mut self, note: Option<Note>) {
        self.note = note;
        self.editor += 1;
        self.new_tag = None;
        self.scroll_text = true;
    }

    fn select(&mut self, id: i64) {
        if self.selected() == Some(id) {
            return;
        }
        self.commit();
        if self.edited.is_none() {
            self.open(self.index.get(id).cloned());
        }
    }

    fn select_row(&mut self, row: usize) {
        if let Some(&id) = self.hits.ids.get(row) {
            self.select(id);
            self.scroll_list = true;
        }
    }

    fn move_selection(&mut self, delta: isize) {
        let current = self.hits.ids.iter().position(|&id| Some(id) == self.selected());
        let row = current.map_or(0, |r| r.saturating_add_signed(delta));
        self.select_row(row.min(self.hits.ids.len().saturating_sub(1)));
    }

    fn query_changed(&mut self) {
        self.commit();
        self.search();
        if self.hits.ids.is_empty() && self.mode == Mode::Quick && self.edited.is_none() {
            self.open(None);
        }
        self.select_row(0);
        self.scroll_text = true;
    }

    fn new_note(&mut self, title: &str) {
        self.commit();
        if self.edited.is_none() {
            let t = now();
            // Une fiche créée depuis une recherche #tag reçoit cette étiquette.
            let only_tags = self.query.split_whitespace().all(|w| w.len() > 1 && w.starts_with('#'));
            let tags = if only_tags { split_tags(&self.query).collect::<Vec<_>>().join(", ") } else { String::new() };
            let title = if only_tags { "" } else { title.trim() };
            self.query.clear();
            self.search();
            self.open(Some(Note { title: title.to_owned(), created: t, updated: t, tags, ..Default::default() }));
            if !title.is_empty() {
                self.edited = Some(Instant::now());
            }
            self.focus_title = true;
        }
    }

    /// Enregistre la fiche en cours. En cas d'échec elle reste marquée modifiée.
    fn commit(&mut self) {
        let (Some(note), Some(_)) = (&mut self.note, self.edited) else { return };
        if note.id == 0 && note.is_blank() {
            self.edited = None;
            return;
        }
        note.updated = now();
        match self.store.save(note) {
            Ok(()) => {
                self.index.upsert(note.clone());
                self.edited = None;
                self.message = None;
                self.scroll_list = true; // la fiche passe dans « Aujourd'hui »
                self.search();
            }
            Err(e) => {
                self.edited = Some(Instant::now()); // nouvel essai plus tard
                self.message = Some(trf!("Could not save: {e}", "Enregistrement impossible : {e}"));
            }
        }
    }

    /// N'est pas une modification du contenu : la date de la fiche ne change pas.
    fn toggle_pin(&mut self) {
        self.commit();
        let Some(note) = &mut self.note else { return };
        note.pinned = !note.pinned;
        if note.id == 0 {
            return; // enregistré avec la fiche
        }
        if let Err(e) = self.store.save(note) {
            note.pinned = !note.pinned;
            self.message = Some(trf!("Could not save: {e}", "Enregistrement impossible : {e}"));
            return;
        }
        self.index.upsert(note.clone());
        self.search();
        self.scroll_list = true;
    }

    fn delete(&mut self) {
        self.commit();
        let Some(note) = self.note.clone() else { return };
        if note.id != 0 {
            let row = self.hits.ids.iter().position(|&id| id == note.id).unwrap_or(0);
            if let Err(e) = self.store.delete(note.id) {
                self.message = Some(trf!("Could not delete: {e}", "Suppression impossible : {e}"));
                return;
            }
            self.index.remove(note.id);
            self.deleted = Some((note, Instant::now()));
            self.open(None);
            self.search();
            self.select_row(row.min(self.hits.ids.len().saturating_sub(1)));
        } else {
            self.open(None);
            self.edited = None;
            self.select_row(0);
        }
    }

    fn undo_delete(&mut self) {
        let Some((mut note, _)) = self.deleted.take() else { return };
        match self.store.save(&mut note) {
            Ok(()) => {
                let id = note.id;
                self.index.upsert(note);
                self.search();
                self.select(id);
                self.scroll_list = true;
            }
            Err(e) => {
                self.message = Some(trf!("Could not restore: {e}", "Restauration impossible : {e}"));
                self.deleted = Some((note, Instant::now()));
            }
        }
    }

    // ---- Affichage ----

    fn shortcuts(&mut self, ctx: &egui::Context, window: Option<&Window>) {
        let pressed = |m, k| ctx.input_mut(|i| i.consume_key(m, k));
        if self.images.zoomed.is_some() && pressed(Modifiers::NONE, Key::Escape) {
            self.images.zoomed = None;
        }
        if pressed(Modifiers::COMMAND, Key::N) {
            let title = if self.hits.ids.is_empty() { self.query.clone() } else { String::new() };
            if self.mode == Mode::Quick {
                self.show(ctx, window, Mode::Full);
                self.focus_search = false;
            }
            self.new_note(&title);
        }
        if pressed(Modifiers::COMMAND, Key::F) || pressed(Modifiers::COMMAND, Key::K) {
            self.focus_search = true;
        }
        if self.mode == Mode::Quick {
            if !egui::Popup::is_any_open(ctx) && pressed(Modifiers::NONE, Key::Escape) {
                self.hide(ctx);
            }
            if pressed(Modifiers::COMMAND, Key::Enter) {
                if let Some(note) = &self.note {
                    ctx.copy_text(markdown::without_images(&note.body).into_owned());
                    self.hide(ctx);
                }
            } else if pressed(Modifiers::NONE, Key::Enter) && self.note.is_some() {
                self.show(ctx, window, Mode::Full);
                self.scroll_list = true;
            }
        }
        let in_search = ctx.memory(|m| m.has_focus(search_id()));
        if self.mode == Mode::Quick || in_search {
            for (key, delta) in [(Key::ArrowDown, 1), (Key::ArrowUp, -1), (Key::PageDown, 8), (Key::PageUp, -8)] {
                if pressed(Modifiers::NONE, key) {
                    self.move_selection(delta);
                }
            }
        }
    }

    /// Champ de recherche, sans cadre.
    fn search_box(&mut self, ui: &mut egui::Ui, rect: Rect, size: f32) {
        let icon_at = rect.left_center() + vec2(10.0, 0.0);
        ui.painter().text(icon_at, Align2::LEFT_CENTER, icon::SEARCH, theme::icons(size + 5.0), theme::TEXT);
        let field = Rect::from_min_max(rect.min + vec2(size + 24.0, 1.0), rect.max - vec2(8.0, 1.0));
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(field));
        let out = egui::TextEdit::singleline(&mut self.query)
            .id(search_id())
            .font(theme::body(size))
            .text_color(theme::INK)
            .hint_text(RichText::new(tr("Search or #tag", "Rechercher ou #tag")).font(theme::body(size)).color(theme::TEXT))
            .frame(egui::Frame::NONE)
            .align(Align2::LEFT_CENTER)
            .min_size(field.size())
            .desired_width(field.width())
            .show(&mut inner);
        if std::mem::take(&mut self.focus_search) {
            out.response.request_focus();
            let all = egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(self.query.chars().count()),
            );
            let mut state = out.state;
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), search_id());
        }
        if out.response.changed() {
            self.query_changed();
        }
    }

    /// Liste de fiches par sections, sur le verre.
    fn list(&mut self, ui: &mut egui::Ui) {
        if self.hits.ids.is_empty() {
            let (title, hint) = if self.index.len() == 0 {
                (tr("No notes", "Aucune fiche"), tr("Press Ctrl+N to create one.", "Ctrl+N pour créer la première."))
            } else {
                (tr("No results", "Aucun résultat"), tr("Ctrl+N to make it a note.", "Ctrl+N pour en faire une fiche."))
            };
            let at = ui.max_rect().min + vec2(12.0, 10.0);
            ui.painter().text(at, Align2::LEFT_TOP, title, theme::bold(14.0), theme::INK);
            ui.painter().text(at + vec2(0.0, 22.0), Align2::LEFT_TOP, hint, theme::body(14.0), theme::TEXT);
            return;
        }
        let selected = self.selected();
        let (mut clicked, mut chosen) = (None, None);
        let quick = self.mode == Mode::Quick;
        let area = egui::ScrollArea::vertical()
            .id_salt("liste")
            .auto_shrink(false)
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
        area.show_viewport(ui, |ui, view| {
            let count = self.hits.ids.len();
            let total = ROW * count as f32 + GROUP_HEADER * self.groups.len() as f32;
            ui.set_height(total);
            let opacity = |y: f32| {
                theme::edge_opacity(y - view.min.y, view.height(), view.min.y, total - view.max.y)
            };
            let origin = ui.max_rect().min;
            let width = ui.max_rect().width();
            let row_rect =
                |y: f32, i: usize| Rect::from_min_size(origin + vec2(0.0, y + ROW * i as f32), vec2(width, ROW));
            let scroll = std::mem::take(&mut self.scroll_list);
            let mut y = 0.0;
            for (name, rows) in &self.groups {
                if y < view.max.y && y + GROUP_HEADER > view.min.y {
                    let at = origin + vec2(12.0, y + 18.0);
                    let color = theme::TEXT.gamma_multiply(opacity(y + 18.0));
                    ui.painter().text(at, Align2::LEFT_CENTER, name, theme::medium(12.0), color);
                }
                y += GROUP_HEADER;
                let ids = &self.hits.ids[rows.clone()];
                if let Some(i) = ids.iter().position(|&id| scroll && Some(id) == selected) {
                    // Avec l'intitulé de section et la marge du fondu.
                    let target = row_rect(y, i).expand2(vec2(0.0, 40.0));
                    ui.scroll_to_rect_animation(target, None, egui::style::ScrollAnimation::none());
                }
                let first = ((view.min.y - y) / ROW).max(0.0) as usize;
                let last = (((view.max.y - y) / ROW).ceil().max(0.0) as usize).min(ids.len());
                for (i, &id) in ids.iter().enumerate().take(last).skip(first) {
                    let Some(note) = self.index.get(id) else { continue };
                    let rect = row_rect(y, i);
                    let response = ui.interact(rect, ui.scope_id().with(id), Sense::click());
                    let is_selected = selected == Some(id);
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, true, is_selected, display_title(note))
                    });
                    let top = y + ROW * i as f32;
                    if is_selected || response.hovered() || response.context_menu_opened() {
                        let shade = if is_selected { 0.1 } else { 0.05 };
                        ui.painter().rect_filled(rect, 8.0, theme::shade(shade * opacity(top + ROW / 2.0)));
                    }
                    let fade = |line: f32| opacity(top + line);
                    paint_row(ui, rect.shrink2(vec2(12.0, 0.0)), note, &self.hits.terms, fade);
                    theme::focus_ring(ui, &response, rect);
                    if response.clicked() || response.secondary_clicked() {
                        clicked = Some(id);
                    }
                    response.context_menu(|ui| {
                        if let Some(action) = note_menu(ui, note.pinned, quick) {
                            chosen = Some((id, action));
                        }
                    });
                }
                y += ROW * ids.len() as f32;
            }
        });
        if let Some(id) = clicked {
            self.select(id);
        }
        if let Some((id, action)) = chosen {
            self.run(ui.ctx(), id, action);
        }
    }

    fn run(&mut self, ctx: &egui::Context, id: i64, action: Action) {
        self.select(id);
        // Un enregistrement raté garde l'autre fiche ouverte : ne pas agir sur elle.
        let Some(note) = self.note.as_ref().filter(|n| n.id == id) else { return };
        match action {
            Action::Open => self.open_full = true,
            Action::Copy => ctx.copy_text(markdown::without_images(&note.body).into_owned()),
            Action::Pin => self.toggle_pin(),
            Action::Delete => self.delete(),
        }
    }

    fn preview(&mut self, ui: &mut egui::Ui) {
        let Some(note) = &self.note else { return };
        let scroll = std::mem::take(&mut self.scroll_text);
        let mut area = paper_scroll("apercu");
        if scroll {
            area = area.vertical_scroll_offset(0.0);
        }
        let out = area.show(ui, |ui| {
            ui.add_space(28.0);
            ui.label(RichText::new(display_title(note)).font(theme::bold(24.0)).color(theme::INK));
            let tags: Vec<String> = split_tags(&note.tags).map(|t| format!("#{t}")).collect();
            if !tags.is_empty() {
                ui.label(RichText::new(tags.join("   ")).color(theme::MUTED));
            }
            ui.add_space(8.0);
            let doc = markdown::parse(&note.body);
            let width = ui.available_width();
            let scale = ui.ctx().pixels_per_point();
            let height = |id| self.images.line_height(id, width, scale);
            let job = markdown::layout(&note.body, &doc, &highlights(&note.body, &self.hits.terms), width, None, height);
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            let under = ui.painter().add(egui::Shape::Noop);
            let origin = ui.add(egui::Label::new(galley.clone()).selectable(true)).rect.min;
            ui.painter().set(under, markdown::code_boxes(&note.body, &doc, &galley, origin, width));
            markdown::checkboxes(ui, &note.body, &doc, &galley, origin);
            self.images.paint(ui, &self.store, &note.body, &doc, &galley, origin, width, false);
            markdown::copy_buttons(ui, &note.body, &doc, &galley, origin, width);
            if scroll {
                scroll_to_match(ui, &note.body, &self.hits.terms, &galley, origin);
            }
            links(ui, &note.body);
            ui.add_space(28.0);
        });
        theme::fade_edges(&out, |rect, top, bottom| theme::paper_fade(ui, rect, top, bottom));
    }

    /// État de l'enregistrement, épingle et suppression, à gauche des boutons de fenêtre.
    fn note_actions(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let Some(note) = &self.note else { return };
        let state = match (self.edited.is_some(), note.id) {
            (true, _) => tr("Editing…", "Modification…"),
            (false, 0) => tr("Draft", "Brouillon"),
            _ => tr("Saved", "Enregistré"),
        };
        let pinned = note.pinned;
        let layout = egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::right_to_left(Align::Center));
        ui.scope_builder(layout, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if theme::icon_button(ui, icon::DELETE, tr("Delete", "Supprimer"), theme::TEXT, false).clicked() {
                self.delete();
            }
            let (glyph, label) =
                (icon::PIN, if pinned { tr("Unpin", "Ne plus épingler") } else { tr("Pin to the top of the list", "Épingler en haut de la liste") });
            if theme::icon_button(ui, glyph, label, theme::TEXT, pinned).clicked() {
                self.toggle_pin();
            }
            ui.add_space(8.0);
            ui.label(RichText::new(state).font(theme::body(13.0)).color(theme::MUTED));
        });
    }

    /// Étiquettes sous le titre. Un clic cherche l'étiquette ; la croix la retire.
    fn note_tags(&mut self, ui: &mut egui::Ui) {
        let Some(note) = &mut self.note else { return };
        let (mut changed, mut wanted) = (false, None);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
            let mut tags: Vec<String> = split_tags(&note.tags).map(String::from).collect();
            let mut removed = None;
            for (i, tag) in tags.iter().enumerate() {
                let text = format!("#{tag}");
                let label = trf!("Search {text}", "Chercher {text}");
                let button = theme::text_button(ui, &text, &label, theme::body(14.0), theme::MUTED);
                if button.clicked() {
                    wanted = Some(text);
                }
                let (rect, cross) = ui.allocate_exact_size(vec2(18.0, 24.0), Sense::click());
                cross.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, trf!("Remove #{tag}", "Retirer #{tag}")));
                let near = ui.rect_contains_pointer(button.rect.union(rect));
                if near || cross.has_focus() {
                    let color = if cross.hovered() || cross.has_focus() { theme::DANGER } else { theme::MUTED };
                    let (c, stroke) = (rect.center() - vec2(1.0, -1.0), Stroke::new(1.3, color));
                    ui.painter().line_segment([c - vec2(3.0, 3.0), c + vec2(3.0, 3.0)], stroke);
                    ui.painter().line_segment([c + vec2(-3.0, 3.0), c + vec2(3.0, -3.0)], stroke);
                }
                if cross.on_hover_text(tr("Remove", "Retirer")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    removed = Some(i);
                }
            }
            if let Some(i) = removed {
                tags.remove(i);
                note.tags = tags.join(", ");
                changed = true;
            }
            let Some(text) = &mut self.new_tag else {
                if theme::text_button(ui, "+ tag", tr("Add a tag", "Ajouter une étiquette"), theme::body(14.0), theme::MUTED).clicked() {
                    self.new_tag = Some(String::new());
                    self.focus_tag = true;
                }
                return;
            };
            let field = ui.add(
                egui::TextEdit::singleline(text)
                    .id_salt("nouveau-tag")
                    .hint_text(RichText::new(tr("work, how-to", "rh, procédure")).color(theme::MUTED))
                    .frame(egui::Frame::new().fill(theme::SOFT).corner_radius(6))
                    .margin(egui::Margin::symmetric(8, 3))
                    .desired_width(130.0),
            );
            if std::mem::take(&mut self.focus_tag) {
                field.request_focus();
            } else if field.lost_focus() {
                let cancelled = ui.input(|i| i.key_pressed(Key::Escape));
                let known: Vec<String> = split_tags(&note.tags).map(fold).collect();
                let added: Vec<&str> = split_tags(text).filter(|t| !known.contains(&fold(t))).collect();
                if !cancelled && !added.is_empty() {
                    let all: Vec<&str> = split_tags(&note.tags).chain(added).collect();
                    note.tags = all.join(", ");
                    changed = true;
                }
                self.new_tag = None;
            }
        });
        if changed {
            self.edited = Some(Instant::now());
        }
        if let Some(tag) = wanted {
            // Garder la fiche affichée : c'est la liste que l'on veut voir changer.
            self.commit();
            self.query = tag;
            self.search();
            self.scroll_list = true;
        }
    }

    fn editor(&mut self, ui: &mut egui::Ui) {
        let panel = ui.max_rect();
        let width = (panel.width() - 64.0).min(580.0);
        let column = Rect::from_center_size(panel.center(), vec2(width, panel.height()));
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(column));
        let ui = &mut ui;
        if self.note.is_none() {
            self.welcome(ui, column);
            return;
        }
        let scroll = std::mem::take(&mut self.scroll_text);
        let mut area = paper_scroll("texte");
        if scroll {
            area = area.vertical_scroll_offset(0.0);
        }
        let out = area.show(ui, |ui| {
            self.note_title(ui, width);
            self.note_tags(ui);
            ui.add_space(8.0);
            self.note_body(ui, width, scroll);
            ui.add_space(32.0);
        });
        theme::fade_edges(&out, |rect, top, bottom| theme::paper_fade(ui, rect, top, bottom));
    }

    fn welcome(&mut self, ui: &mut egui::Ui, column: Rect) {
        if self.index.len() > 0 {
            let hint = tr("Choose a note, or press Ctrl+N to create one.", "Choisis une fiche, ou Ctrl+N pour en créer une.");
            let at = column.center() - vec2(0.0, TITLE_BAR / 2.0);
            ui.painter().text(at, Align2::CENTER_CENTER, hint, theme::body(16.0), theme::MUTED);
            return;
        }
        let block = Rect::from_center_size(column.center() - vec2(0.0, TITLE_BAR / 2.0), vec2(380.0, 170.0));
        let layout = egui::UiBuilder::new().max_rect(block).layout(egui::Layout::top_down(Align::Center));
        ui.scope_builder(layout, |ui| {
            ui.label(RichText::new(tr("Your first note", "Ta première fiche")).font(theme::bold(26.0)).color(theme::INK));
            ui.add_space(4.0);
            let text = tr("A procedure, a contact, an acronym: write it down here, then find it by typing a few letters.", "Une procédure, un contact, un acronyme : note-le ici, puis retrouve-le en tapant quelques lettres.");
            ui.label(RichText::new(text).font(theme::body(16.0)).line_height(Some(26.0)));
            ui.add_space(12.0);
            if theme::primary_button(ui, tr("Create a note", "Créer une fiche")).clicked() {
                self.new_note("");
            }
        });
    }

    fn note_title(&mut self, ui: &mut egui::Ui, width: f32) {
        let Some(note) = &mut self.note else { return };
        let mut title_layout = |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap: f32| {
            let format = egui::TextFormat {
                font_id: theme::bold(30.0),
                color: theme::INK,
                extra_letter_spacing: -0.6,
                line_height: Some(38.0),
                ..Default::default()
            };
            let mut job = LayoutJob::single_section(text.as_str().to_owned(), format);
            job.wrap.max_width = wrap;
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let id = egui::Id::unique(("titre", self.editor));
        if ui.memory(|m| m.has_focus(id)) {
            // Du titre au texte directement, sans passer par les étiquettes.
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab)) {
                ui.memory_mut(|m| m.request_focus(body_id(self.editor)));
            } else if ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Tab)) {
                ui.memory_mut(|m| m.request_focus(search_id()));
            }
        }
        let title = ui.add(
            egui::TextEdit::multiline(&mut note.title)
                .id(id)
                .lock_focus(true)
                .hint_text(RichText::new(tr("Title", "Titre")).font(theme::bold(30.0)).color(theme::MUTED))
                .return_key(None)
                .desired_rows(1)
                .margin(egui::Margin::ZERO)
                .frame(egui::Frame::NONE)
                .desired_width(width)
                .layouter(&mut title_layout),
        );
        if title.changed() {
            self.edited = Some(Instant::now());
            if note.title.contains(['\n', '\r']) {
                note.title = note.title.replace("\r\n", " ").replace(['\n', '\r'], " ");
            }
        }
        if std::mem::take(&mut self.focus_title) {
            title.request_focus();
        }
    }

    fn note_body(&mut self, ui: &mut egui::Ui, width: f32, scroll: bool) {
        let Some(note) = &mut self.note else { return };
        let terms = &self.hits.terms;
        let id = body_id(self.editor);
        let cursor = |ui: &egui::Ui| {
            let focused = ui.ctx().memory(|m| m.has_focus(id));
            let state = egui::TextEdit::load_state(ui.ctx(), id).filter(|_| focused)?;
            Some(state.cursor.char_range()?.primary.index)
        };
        let mut changed = focused_image_edit(ui, id, self.editor, &mut note.body);
        let before = cursor(ui);
        let scale = ui.ctx().pixels_per_point();
        let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap: f32| {
            let text = text.as_str();
            let byte = before.map(|c| text.char_indices().nth(c.into()).map_or(text.len(), |(i, _)| i));
            let job = markdown::layout(text, &markdown::parse(text), &highlights(text, terms), wrap, byte, |id| {
                self.images.line_height(id, width, scale)
            });
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let under = ui.painter().add(egui::Shape::Noop);
        let height = (ui.clip_rect().max.y - ui.cursor().min.y - 40.0).max(160.0);
        let out = egui::TextEdit::multiline(&mut note.body)
            .id(id)
            .hint_text(
                RichText::new(tr("Write your note…   # heading   ``` code ```   - [ ] to do", "Écris ta fiche…   # titre   ``` code ```   - [ ] à faire"))
                    .font(theme::body(16.0))
                    .color(theme::MUTED),
            )
            .margin(egui::Margin::ZERO)
            .frame(egui::Frame::NONE)
            .desired_width(width)
            .min_size(vec2(width, height))
            .layouter(&mut layouter)
            .show(ui);
        changed |= out.response.changed();
        if let Some(at) = cursor(ui) {
            let (at, from) = (at.into(), before.map_or(0, Into::into));
            let mut moved = at;
            if out.response.changed() {
                moved = markdown::isolate_images(&mut note.body, at);
            }
            moved = outside_image(&note.body, moved, from);
            if moved != at {
                set_cursor(ui.ctx(), self.editor, moved);
            }
        }
        if cursor(ui) != before {
            ui.ctx().request_repaint(); // montrer les symboles de la nouvelle ligne
        }
        // Le texte peut venir de changer : n'habiller que ce qui est mis en page.
        if out.galley.job.text == note.body {
            let doc = markdown::parse(&note.body);
            let boxes = markdown::code_boxes(&note.body, &doc, &out.galley, out.galley_pos, width);
            ui.painter().set(under, boxes);
            markdown::copy_buttons(ui, &note.body, &doc, &out.galley, out.galley_pos, width);
            if let Some((at, checked)) = markdown::checkboxes(ui, &note.body, &doc, &out.galley, out.galley_pos) {
                markdown::toggle(&mut note.body, at, checked);
                changed = true;
            }
            let (body, galley) = (&note.body, &out.galley);
            let removed = self.images.paint(ui, &self.store, body, &doc, galley, out.galley_pos, width, true);
            if let Some(line) = removed {
                remove_line(&mut note.body, line);
                changed = true;
            }
        }
        if scroll {
            scroll_to_match(ui, &note.body, terms, &out.galley, out.galley_pos);
        }
        links(ui, &note.body);
        if changed {
            self.edited = Some(Instant::now());
        }
    }

    /// Erreurs et annulation, dans un bandeau flottant en bas de la fenêtre.
    fn messages(&mut self, ctx: &egui::Context) {
        if self.deleted.as_ref().is_some_and(|d| d.1.elapsed() >= UNDO_DELAY) {
            self.deleted = None;
        }
        if self.message.is_none() && self.deleted.is_none() {
            return;
        }
        let button = |text: &str| {
            egui::Button::new(RichText::new(text).color(theme::INK)).fill(theme::PAPER)
        };
        egui::Area::new(egui::Id::unique("messages"))
            .order(egui::Order::Tooltip) // au-dessus des réglages
            .anchor(Align2::CENTER_BOTTOM, [0.0, -28.0])
            .show(ctx, |ui| {
                egui::Frame::new().fill(theme::INK).corner_radius(10).inner_margin(egui::Margin::symmetric(14, 9)).show(
                    ui,
                    |ui| {
                        ui.set_max_width(520.0);
                        ui.spacing_mut().interact_size.y = 32.0; // centre le texte face au bouton
                        if let Some(error) = self.message.clone() {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(error).color(theme::PAPER));
                                if ui.add(button("OK")).clicked() {
                                    self.message = None;
                                }
                            });
                        }
                        if let Some((note, at)) = &self.deleted {
                            ui.ctx().request_repaint_after(UNDO_DELAY.saturating_sub(at.elapsed()));
                            let title: String = display_title(note).chars().take(48).collect();
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(trf!("“{title}” deleted", "« {title} » supprimée")).color(theme::PAPER));
                                if ui.add(button(tr("Undo", "Annuler"))).clicked() {
                                    self.undo_delete();
                                }
                            });
                        }
                    },
                );
            });
    }

    fn quick_ui(&mut self, ui: &mut egui::Ui) {
        let all = ui.ctx().content_rect();
        self.glass.paint(ui, all);
        let search = Rect::from_min_size(all.min, vec2(all.width(), 64.0));
        self.search_box(ui, search.shrink2(vec2(14.0, 0.0)), 20.0);

        let sheet = Rect::from_min_max(pos2(all.min.x + SIDE_WIDTH, search.max.y), all.max);
        let corner = egui::CornerRadius { nw: 12, ..Default::default() };
        ui.painter().rect_filled(sheet, corner, theme::PAPER);

        let mut x = all.min.x + 24.0;
        for (keys, action) in [(tr("Enter", "Entrée"), tr("open", "ouvrir")), (tr("Ctrl+Enter", "Ctrl+Entrée"), tr("copy", "copier"))] {
            let at = pos2(x, all.max.y - 21.0);
            let keys = ui.painter().text(at, Align2::LEFT_CENTER, keys, theme::bold(12.0), theme::TEXT);
            let at = pos2(keys.max.x + 4.0, at.y);
            x = ui.painter().text(at, Align2::LEFT_CENTER, action, theme::body(12.0), theme::TEXT).max.x + 16.0;
        }
        let list = Rect::from_min_max(
            pos2(all.min.x + 12.0, search.max.y),
            pos2(sheet.min.x - 12.0, all.max.y - 40.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| self.list(ui));
        ui.scope_builder(egui::UiBuilder::new().max_rect(sheet.shrink2(vec2(32.0, 0.0))), |ui| self.preview(ui));
    }

    fn full_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let all = ctx.content_rect();
        let side = Rect::from_min_size(all.min, vec2(SIDE_WIDTH, all.height()));
        let sheet = Rect::from_min_max(pos2(side.max.x, all.min.y), all.max);
        self.glass.paint(ui, side);
        ui.painter().rect_filled(sheet, 0.0, theme::PAPER);

        // En premier : les boutons posés dessus restent prioritaires.
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let bar = Rect::from_min_size(all.min, vec2(all.width(), TITLE_BAR));
        let bar = ui.interact(bar, egui::Id::unique("barre-titre"), Sense::click_and_drag());
        if bar.double_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        } else if bar.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }

        let inside = Rect::from_min_max(side.min + vec2(12.0, 16.0), side.max - vec2(12.0, 12.0));
        let search = Rect::from_min_size(inside.min, vec2(inside.width() - 40.0, 36.0));
        let focused = ctx.memory(|m| m.has_focus(search_id()));
        ui.painter().rect_filled(search, 8.0, theme::shade(0.07));
        if focused {
            ui.painter().rect_stroke(search, 8.0, Stroke::new(1.0, theme::shade(0.45)), StrokeKind::Inside);
        }
        self.search_box(ui, search, 14.0);
        let new = Rect::from_min_size(pos2(inside.max.x - 36.0, inside.min.y), vec2(36.0, 36.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(new), |ui| {
            if theme::icon_button(ui, icon::ADD, tr("New note (Ctrl+N)", "Nouvelle fiche (Ctrl+N)"), theme::INK, false).clicked() {
                self.new_note("");
            }
        });

        let settings = Rect::from_min_max(pos2(inside.min.x, inside.max.y - 36.0), inside.max);
        let response = ui.interact(settings, egui::Id::unique("reglages"), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Settings", "Réglages")));
        if response.hovered() {
            ui.painter().rect_filled(settings, 8.0, theme::shade(0.05));
        }
        theme::focus_ring(ui, &response, settings);
        let at = settings.left_center() + vec2(12.0, 0.0);
        ui.painter().text(at, Align2::LEFT_CENTER, icon::TUNE, theme::icons(19.0), theme::TEXT);
        ui.painter().text(at + vec2(30.0, 0.0), Align2::LEFT_CENTER, tr("Settings", "Réglages"), theme::body(14.0), theme::TEXT);
        if response.clicked() {
            self.settings_open = true;
            self.autostart = platform::autostart();
        }

        let list = Rect::from_min_max(
            pos2(inside.min.x, search.max.y + 6.0),
            pos2(inside.max.x, settings.min.y - 6.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| self.list(ui));

        let text = Rect::from_min_max(pos2(sheet.min.x, all.min.y + TITLE_BAR), sheet.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(text), |ui| self.editor(ui));

        let caption = |i: f32| {
            let min = pos2(all.max.x - theme::CAPTION_WIDTH * i, all.min.y);
            Rect::from_min_size(min, vec2(theme::CAPTION_WIDTH, 36.0))
        };
        let actions = Rect::from_min_max(pos2(sheet.min.x, all.min.y), pos2(caption(3.0).min.x - 8.0, all.min.y + 36.0));
        self.note_actions(ui, actions);
        if theme::caption_button(ui, caption(3.0), Caption::Minimize) {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
        if theme::caption_button(ui, caption(2.0), if maximized { Caption::Restore } else { Caption::Maximize }) {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        }
        if theme::caption_button(ui, caption(1.0), Caption::Close) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if self.settings_open {
            self.settings(&ctx);
        }
        if !maximized {
            resize_edges(&ctx, all);
        }
    }

    fn settings(&mut self, ctx: &egui::Context) {
        let frame = egui::Frame::window(&ctx.global_style()).inner_margin(egui::Margin::symmetric(24, 22));
        let modal = egui::Modal::new(egui::Id::unique("fenetre-reglages")).backdrop_color(theme::shade(0.28)).frame(frame);
        let shown = modal.show(ctx, |ui| {
            ui.set_width(392.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Settings", "Réglages")).font(theme::bold(18.0)).color(theme::INK));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if theme::text_button(ui, tr("Close", "Fermer"), tr("Close settings", "Fermer les réglages"), theme::medium(14.0), theme::TEXT).clicked() {
                        ui.close();
                    }
                });
            });
            ui.add_space(4.0);
            if let Some(e) = &self.hotkey_error {
                ui.colored_label(theme::DANGER, trf!("Shortcut {}: {e}", "Raccourci {} : {e}", lang::keys(HOTKEYS[self.hotkey].0)));
            }
            ui.spacing_mut().interact_size.y = 34.0; // centre le texte face au menu
            if let Some(choice) = key_row(ui, tr("Open the quick bar", "Ouvrir la barre rapide"), &HOTKEYS, self.hotkey) {
                match self.platform.set_hotkey(Shortcut::Quick, HOTKEYS[choice].1) {
                    Ok(()) => {
                        self.hotkey = choice;
                        self.hotkey_error = None;
                        self.save_setting("hotkey", HOTKEYS[choice].1);
                    }
                    Err(e) => self.message = Some(trf!("{}: {e}", "{} : {e}", lang::keys(HOTKEYS[choice].0))),
                }
            }
            if let Some(choice) = key_row(ui, tr("Save what I copied", "Noter ce que j'ai copié"), &CAPTURE_KEYS, self.capture_key) {
                match self.platform.set_hotkey(Shortcut::Capture, CAPTURE_KEYS[choice].1) {
                    Ok(()) => {
                        self.capture_key = choice;
                        self.save_setting("capture_key", CAPTURE_KEYS[choice].1);
                    }
                    Err(e) => self.message = Some(trf!("{}: {e}", "{} : {e}", lang::keys(CAPTURE_KEYS[choice].0))),
                }
            }
            self.backup_row(ui);
            if theme::check_row(ui, &mut self.hide_on_blur, tr("Close the bar when I click elsewhere", "Fermer la barre si je clique ailleurs")).changed() {
                self.save_setting("hide_on_blur", if self.hide_on_blur { "1" } else { "0" });
            }
            if theme::check_row(ui, &mut self.autostart, tr("Start KwikNote with Windows", "Lancer KwikNote avec Windows")).changed() {
                if let Err(e) = platform::set_autostart(self.autostart) {
                    self.message = Some(trf!("Start with Windows: {e}", "Démarrage automatique : {e}"));
                    self.autostart = platform::autostart();
                }
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(tr("Open folder", "Ouvrir le dossier")).on_hover_text(self.store.dir().display().to_string()).clicked() {
                    self.open_folder(self.store.dir().to_owned());
                }
                if ui.button(tr("Export", "Exporter")).on_hover_text(tr("One Markdown file per note", "Un fichier Markdown par fiche")).clicked() {
                    self.commit();
                    let dir = self.store.dir().join(format!("export-{}-{}", crate::store::date(now()), now()));
                    match exchange::export(&self.store, self.index.notes(), &dir) {
                        Ok(()) => self.open_folder(dir),
                        Err(e) => self.message = Some(trf!("Export failed: {e}", "Export impossible : {e}")),
                    }
                }
                if ui.button(tr("Import", "Importer")).on_hover_text(tr("A backup, or Markdown files", "Une sauvegarde, ou des fichiers Markdown")).clicked() {
                    self.pick = Some(Pick::FilesToImport);
                }
                if ui.button(tr("Quit", "Quitter")).clicked() {
                    self.quit(ctx);
                }
            });
        });
        if shown.should_close() {
            self.settings_open = false;
        }
    }

    /// Dossier où garder une copie des fiches, hors de cet ordinateur si possible.
    fn backup_row(&mut self, ui: &mut egui::Ui) {
        let mut removed = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Also back up to", "Sauvegarder aussi dans")).color(theme::INK));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let Some(dir) = &self.backup_dir else {
                    if ui.button(tr("Choose a folder", "Choisir un dossier")).on_hover_text(tr("OneDrive or a USB stick, for example", "OneDrive ou clé USB, par exemple")).clicked() {
                        self.pick = Some(Pick::BackupFolder);
                    }
                    return;
                };
                removed = theme::icon_button(ui, icon::DELETE, tr("Stop backing up there", "Ne plus y sauvegarder"), theme::TEXT, false).clicked();
                let name = dir.file_name().unwrap_or(dir.as_os_str()).to_string_lossy();
                let button = egui::Button::new(name).truncate();
                if ui.add(button).on_hover_text(dir.display().to_string()).clicked() {
                    self.pick = Some(Pick::BackupFolder);
                }
            });
        });
        if removed {
            self.set_backup_dir(None);
        }
    }

    fn open_folder(&mut self, dir: PathBuf) {
        if let Err(e) = platform::open_folder(&dir) {
            self.message = Some(trf!("{}: {e}", "{} : {e}", dir.display()));
        }
    }

    fn save_setting(&mut self, key: &str, value: &str) {
        if let Err(e) = self.store.set_setting(key, value) {
            self.message = Some(trf!("Setting not saved: {e}", "Réglage non enregistré : {e}"));
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.handle_signals(ctx, frame.winit_window().map(|w| &**w));
        self.receive_news(ctx);
        if let Some(at) = self.edited {
            match AUTOSAVE.checked_sub(at.elapsed()) {
                Some(left) if !left.is_zero() => ctx.request_repaint_after(left),
                _ => self.commit(),
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let window = frame.winit_window().cloned();
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            self.commit();
            if self.platform.can_hide() || self.edited.is_some() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                if self.edited.is_none() {
                    self.hide(&ctx);
                }
            }
        }
        if self.mode == Mode::Quick && self.visible {
            // L'état réel : quitter le plein écran signale une perte de focus passagère.
            let focused = window.as_deref().is_some_and(Window::has_focus);
            if self.was_focused && !focused && self.hide_on_blur {
                self.hide(&ctx);
            }
            self.was_focused |= focused;
        }
        if std::mem::take(&mut self.open_full) {
            self.show(&ctx, window.as_deref(), Mode::Full);
        }
        self.shortcuts(&ctx, window.as_deref());
        self.pasted_and_dropped(&ctx);
        if let (Some(what), Some(w)) = (self.pick.take(), window.as_deref()) {
            let (news, ctx) = (self.news.0.clone(), ctx.clone());
            platform::pick(w, what, move |paths| {
                let _ = news.send(News::Picked(what, paths));
                ctx.request_repaint();
            });
        }
        if self.resized_in != Some(ctx.cumulative_frame_nr()) {
            self.drawn = self.mode;
            if let (Mode::Full, true, Some(w)) = (self.mode, self.visible, window.as_deref()) {
                self.remember_place(w);
            }
        }
        match self.drawn {
            Mode::Quick => self.quick_ui(ui),
            Mode::Full => self.full_ui(ui),
        }
        self.images.zoom(&ctx, &self.store);
        self.messages(&ctx);
    }

    /// Visible un instant quand la fenêtre change de taille : surtout pas de noir.
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        theme::PAPER.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self) {
        self.commit();
        if let Some(dir) = self.backup_dir.as_ref().filter(|_| self.backed_up != Some(self.store.changes())) {
            let _ = exchange::back_up_to(self.store.path(), dir); // le dossier peut être débranché
        }
    }
}

/// Passe par egui, qui déplace et retaille la fenêtre après avoir dessiné l'image en cours :
/// sinon celle-ci s'afficherait à l'ancienne taille, bordée de noir.
/// Barre rapide : au premier plan, sur l'écran de la souris.
fn place(ctx: &egui::Context, w: &Window, mode: Mode, full: Option<(PhysicalPosition<i32>, PhysicalSize<u32>)>, maximized: bool) {
    use egui::WindowLevel;
    let quick = mode == Mode::Quick;
    let send = |command| ctx.send_viewport_cmd(command);
    // egui compte en points ; les calculs se font en pixels, l'échelle variant d'un écran à l'autre.
    let scale = f64::from(ctx.pixels_per_point());
    let to = |pos: PhysicalPosition<i32>| {
        send(ViewportCommand::OuterPosition(pos2((pos.x as f64 / scale) as f32, (pos.y as f64 / scale) as f32)));
    };
    let resize = |width: f64, height: f64| {
        send(ViewportCommand::InnerSize(vec2((width / scale) as f32, (height / scale) as f32)));
    };
    if quick {
        send(ViewportCommand::Maximized(false));
    }
    platform::round_corners(w);
    send(ViewportCommand::WindowLevel(if quick { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal }));
    if let (false, Some((pos, size))) = (quick, full) {
        to(pos);
        resize(size.width.into(), size.height.into());
        send(ViewportCommand::Maximized(maximized));
        return;
    }
    let under_mouse = platform::cursor_position().and_then(|(x, y)| {
        w.available_monitors().find(|m| {
            let (p, s) = (m.position(), m.size());
            (p.x..p.x + s.width as i32).contains(&x) && (p.y..p.y + s.height as i32).contains(&y)
        })
    });
    let Some(monitor) = under_mouse.or_else(|| w.current_monitor()).or_else(|| w.primary_monitor()) else { return };
    let (origin, screen, scale) = (monitor.position(), monitor.size(), monitor.scale_factor());
    let (width, height) = if quick { QUICK_SIZE } else { FULL_SIZE };
    let width = (width * scale).min(screen.width as f64 * 0.95);
    let height = (height * scale).min(screen.height as f64 * 0.85);
    let top = if quick { 0.4 } else { 0.5 };
    // D'abord la position : passer sur un écran d'une autre échelle retaille la fenêtre.
    to(PhysicalPosition::new(
        origin.x + ((screen.width as f64 - width) / 2.0) as i32,
        origin.y + ((screen.height as f64 - height) * top) as i32,
    ));
    resize(width, height);
}

/// Ligne de réglage d'un raccourci ; renvoie le nouveau choix.
fn key_row(ui: &mut egui::Ui, label: &str, keys: &[(&str, &str)], current: usize) -> Option<usize> {
    let mut choice = current;
    ui.horizontal(|ui| {
        let text = ui.label(RichText::new(label).color(theme::INK));
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            egui::ComboBox::from_id_salt(label)
                .width(180.0)
                .selected_text(lang::keys(keys[choice].0))
                .show_ui(ui, |ui| {
                    for (i, (name, _)) in keys.iter().enumerate() {
                        ui.selectable_value(&mut choice, i, lang::keys(name));
                    }
                })
                .response
                .labelled_by(text.id);
        });
    });
    (choice != current).then_some(choice)
}

fn search_id() -> egui::Id {
    egui::Id::unique("champ-recherche")
}

fn display_title(note: &Note) -> &str {
    [note.title.as_str()]
        .into_iter()
        .chain(note.body.lines().filter(|l| markdown::image_ids(l).next().is_none()))
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or(tr("Untitled", "Sans titre"))
}

fn has_extension(path: &Path, known: &[&str]) -> bool {
    path.extension().is_some_and(|e| known.iter().any(|k| e.eq_ignore_ascii_case(k)))
}

/// Place le curseur du texte, compté en caractères.
fn set_cursor(ctx: &egui::Context, editor: u64, at: usize) {
    let id = body_id(editor);
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(at))));
    state.store(ctx, id);
    ctx.request_repaint();
}

/// Retire une ligne entière, retour à la ligne compris.
fn remove_line(text: &mut String, line: Range<usize>) {
    let rest = &text[line.end..];
    let end = line.end + rest.find('\n').map_or(rest.len(), |i| i + 1);
    text.replace_range(line.start..end, "");
}

/// Lignes d'image, en caractères.
fn image_spans(text: &str) -> Vec<Range<usize>> {
    let count = |byte: usize| text[..byte].chars().count();
    markdown::parse(text).images.into_iter().map(|(r, _)| count(r.start)..count(r.end)).collect()
}

/// Le curseur se pose avant ou après une image, jamais dans ses symboles masqués.
fn outside_image(text: &str, at: usize, from: usize) -> usize {
    match image_spans(text).into_iter().find(|s| s.start < at && at < s.end) {
        Some(s) if from >= s.end => s.start,
        Some(s) => s.end,
        None => at,
    }
}

/// Retour arrière juste après une image, ou Suppr juste avant, l'enlève d'un coup.
fn focused_image_edit(ui: &egui::Ui, id: egui::Id, editor: u64, body: &mut String) -> bool {
    let ctx = ui.ctx();
    if !ctx.memory(|m| m.has_focus(id)) || !body.contains("![](img:") {
        return false;
    }
    let range = egui::TextEdit::load_state(ctx, id).and_then(|s| s.cursor.char_range());
    let Some(range) = range.filter(|r| r.is_empty()) else { return false };
    let at: usize = range.primary.index.into();
    let spans = image_spans(body);
    let near = |key, edge: fn(&Range<usize>) -> usize| {
        let index = spans.iter().position(|s| edge(s) == at)?;
        let pressed = [Modifiers::NONE, Modifiers::COMMAND].into_iter().any(|m| ctx.input_mut(|i| i.consume_key(m, key)));
        pressed.then_some(index)
    };
    let Some(index) = near(Key::Backspace, |s| s.end).or_else(|| near(Key::Delete, |s| s.start)) else { return false };
    let line = markdown::parse(body).images[index].0.clone();
    remove_line(body, line);
    set_cursor(ctx, editor, spans[index].start);
    true
}

/// Débuts d'aujourd'hui et d'hier, en heure locale.
struct Days {
    today: i64,
    yesterday: i64,
}

impl Days {
    fn now() -> Self {
        use chrono::{Days as Count, Local, NaiveTime};
        let today = Local::now().date_naive();
        let start = |day: chrono::NaiveDate| {
            let midnight = day.and_time(NaiveTime::MIN).and_local_timezone(Local);
            midnight.earliest().map_or_else(|| day.and_time(NaiveTime::MIN).and_utc().timestamp(), |t| t.timestamp())
        };
        Self { today: start(today), yesterday: start(today.checked_sub_days(Count::new(1)).unwrap_or(today)) }
    }

    fn name(&self, timestamp: i64) -> &'static str {
        match timestamp {
            t if t >= self.today => tr("Today", "Aujourd'hui"),
            t if t >= self.yesterday => tr("Yesterday", "Hier"),
            _ => tr("Older", "Plus ancien"),
        }
    }
}

fn body_id(editor: impl std::hash::Hash + std::fmt::Debug) -> egui::Id {
    egui::Id::unique(("corps", editor))
}

fn paper_scroll(name: &str) -> egui::ScrollArea {
    egui::ScrollArea::vertical()
        .id_salt(name)
        .auto_shrink(false)
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
}

/// Sans cadre Windows, les bords de la fenêtre doivent la redimensionner eux-mêmes.
fn resize_edges(ctx: &egui::Context, all: Rect) {
    use egui::{CursorIcon, viewport::ResizeDirection as D};
    let Some(p) = ctx.input(|i| i.pointer.interact_pos()) else { return };
    let (w, e) = (p.x < all.min.x + EDGE, p.x > all.max.x - EDGE);
    let (n, s) = (p.y < all.min.y + EDGE, p.y > all.max.y - EDGE);
    let (direction, cursor) = match (n, s, w, e) {
        (true, _, true, _) => (D::NorthWest, CursorIcon::ResizeNwSe),
        (true, _, _, true) => (D::NorthEast, CursorIcon::ResizeNeSw),
        (_, true, true, _) => (D::SouthWest, CursorIcon::ResizeNeSw),
        (_, true, _, true) => (D::SouthEast, CursorIcon::ResizeNwSe),
        (true, ..) => (D::North, CursorIcon::ResizeVertical),
        (_, true, ..) => (D::South, CursorIcon::ResizeVertical),
        (_, _, true, _) => (D::West, CursorIcon::ResizeHorizontal),
        (_, _, _, true) => (D::East, CursorIcon::ResizeHorizontal),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}

/// Une ligne de texte autour du premier terme trouvé.
fn snippet(body: &str, terms: &[String]) -> String {
    let body = &*markdown::without_images(body);
    let start = highlights(body, terms).first().map_or(0, |r| r.start);
    let from = body[..start].char_indices().rev().nth(24).map_or(0, |(i, _)| i);
    // Commencer sur un mot entier.
    let from = if from == 0 { 0 } else { body[from..start].find(char::is_whitespace).map_or(from, |i| from + i) };
    let text: String = body[from..].chars().take(140).collect();
    // Sans les symboles de mise en forme.
    let line = text
        .lines()
        .flat_map(|l| {
            let mark = ["```", "- [ ] ", "- [x] ", "### ", "## ", "# "].into_iter().find(|m| l.starts_with(m));
            l[mark.map_or(0, str::len)..].split_whitespace()
        })
        .collect::<Vec<_>>()
        .join(" ")
        .replace('`', "");
    if from > 0 { format!("…{line}") } else { line }
}

/// Une ligne tronquée, avec les termes trouvés surlignés.
#[expect(clippy::too_many_arguments)]
fn paint_line(
    ui: &egui::Ui,
    at: egui::Pos2,
    width: f32,
    text: &str,
    terms: &[String],
    font: FontId,
    color: Color32,
    opacity: f32,
) {
    let color = color.gamma_multiply(opacity);
    let format = egui::TextFormat { font_id: font, color, ..Default::default() };
    let marked =
        egui::TextFormat { background: theme::MARK.gamma_multiply(opacity), background_corner_radius: 3.into(), ..format.clone() };
    let mut job = LayoutJob::default();
    let mut from = 0;
    for r in highlights(text, terms) {
        if from < r.start {
            job.append(&text[from..r.start], 0.0, format.clone());
        }
        job.append(&text[r.clone()], 0.0, marked.clone());
        from = r.end;
    }
    job.append(&text[from..], 0.0, format);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let at = at - vec2(0.0, galley.size().y / 2.0);
    ui.painter().galley(at, galley, color);
}

#[derive(Clone, Copy)]
enum Action {
    Open,
    Copy,
    Pin,
    Delete,
}

/// Menu du clic droit sur une fiche.
fn note_menu(ui: &mut egui::Ui, pinned: bool, quick: bool) -> Option<Action> {
    ui.set_width(190.0);
    ui.spacing_mut().button_padding.x = 10.0;
    ui.spacing_mut().item_spacing.y = 2.0;
    let mut chosen = None;
    let mut item = |ui: &mut egui::Ui, action, label: &str, color| {
        let text = RichText::new(label).font(theme::body(14.0)).color(color);
        let button = egui::Button::new(text).corner_radius(6).min_size(vec2(190.0, 34.0));
        if ui.add(button.right_text("")).clicked() {
            chosen = Some(action);
        }
    };
    if quick {
        item(ui, Action::Open, tr("Open", "Ouvrir"), theme::INK);
    }
    item(ui, Action::Pin, if pinned { tr("Unpin", "Ne plus épingler") } else { tr("Pin", "Épingler") }, theme::INK);
    item(ui, Action::Copy, tr("Copy text", "Copier le texte"), theme::INK);
    item(ui, Action::Delete, tr("Delete", "Supprimer"), theme::DANGER);
    chosen
}

fn paint_row(ui: &egui::Ui, rect: Rect, note: &Note, terms: &[String], fade: impl Fn(f32) -> f32) {
    let line = |y: f32| pos2(rect.min.x, rect.min.y + y);
    paint_line(ui, line(18.0), rect.width(), display_title(note), terms, theme::bold(14.0), theme::INK, fade(18.0));
    let text = snippet(&note.body, terms);
    let text = match text.as_str() {
        "" if markdown::image_ids(&note.body).next().is_some() => "Image",
        "" => tr("Empty note", "Fiche vide"),
        text => text,
    };
    paint_line(ui, line(37.0), rect.width(), text, terms, theme::body(13.0), theme::TEXT, fade(37.0));
}

/// Longue fiche : aller directement au premier passage trouvé.
fn scroll_to_match(ui: &egui::Ui, body: &str, terms: &[String], galley: &egui::Galley, origin: egui::Pos2) {
    let Some(first) = highlights(body, terms).into_iter().next() else { return };
    let at = egui::text::CCursor::new(body[..first.start].chars().count());
    let target = galley.pos_from_cursor(at).translate(origin.to_vec2());
    if target.max.y > ui.clip_rect().max.y {
        ui.scroll_to_rect_animation(target, Some(Align::Center), egui::style::ScrollAnimation::none());
    }
}

fn links(ui: &mut egui::Ui, body: &str) {
    for url in find_links(body) {
        ui.hyperlink(url);
    }
}

fn find_links(body: &str) -> Vec<&str> {
    let mut found: Vec<&str> = Vec::new();
    for word in body.split(|c: char| c.is_whitespace() || "<>\"«»".contains(c)) {
        let Some(start) = word.find("https://").or_else(|| word.find("http://")) else { continue };
        let url = word[start..].trim_end_matches(['.', ',', ';', ':', ')', ']', '!', '?']);
        if !found.contains(&url) && found.len() < 20 {
            found.push(url);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_trimmed_and_unique() {
        let text = "Voir (https://a.fr/x?y=1), puis http://b.fr. Encore https://a.fr/x?y=1";
        assert_eq!(find_links(text), ["https://a.fr/x?y=1", "http://b.fr"]);
    }

    #[test]
    fn days_are_named() {
        let days = Days::now();
        assert_eq!(days.name(now()), tr("Today", "Aujourd'hui"));
        assert_eq!(days.name(days.today - 1), tr("Yesterday", "Hier"));
        assert_eq!(days.name(days.yesterday - 1), tr("Older", "Plus ancien"));
        assert!((23 * 3600..=25 * 3600).contains(&(days.today - days.yesterday)));
    }

    #[test]
    fn snippet_surrounds_match_without_splitting_characters() {
        let body = format!("{} le mot clé ici", "é à ".repeat(50));
        let s = snippet(&body, &["cle".into()]);
        assert!(s.starts_with('…') && s.contains("mot clé ici"), "{s}");
        assert_eq!(snippet("a\n\n b", &[]), "a b");
        assert_eq!(snippet("## Titre\n```\nls\n```\n- [ ] C# `x`", &[]), "Titre ls C# x");
        assert_eq!(snippet("", &["x".into()]), "");
    }
}
