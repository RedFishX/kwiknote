//! Stockage local : un fichier SQLite qui contient les fiches, leurs images et les réglages.

use rusqlite::{Connection, OptionalExtension, Result, params};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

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

/// Image telle qu'enregistrée : un fichier PNG ou JPEG, et ses dimensions.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Copie cohérente d'une base, sans la modifier ; une copie interrompue ne prend jamais
/// le nom final.
pub fn copy(from: &Path, to: &Path) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let partial = to.with_extension("tmp");
    if partial.exists() {
        std::fs::remove_file(&partial)?;
    }
    let db = Connection::open_with_flags(from, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.execute("VACUUM INTO ?1", [partial.to_string_lossy()])?;
    std::fs::rename(&partial, to)?;
    Ok(())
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
    path: PathBuf,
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
             CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS images (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                data BLOB NOT NULL, width INTEGER NOT NULL, height INTEGER NOT NULL);",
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
        Ok(Self { db, path: path.to_owned() })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn dir(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new("."))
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

    /// Ajoute une image, ou retrouve la même si elle existe déjà.
    pub fn add_image(&self, image: &Picture) -> Result<i64> {
        let size = image.data.len() as i64;
        let known = "SELECT id FROM images WHERE length(data) = ?1 AND data = ?2";
        if let Some(id) = self.db.query_row(known, params![size, image.data], |r| r.get(0)).optional()? {
            return Ok(id);
        }
        let add = "INSERT INTO images (data, width, height) VALUES (?1, ?2, ?3)";
        self.db.execute(add, params![image.data, image.width, image.height])?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn image(&self, id: i64) -> Result<Option<Picture>> {
        let get = "SELECT data, width, height FROM images WHERE id = ?1";
        self.db
            .query_row(get, [id], |r| Ok(Picture { data: r.get(0)?, width: r.get(1)?, height: r.get(2)? }))
            .optional()
    }

    /// Dimensions de toutes les images, sans les charger.
    pub fn image_sizes(&self) -> Result<Vec<(i64, (u32, u32))>> {
        self.db
            .prepare("SELECT id, width, height FROM images")?
            .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
            .collect()
    }

    /// Efface les images qu'aucune fiche n'utilise plus. À faire au démarrage seulement :
    /// ensuite, « Annuler » peut encore ramener une fiche supprimée.
    pub fn purge_images(&self, notes: &[Note]) -> Result<()> {
        let used: std::collections::HashSet<i64> =
            notes.iter().flat_map(|n| crate::markdown::image_ids(&n.body)).collect();
        for (id, _) in self.image_sizes()? {
            if !used.contains(&id) {
                self.db.execute("DELETE FROM images WHERE id = ?1", [id])?;
            }
        }
        Ok(())
    }

    /// Tout ou rien, et bien plus rapide pour de nombreuses écritures.
    pub fn transaction<T, E: From<rusqlite::Error>>(
        &self,
        work: impl FnOnce() -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        let transaction = self.db.unchecked_transaction()?;
        let done = work()?;
        transaction.commit()?;
        Ok(done)
    }

    /// Augmente à chaque écriture.
    pub fn changes(&self) -> u64 {
        self.db.total_changes()
    }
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
    fn images_are_shared_and_purged() {
        let s = Store::open(&temp("img").join("kwiknote.db")).unwrap();
        let picture = |n: u8| Picture { data: vec![n; 3], width: 4, height: 5 };
        let (a, b) = (s.add_image(&picture(1)).unwrap(), s.add_image(&picture(2)).unwrap());
        assert_eq!(s.add_image(&picture(1)).unwrap(), a);
        assert_eq!(s.image(b).unwrap(), Some(picture(2)));
        s.purge_images(&[Note { body: format!("x\n![](img:{b})\n"), ..Default::default() }]).unwrap();
        assert_eq!(s.image_sizes().unwrap(), [(b, (4, 5))]);
        // Un numéro effacé ne sert jamais à une autre image.
        assert!(s.add_image(&picture(3)).unwrap() > b);
    }
}
