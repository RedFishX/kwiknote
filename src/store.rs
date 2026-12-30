//! Stockage local : un fichier SQLite, avec une sauvegarde par jour.

use rusqlite::{Connection, OptionalExtension, Result, params};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const BACKUPS_KEPT: usize = 7;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    /// 0 tant que la fiche n'a pas été enregistrée.
    pub id: i64,
    pub title: String,
    pub tags: String,
    pub body: String,
    pub created: i64,
    pub updated: i64,
    pub pinned: bool,
}

impl Note {
    pub fn is_blank(&self) -> bool {
        [&self.title, &self.tags, &self.body].iter().all(|s| s.trim().is_empty())
    }
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Date UTC au format AAAA-MM-JJ.
pub fn date(timestamp: i64) -> String {
    let z = timestamp.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

pub struct Store {
    db: Connection,
    dir: PathBuf,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        db.busy_timeout(std::time::Duration::from_secs(2))?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS notes (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL, tags TEXT NOT NULL, body TEXT NOT NULL,
                created INTEGER NOT NULL, updated INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )?;
        // Bases créées avant l'épinglage.
        let has_pin: bool = db.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info('notes') WHERE name = 'pinned')",
            [],
            |r| r.get(0),
        )?;
        if !has_pin {
            db.execute_batch("ALTER TABLE notes ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0")?;
        }
        Ok(Self { db, dir: path.parent().unwrap_or(Path::new(".")).to_owned() })
    }

    /// Copie cohérente de la base ; une copie interrompue ne prend jamais le nom final.
    pub fn copy_to(&self, target: &Path) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let partial = target.with_extension("tmp");
        if partial.exists() {
            std::fs::remove_file(&partial)?;
        }
        self.db.execute("VACUUM INTO ?1", [partial.to_string_lossy()])?;
        std::fs::rename(&partial, target)?;
        Ok(())
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn load(&self) -> Result<Vec<Note>> {
        self.db
            .prepare("SELECT id, title, tags, body, created, updated, pinned FROM notes")?
            .query_map([], |r| {
                Ok(Note {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    tags: r.get(2)?,
                    body: r.get(3)?,
                    created: r.get(4)?,
                    updated: r.get(5)?,
                    pinned: r.get(6)?,
                })
            })?
            .collect()
    }

    /// Crée la fiche si son id vaut 0 (et renseigne l'id), sinon l'écrase.
    pub fn save(&self, note: &mut Note) -> Result<()> {
        let id = (note.id != 0).then_some(note.id);
        self.db.execute(
            "INSERT INTO notes (id, title, tags, body, created, updated, pinned) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (id) DO UPDATE SET title = ?2, tags = ?3, body = ?4, updated = ?6, pinned = ?7",
            params![id, note.title, note.tags, note.body, note.created, note.updated, note.pinned],
        )?;
        if note.id == 0 {
            note.id = self.db.last_insert_rowid();
        }
        Ok(())
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM notes WHERE id = ?1", [id]).map(drop)
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        self.db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)", [key, value]).map(drop)
    }

    /// Une copie complète de la base par jour, les plus anciennes sont effacées.
    pub fn daily_backup(&self) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = self.dir.join("sauvegardes");
        std::fs::create_dir_all(&dir)?;
        let target = dir.join(format!("kwiknote-{}.db", date(now())));
        if target.exists() {
            return Ok(());
        }
        self.copy_to(&target)?;

        let mut old: Vec<PathBuf> = std::fs::read_dir(&dir)?
            .filter_map(|e| Some(e.ok()?.path()))
            .filter(|p| {
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                name.starts_with("kwiknote-") && name.ends_with(".db")
            })
            .collect();
        old.sort();
        for path in old.iter().rev().skip(BACKUPS_KEPT) {
            std::fs::remove_file(path)?;
        }
        Ok(())
    }
}

/// Écrit chaque fiche dans un fichier Markdown.
pub fn export_markdown<'a>(notes: impl Iterator<Item = &'a Note>, dir: &Path) -> std::io::Result<usize> {
    std::fs::create_dir_all(dir)?;
    let mut count = 0;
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
        std::fs::write(path, format!("# {}\n\n{}\n\n{}\n", n.title.trim(), tags.join(" "), n.body))?;
        count += 1;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kwiknote-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn round_trip_and_restore_after_delete() {
        let path = temp("rt").join("kwiknote.db");
        let mut n = Note { title: "Été".into(), body: "a\nb".into(), created: 1, updated: 2, ..Default::default() };
        {
            let s = Store::open(&path).unwrap();
            s.save(&mut n).unwrap();
            n.body = "c".into();
            n.pinned = true;
            s.save(&mut n).unwrap();
            s.set_setting("k", "v").unwrap();
        }
        let s = Store::open(&path).unwrap();
        assert_eq!(s.load().unwrap(), [n.clone()]);
        assert_eq!(s.setting("k").unwrap().as_deref(), Some("v"));
        s.delete(n.id).unwrap();
        assert!(s.load().unwrap().is_empty());
        s.save(&mut n).unwrap(); // « Annuler » restaure avec le même id
        assert_eq!(s.load().unwrap(), [n]);
    }

    #[test]
    fn backup_is_readable_and_rotates() {
        let dir = temp("bk");
        let s = Store::open(&dir.join("kwiknote.db")).unwrap();
        s.save(&mut Note { title: "x".into(), ..Default::default() }).unwrap();
        let b = dir.join("sauvegardes");
        std::fs::create_dir_all(&b).unwrap();
        for d in 1..=9 {
            std::fs::write(b.join(format!("kwiknote-2020-01-0{d}.db")), "").unwrap();
        }
        s.daily_backup().unwrap();
        s.daily_backup().unwrap();
        assert_eq!(std::fs::read_dir(&b).unwrap().count(), BACKUPS_KEPT);
        let copy = Store::open(&b.join(format!("kwiknote-{}.db", date(now())))).unwrap();
        assert_eq!(copy.load().unwrap().len(), 1);
    }

    #[test]
    fn opens_databases_created_before_pinning() {
        let path = temp("old").join("kwiknote.db");
        Connection::open(&path)
            .unwrap()
            .execute_batch(
                "CREATE TABLE notes (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, tags TEXT NOT NULL,
                    body TEXT NOT NULL, created INTEGER NOT NULL, updated INTEGER NOT NULL);
                 INSERT INTO notes VALUES (4, 't', 'g', 'b', 1, 2);",
            )
            .unwrap();
        for _ in 0..2 {
            let notes = Store::open(&path).unwrap().load().unwrap();
            assert_eq!((notes.len(), notes[0].id, notes[0].pinned), (1, 4, false));
        }
    }

    #[test]
    fn dates() {
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(1_709_164_800), "2024-02-29");
        assert_eq!(date(1_798_588_800), "2026-12-30");
    }

    #[test]
    fn export_uses_safe_names() {
        let dir = temp("ex");
        let n = Note { id: 3, title: "a/b: c?".into(), tags: "x, y".into(), body: "corps".into(), ..Default::default() };
        assert_eq!(export_markdown([&n].into_iter(), &dir).unwrap(), 1);
        let text = std::fs::read_to_string(dir.join("0003 a-b- c-.md")).unwrap();
        assert_eq!(text, "# a/b: c?\n\n#x #y\n\ncorps\n");
    }
}
