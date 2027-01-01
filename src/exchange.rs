//! Ce qui entre et sort de l'app : sauvegardes, export en Markdown et import.

use crate::images;
use crate::lang::{tr, trf};
use crate::markdown;
use crate::store::{self, Note, Store, date, now};
use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

type Outcome<T> = Result<T, Box<dyn Error>>;

const BACKUPS_KEPT: usize = 7;
/// Avec beaucoup d'images, garder moins de copies pour ne pas remplir le disque.
const LARGE: u64 = 50 * 1024 * 1024;

/// Une seule sauvegarde à la fois, même depuis plusieurs fils.
static BACKUP: Mutex<()> = Mutex::new(());

/// Copie la base dans `dir`, une fois par jour ; `refresh` remplace celle du jour.
/// Les copies les plus anciennes portant le même préfixe sont effacées.
fn back_up(db: &Path, dir: &Path, prefix: &str, refresh: bool) -> Outcome<()> {
    let _guard = BACKUP.lock().unwrap_or_else(|e| e.into_inner());
    let target = dir.join(format!("{prefix}{}.db", date(now())));
    if target.exists() && !refresh {
        return Ok(());
    }
    store::copy(db, &target)?;
    let kept = if std::fs::metadata(&target)?.len() > LARGE { 3 } else { BACKUPS_KEPT };
    let is_dated = |name: &str| {
        let day = name.strip_prefix(prefix).and_then(|n| n.strip_suffix(".db"));
        day.is_some_and(|d| d.len() == 10 && d.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
    };
    let mut old: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| is_dated(&p.file_name().unwrap_or_default().to_string_lossy()))
        .collect();
    old.sort();
    for path in old.iter().rev().skip(kept) {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

/// Sauvegarde du jour, à côté de la base.
pub fn daily_backup(db: &Path) -> Outcome<()> {
    let folder = db.parent().unwrap_or(Path::new("."));
    // Nom français jusqu'à la version 0.2 : continuer dans le même dossier.
    let old = folder.join("sauvegardes");
    let dir = if old.is_dir() { old } else { folder.join(tr("backups", "sauvegardes")) };
    std::fs::create_dir_all(&dir)?;
    back_up(db, &dir, "kwiknote-", false)
}

/// Sauvegarde dans le dossier choisi. Le nom de l'ordinateur évite que deux PC
/// qui partagent ce dossier n'écrasent leurs copies.
pub fn back_up_to(db: &Path, dir: &Path) -> Outcome<()> {
    if !dir.is_dir() {
        return Err(trf!("folder not found, {}", "dossier introuvable, {}", dir.display()).into());
    }
    let computer = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into());
    back_up(db, dir, &format!("KwikNote {computer} "), true)
}

/// Écrit chaque fiche dans un fichier Markdown, et ses images dans `images`.
pub fn export<'a>(store: &Store, notes: impl Iterator<Item = &'a Note>, dir: &Path) -> Outcome<()> {
    std::fs::create_dir_all(dir)?;
    for n in notes {
        let safe: String = n
            .title
            .trim()
            .chars()
            .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '-' } else { c })
            .take(80)
            .collect();
        // L'id garantit un nom unique et évite les noms réservés (CON, NUL…).
        let path = dir.join(format!("{:04} {}.md", n.id, safe.trim_end_matches(['.', ' '])));
        let tags: Vec<String> = crate::search::split_tags(&n.tags).map(|t| format!("#{t}")).collect();
        for id in markdown::image_ids(&n.body) {
            if let Some(picture) = store.image(id)? {
                std::fs::create_dir_all(dir.join("images"))?;
                std::fs::write(dir.join(image_file(id, &picture.data)), picture.data)?;
            }
        }
        let body = markdown::map_images(&n.body, |id| {
            let picture = store.image(id).ok()??;
            Some(format!("![]({})", image_file(id, &picture.data)))
        });
        std::fs::write(path, format!("# {}\n\n{}\n\n{body}\n", n.title.trim(), tags.join(" ")))?;
    }
    Ok(())
}

fn image_file(id: i64, data: &[u8]) -> String {
    format!("images/{id}.{}", if data.starts_with(&[0xFF, 0xD8]) { "jpg" } else { "png" })
}

/// Fiches ajoutées, et nombre de celles qui existaient déjà à l'identique.
pub struct Imported {
    pub notes: Vec<Note>,
    pub known: usize,
}

/// Ajoute les fiches de sauvegardes (`.db`) ou de fichiers texte, sans rien remplacer.
pub fn import<'a>(store: &Store, existing: impl Iterator<Item = &'a Note>, files: &[PathBuf]) -> Outcome<Imported> {
    let key = |n: &Note| (n.title.trim().to_owned(), n.tags.clone(), n.body.trim_end().to_owned());
    let mut seen: HashSet<_> = existing.map(key).collect();
    store.transaction(|| {
        let mut done = Imported { notes: Vec::new(), known: 0 };
        for file in files {
            let is_db = file.extension().is_some_and(|e| e.eq_ignore_ascii_case("db"));
            let read = if is_db { read_database(store, file) } else { read_text(store, file).map(|n| vec![n]) };
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            for mut note in read.map_err(|e| trf!("{name}: {e}", "{name} : {e}"))? {
                if !seen.insert(key(&note)) {
                    done.known += 1;
                    continue;
                }
                note.id = 0;
                store.save(&mut note)?;
                done.notes.push(note);
            }
        }
        Ok(done)
    })
}

fn read_database(store: &Store, file: &Path) -> Outcome<Vec<Note>> {
    // Sur une copie : ouvrir une base peut la modifier, et une sauvegarde doit rester intacte.
    let copy = std::env::temp_dir().join(format!("kwiknote-import-{}.db", std::process::id()));
    std::fs::copy(file, &copy)?;
    let read = || -> Outcome<Vec<Note>> {
        let source = Store::open(&copy).map_err(|_| tr("this is not a KwikNote backup", "ce n'est pas une sauvegarde de KwikNote"))?;
        let mut notes = source.load()?;
        if notes.is_empty() {
            return Err(tr("there are no notes in this file", "aucune fiche dans ce fichier").into());
        }
        let mut moved: HashMap<i64, i64> = HashMap::new();
        for note in &mut notes {
            for id in markdown::image_ids(&note.body) {
                if let (false, Some(picture)) = (moved.contains_key(&id), source.image(id)?) {
                    moved.insert(id, store.add_image(&picture)?);
                }
            }
            note.body = markdown::map_images(&note.body, |id| moved.get(&id).map(|&new| markdown::image_mark(new)));
        }
        Ok(notes)
    };
    let notes = read();
    let _ = std::fs::remove_file(&copy);
    notes
}

fn read_text(store: &Store, file: &Path) -> Outcome<Note> {
    let text = String::from_utf8(std::fs::read(file)?).map_err(|_| tr("this is not a text file", "ce n'est pas un fichier texte"))?;
    let mut note = parse_text(text.trim_start_matches('\u{feff}'), &file.file_stem().unwrap_or_default().to_string_lossy());
    let changed = std::fs::metadata(file)?.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    note.updated = changed.map_or_else(now, |d| d.as_secs() as i64);
    note.created = note.updated;
    let folder = file.parent().unwrap_or(Path::new("."));
    let mut body = String::with_capacity(note.body.len());
    for line in note.body.split_inclusive('\n') {
        match linked_image(line, folder).and_then(|p| images::read(&std::fs::read(p).ok()?)) {
            Some(picture) => {
                body += &markdown::image_mark(store.add_image(&picture)?);
                body += &line[line.trim_end().len()..];
            }
            None => body += line,
        }
    }
    note.body = body;
    Ok(note)
}

/// Fichier désigné par une ligne `![…](chemin)`, seulement s'il est dans le dossier du texte.
fn linked_image(line: &str, folder: &Path) -> Option<PathBuf> {
    let path = line.trim().strip_prefix("![")?.strip_suffix(')')?.split_once("](")?.1;
    let path = PathBuf::from(path.replace("%20", " "));
    let inside = path.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    inside.then(|| folder.join(path)).filter(|p| p.is_file())
}

/// Relit la forme écrite par `export`, ou n'importe quel texte.
fn parse_text(text: &str, name: &str) -> Note {
    let text = text.replace("\r\n", "\n");
    let (first, rest) = text.split_once('\n').unwrap_or((&text, ""));
    let heading = first.strip_prefix('#').filter(|t| t.is_empty() || t.starts_with(' '));
    let (title, mut body) = heading.map_or((name, text.as_str()), |t| (t.trim(), rest));
    let mut tags = String::new();
    if heading.is_some() {
        body = body.strip_prefix('\n').unwrap_or(body);
        let (line, after) = body.split_once('\n').unwrap_or((body, ""));
        let all_tags = line.split_whitespace().all(|w| w.len() > 1 && w.starts_with('#') && !w.starts_with("##"));
        if all_tags {
            tags = crate::search::split_tags(line).collect::<Vec<_>>().join(", ");
            body = after.strip_prefix('\n').unwrap_or(after);
        }
    }
    let body = body.strip_suffix('\n').unwrap_or(body).to_owned();
    Note { title: title.to_owned(), tags, body, ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Picture;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kwiknote-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Une base avec une fiche illustrée, et une autre sans étiquette.
    fn sample(dir: &Path) -> (Store, Vec<Note>) {
        let store = Store::open(&dir.join("kwiknote.db")).unwrap();
        store.add_image(&Picture { data: vec![1], width: 1, height: 1 }).unwrap(); // décale les numéros
        let picture = images::encode(2, 1, vec![9, 8, 7, 255, 1, 2, 3, 255]).unwrap();
        let id = store.add_image(&picture).unwrap();
        let mut notes = vec![
            Note { title: "a/b: c?".into(), tags: "x, y".into(), body: format!("é\n![](img:{id})\n\nfin"), ..Default::default() },
            Note { title: "Seule".into(), body: "\n#1 corps\n".into(), pinned: true, ..Default::default() },
        ];
        notes.iter_mut().for_each(|n| store.save(n).unwrap());
        (store, notes)
    }

    fn check(source: &Store, files: &[PathBuf], dir: &Path) -> Vec<Note> {
        let store = Store::open(dir).unwrap();
        let done = import(&store, [].iter(), files).unwrap();
        assert_eq!((done.notes.len(), done.known), (2, 0));
        let notes = store.load().unwrap();
        let illustrated = notes.iter().find(|n| n.title.starts_with('a')).unwrap();
        let id = markdown::image_ids(&illustrated.body).next().unwrap();
        assert_eq!(store.image(id).unwrap(), source.image(2).unwrap());
        // Une deuxième fois, rien n'est ajouté.
        let again = import(&store, notes.iter(), files).unwrap();
        assert_eq!((again.notes.len(), again.known), (0, 2));
        notes
    }

    #[test]
    fn backup_can_be_imported() {
        let dir = temp("sauvegarde");
        let (store, _) = sample(&dir);
        let chosen = dir.join("clé USB");
        assert!(back_up_to(store.path(), &chosen).is_err());
        std::fs::create_dir(&chosen).unwrap();
        for _ in 0..2 {
            back_up_to(store.path(), &chosen).unwrap();
        }
        let files: Vec<PathBuf> = std::fs::read_dir(&chosen).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(files.len(), 1);
        let before = std::fs::read(&files[0]).unwrap();
        let notes = check(&store, &files, &dir.join("autre.db"));
        assert!(notes.iter().any(|n| n.pinned));
        assert_eq!(std::fs::read(&files[0]).unwrap(), before);
    }

    #[test]
    fn export_can_be_imported() {
        let dir = temp("export");
        let (store, notes) = sample(&dir);
        let out = dir.join("export");
        export(&store, notes.iter(), &out).unwrap();
        let text = std::fs::read_to_string(out.join("0001 a-b- c-.md")).unwrap();
        assert_eq!(text, "# a/b: c?\n\n#x #y\n\né\n![](images/2.png)\n\nfin\n");
        let files = [out.join("0001 a-b- c-.md"), out.join("0002 Seule.md")];
        let back = check(&store, &files, &dir.join("autre.db"));
        for (a, b) in notes.iter().zip(&back) {
            assert_eq!((&a.title, &a.tags), (&b.title, &b.tags));
        }
        assert_eq!(back[1].body, notes[1].body);
    }

    #[test]
    fn plain_text_files_keep_their_name_as_title() {
        let note = parse_text("bonjour\r\n# pas un titre\r\n", "Ma note");
        assert_eq!((note.title.as_str(), note.body.as_str()), ("Ma note", "bonjour\n# pas un titre"));
        let note = parse_text("# Titre\n## Partie\ntexte", "x");
        assert_eq!((note.title.as_str(), note.tags.as_str(), note.body.as_str()), ("Titre", "", "## Partie\ntexte"));
    }

    #[test]
    fn images_outside_the_folder_are_ignored() {
        let dir = temp("lien");
        std::fs::write(dir.join("a b.png"), "").unwrap();
        std::fs::create_dir(dir.join("sous")).unwrap();
        assert_eq!(linked_image("![x](a%20b.png)\n", &dir), Some(dir.join("a b.png")));
        assert_eq!(linked_image("![](../a b.png)", &dir.join("sous")), None);
        assert_eq!(linked_image(&format!("![]({})", dir.join("a b.png").display()), &dir), None);
        assert_eq!(linked_image("![](https://a.fr/b.png)", &dir), None);
    }

    #[test]
    fn a_bad_file_adds_nothing() {
        let dir = temp("faux");
        let (store, notes) = sample(&dir);
        let (good, bad) = (dir.join("bon.md"), dir.join("faux.db"));
        std::fs::write(&good, "# Bonne\n").unwrap();
        std::fs::write(&bad, "pas une base, mais un texte assez long pour tromper quelqu'un".repeat(20)).unwrap();
        assert!(import(&store, notes.iter(), &[good, bad]).is_err());
        assert_eq!(store.load().unwrap().len(), 2);
    }

    #[test]
    fn old_backups_rotate() {
        let dir = temp("rotation");
        let (store, _) = sample(&dir);
        let b = dir.join("sauvegardes");
        std::fs::create_dir(&b).unwrap();
        for d in 1..=9 {
            std::fs::write(b.join(format!("kwiknote-2020-01-0{d}.db")), "").unwrap();
        }
        std::fs::write(b.join("kwiknote-important.db"), "").unwrap();
        daily_backup(store.path()).unwrap();
        daily_backup(store.path()).unwrap();
        assert_eq!(std::fs::read_dir(&b).unwrap().count(), BACKUPS_KEPT + 1);
        let copy = Store::open(&b.join(format!("kwiknote-{}.db", date(now())))).unwrap();
        assert_eq!(copy.load().unwrap().len(), 2);
    }
}
