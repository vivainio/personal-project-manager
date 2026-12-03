//! ppm's own state, in SQLite: pins, visit history, cached data and a
//! key-value store for scripts. zoxide's database is only ever read.

use std::env;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};

use crate::zoxide::Dir;

/// Schema changes, applied in order. Only ever append.
const MIGRATIONS: [&str; 1] = ["
    CREATE TABLE pins (path TEXT PRIMARY KEY, position INTEGER NOT NULL);
    CREATE TABLE visits (path TEXT PRIMARY KEY, rank REAL NOT NULL, last_accessed INTEGER NOT NULL);
    CREATE TABLE kv (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated INTEGER NOT NULL);
"];

pub fn default_path() -> Option<PathBuf> {
    let var = |name: &str| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let base = var("XDG_DATA_HOME").or_else(|| Some(std::env::home_dir()?.join(".local/share")))?;
    Some(base.join("ppm/ppm.db"))
}

pub struct Db {
    connection: Connection,
}

fn text(path: &Path) -> Result<&str> {
    path.to_str().context("path is not valid UTF-8")
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let connection =
            Connection::open(path).with_context(|| format!("cannot open {}", path.display()))?;
        // Several ppm instances may run at once.
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        Self::migrate(connection)
    }

    /// Nothing is kept; for when the real database can't be opened.
    pub fn in_memory() -> Result<Self> {
        Self::migrate(Connection::open_in_memory()?)
    }

    fn migrate(mut connection: Connection) -> Result<Self> {
        // Taken for writing at once, so two instances can't both migrate.
        let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let version = usize::try_from(version)?;
        anyhow::ensure!(
            version <= MIGRATIONS.len(),
            "the database was written by a newer ppm"
        );
        for migration in &MIGRATIONS[version..] {
            tx.execute_batch(migration)?;
        }
        tx.pragma_update(None, "user_version", MIGRATIONS.len() as i64)?;
        tx.commit()?;
        Ok(Self { connection })
    }

    /// Pinned directories, in the order they were pinned.
    pub fn pins(&self) -> Result<Vec<PathBuf>> {
        let mut query = self
            .connection
            .prepare("SELECT path FROM pins ORDER BY position")?;
        let rows = query.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows
            .map(|r| r.map(PathBuf::from))
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Add a pin at the end, or remove it.
    pub fn toggle_pin(&self, path: &Path) -> Result<()> {
        let path = text(path)?;
        if self
            .connection
            .execute("DELETE FROM pins WHERE path = ?1", [path])?
            == 0
        {
            self.connection.execute(
                "INSERT INTO pins SELECT ?1, COALESCE(MAX(position), 0) + 1 FROM pins",
                [path],
            )?;
        }
        Ok(())
    }

    /// Note that a directory was used.
    pub fn visit(&self, path: &Path, now: u64) -> Result<()> {
        self.connection.execute(
            "INSERT INTO visits VALUES (?1, 1, ?2)
             ON CONFLICT (path) DO UPDATE SET rank = rank + 1, last_accessed = ?2",
            params![text(path)?, now as i64],
        )?;
        Ok(())
    }

    /// Add our visits to zoxide's entries, and entries it doesn't have.
    pub fn merge_visits(&self, dirs: &mut Vec<Dir>) -> Result<()> {
        let mut query = self
            .connection
            .prepare("SELECT path, rank, last_accessed FROM visits")?;
        let rows = query.query_map([], |r| {
            Ok(Dir {
                path: r.get::<_, String>(0)?.into(),
                rank: r.get(1)?,
                last_accessed: r.get::<_, i64>(2)?.max(0) as u64,
            })
        })?;
        for visit in rows {
            let visit = visit?;
            match dirs.iter_mut().find(|d| d.path == visit.path) {
                Some(dir) => {
                    dir.rank += visit.rank;
                    dir.last_accessed = dir.last_accessed.max(visit.last_accessed);
                }
                None if visit.path.is_dir() => dirs.push(visit),
                None => {}
            }
        }
        Ok(())
    }

    /// A stored value and when it was written.
    pub fn get(&self, key: &str) -> Result<Option<(String, u64)>> {
        let row =
            self.connection
                .query_row("SELECT value, updated FROM kv WHERE key = ?1", [key], |r| {
                    Ok((r.get(0)?, r.get::<_, i64>(1)?.max(0) as u64))
                });
        Ok(row.optional()?)
    }

    /// Store a value; `None` deletes it.
    pub fn set(&self, key: &str, value: Option<&str>, now: u64) -> Result<()> {
        match value {
            Some(value) => self.connection.execute(
                "INSERT OR REPLACE INTO kv VALUES (?1, ?2, ?3)",
                params![key, value, now as i64],
            )?,
            None => self
                .connection
                .execute("DELETE FROM kv WHERE key = ?1", [key])?,
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_keep_their_order() {
        let db = Db::in_memory().unwrap();
        for path in ["/b", "/a", "/c"] {
            db.toggle_pin(Path::new(path)).unwrap();
        }
        db.toggle_pin(Path::new("/a")).unwrap();
        db.toggle_pin(Path::new("/a")).unwrap();
        assert_eq!(db.pins().unwrap(), ["/b", "/c", "/a"].map(PathBuf::from));
    }

    #[test]
    fn visits_add_to_zoxide_entries() {
        let db = Db::in_memory().unwrap();
        let known = env::temp_dir();
        db.visit(&known, 10).unwrap();
        db.visit(&known, 20).unwrap();
        db.visit(Path::new("/no/such/dir"), 20).unwrap();
        let mut dirs = vec![Dir {
            path: known,
            rank: 5.0,
            last_accessed: 15,
        }];
        db.merge_visits(&mut dirs).unwrap();
        assert_eq!(dirs.len(), 1);
        assert_eq!((dirs[0].rank, dirs[0].last_accessed), (7.0, 20));
    }

    #[test]
    fn values_persist_across_connections() {
        let dir = env::temp_dir().join(format!("ppm-db-{}", std::process::id()));
        let path = dir.join("ppm.db");
        Db::open(&path).unwrap().set("k", Some("v"), 7).unwrap();
        let db = Db::open(&path).unwrap();
        assert_eq!(db.get("k").unwrap(), Some(("v".into(), 7)));
        db.set("k", None, 8).unwrap();
        assert_eq!(db.get("k").unwrap(), None);
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
