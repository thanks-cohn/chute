use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, Row, params};
use rustix::fs::{Mode, OFlags, open, statvfs};
use serde::Serialize;
use std::{
    fs::{self, File},
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::Mutex,
};
use time::{Date, OffsetDateTime, macros::format_description};

pub const RESERVE_BYTES: u64 = 256 * 1024 * 1024;
const LIMIT_ROWS: usize = 100_000;
const LIMIT_RESPONSE_BYTES: usize = 32 * 1024 * 1024;
const SCHEMA: &str = "
    CREATE TABLE item (
        seq INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, name TEXT NOT NULL,
        size INTEGER NOT NULL CHECK(size >= 0), mime TEXT NOT NULL, created_at TEXT NOT NULL,
        day TEXT NOT NULL, source TEXT NOT NULL, active INTEGER NOT NULL CHECK(active IN (0,1))
    );
    CREATE INDEX item_active ON item(created_at DESC, seq ASC) WHERE active=1;
    CREATE INDEX item_day ON item(day, seq DESC);
    CREATE TABLE event (
        seq INTEGER PRIMARY KEY, item_id TEXT NOT NULL REFERENCES item(id),
        stamp TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN ('add','remove','clear','recall'))
    );
    CREATE INDEX event_day ON event(substr(stamp,1,10));
    PRAGMA user_version=1;
";

#[derive(Serialize, Clone)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub mime: String,
    pub created_at: String,
    pub active: bool,
}

#[derive(Serialize)]
pub struct History {
    date: Option<String>,
    files: Vec<Item>,
    previous_date: Option<String>,
    next_date: Option<String>,
}

pub struct Store {
    pub files: PathBuf,
    pub thumbs: PathBuf,
    pub state: PathBuf,
    pub db: Mutex<Connection>,
    _lock: File,
}

pub fn stamp() -> String {
    OffsetDateTime::now_utc()
        .format(format_description!(
            "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:6]Z"
        ))
        .expect("UTC timestamp")
}

pub fn valid_date(date: &str) -> bool {
    date.len() == 10 && Date::parse(date, format_description!("[year]-[month]-[day]")).is_ok()
}

pub fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn safe_file(path: &Path) -> Result<File> {
    let fd = open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::empty(),
    )?;
    let file = File::from(fd);
    let metadata = file.metadata()?;
    ensure!(
        metadata.is_file() && metadata.uid() == rustix::process::geteuid().as_raw(),
        "unsafe file"
    );
    Ok(file)
}

fn private_dir(path: &Path, strict: bool) -> Result<()> {
    let created = fs::DirBuilder::new().mode(0o700).create(path);
    match created {
        Ok(()) => File::open(path.parent().context("directory needs parent")?)?.sync_all()?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    let info = path.symlink_metadata()?;
    let forbidden = if strict { 0o077 } else { 0o022 };
    ensure!(
        info.is_dir()
            && info.uid() == rustix::process::geteuid().as_raw()
            && info.permissions().mode() & forbidden == 0,
        "storage directory must be owned by this user and have safe permissions"
    );
    Ok(())
}

pub fn unsigned(row: &Row<'_>, column: usize) -> rusqlite::Result<u64> {
    let value: i64 = row.get(column)?;
    u64::try_from(value).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(column, value))
}

fn row(r: &Row<'_>) -> rusqlite::Result<Item> {
    Ok(Item {
        id: r.get(0)?,
        name: r.get(1)?,
        size: unsigned(r, 2)?,
        mime: r.get(3)?,
        created_at: r.get(4)?,
        active: r.get(5)?,
    })
}

const FIELDS: &str = "id,name,size,mime,created_at,active";

impl Store {
    pub fn open(root: &Path, migration: bool) -> Result<Self> {
        ensure!(
            root.is_absolute() && root.file_name().is_some(),
            "CHUTE_HOME requires an absolute directory"
        );
        let parent = root.parent().context("storage parent missing")?;
        ensure!(
            parent.canonicalize()? == parent,
            "storage parent must be canonical"
        );
        private_dir(root, false)?;
        let state = root.join("linux-worker-v1");
        private_dir(&state, true)?;
        let lock = File::from(open(
            state.join("writer.lock"),
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::NONBLOCK,
            Mode::RUSR | Mode::WUSR,
        )?);
        ensure!(lock.metadata()?.is_file(), "invalid writer lock");
        lock.try_lock()
            .context("storage is already owned by another Worker")?;
        let files = state.join("originals");
        let thumbs = state.join("thumbs");
        let db_file = state.join("basket.sqlite3");
        let legacy = root.join("queue.json").symlink_metadata().is_ok()
            || root.join("history").symlink_metadata().is_ok()
            || root.join("files").symlink_metadata().is_ok()
            || root.join("thumbs").symlink_metadata().is_ok();
        if legacy && !migration && !db_file.is_file() {
            bail!("legacy basket detected; run migrate --dry-run and back up before importing");
        }
        private_dir(&files, true)?;
        private_dir(&thumbs, true)?;
        let existed = db_file.symlink_metadata().is_ok();
        if existed {
            safe_file(&db_file)?;
        } else {
            ensure!(
                fs::read_dir(&files)?.next().is_none() || migration,
                "database missing with existing originals; restore backup"
            );
        }
        for suffix in [
            "basket.sqlite3-journal",
            "basket.sqlite3-wal",
            "basket.sqlite3-shm",
        ] {
            let path = state.join(suffix);
            if path.symlink_metadata().is_ok() {
                safe_file(&path)?;
            }
        }
        let mut db = Connection::open(&db_file)?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")?;
        if version == 0 && !existed {
            let tx = db.transaction()?;
            tx.execute_batch(SCHEMA)?;
            tx.commit()?;
            File::open(&state)?.sync_all()?;
        } else {
            ensure!(version == 1, "unknown or uninitialized storage schema");
        }
        if legacy && !migration {
            let imported: i64 = db.query_row("PRAGMA application_id", [], |row| row.get(0))?;
            ensure!(imported == 0x43485554, "legacy basket import incomplete");
        }
        let integrity: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        ensure!(
            integrity == "ok",
            "database integrity check failed; restore validated backup"
        );
        let store = Self {
            files,
            thumbs,
            state,
            db: Mutex::new(db),
            _lock: lock,
        };
        store.recover_temps()?;
        Ok(store)
    }

    fn recover_temps(&self) -> Result<()> {
        let quarantine = self.state.join("quarantine");
        for dir in [&self.files, &self.thumbs] {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                if entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".incoming-")
                {
                    private_dir(&quarantine, true)?;
                    fs::rename(
                        entry.path(),
                        quarantine.join(uuid::Uuid::new_v4().simple().to_string()),
                    )?;
                    File::open(dir)?.sync_all()?;
                    File::open(&quarantine)?.sync_all()?;
                }
            }
        }
        Ok(())
    }

    pub fn probe(&self) -> Result<bool> {
        let sample: Option<(String, u64)> = self
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT id,size FROM item ORDER BY seq DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, unsigned(r, 1)?)),
            )
            .optional()
            .context("probe_select_latest")?;
        let _ = self.free()?;
        if let Some((id, size)) = sample {
            if !valid_id(&id) {
                return Ok(false);
            }
            let file = match safe_file(&self.files.join(id)).context("probe_open_payload") {
                Ok(file) => file,
                Err(error) => {
                    log_storage_error("probe_open_payload", &error);
                    return Ok(false);
                }
            };
            return Ok(match file.metadata().context("probe_stat_payload") {
                Ok(metadata) => metadata.len() == size,
                Err(error) => {
                    log_storage_error("probe_stat_payload", &error);
                    false
                }
            });
        }
        Ok(true)
    }

    pub fn free(&self) -> Result<u64> {
        free_at(&self.state)
    }

    pub fn get(&self, id: &str) -> Result<Option<Item>> {
        Ok(self
            .db
            .lock()
            .unwrap()
            .query_row(&format!("SELECT {FIELDS} FROM item WHERE id=?"), [id], row)
            .optional()?)
    }

    fn rows(mut rows: rusqlite::Rows<'_>) -> Result<Vec<Item>> {
        let mut items = Vec::new();
        let mut bytes = 0usize;
        while let Some(result) = rows.next()? {
            ensure!(items.len() < LIMIT_ROWS, "query exceeds result limit");
            let item = row(result)?;
            bytes += 160
                + item
                    .name
                    .chars()
                    .map(|character| {
                        if character.is_control() {
                            6
                        } else {
                            character.len_utf8() * 2
                        }
                    })
                    .sum::<usize>()
                + item.mime.len() * 2
                + item.created_at.len();
            ensure!(
                bytes <= LIMIT_RESPONSE_BYTES,
                "query exceeds response size budget"
            );
            items.push(item);
        }
        Ok(items)
    }

    pub fn list(&self) -> Result<Vec<Item>> {
        let db = self.db.lock().unwrap();
        let mut statement = db.prepare(&format!(
            "SELECT {FIELDS} FROM item WHERE active=1 ORDER BY created_at DESC, seq ASC LIMIT 100001"
        ))?;
        Self::rows(statement.query([])?)
    }

    pub fn history(&self, requested: Option<String>) -> Result<History> {
        let db = self.db.lock().unwrap();
        let latest: Option<String> =
            db.query_row("SELECT max(substr(stamp,1,10)) FROM event", [], |r| {
                r.get(0)
            })?;
        let date = requested.or(latest.clone());
        let Some(day) = &date else {
            return Ok(History {
                date,
                files: vec![],
                previous_date: None,
                next_date: None,
            });
        };
        let mut query = db.prepare(&format!(
            "SELECT {FIELDS} FROM item WHERE day=? ORDER BY seq DESC LIMIT 100001"
        ))?;
        let files = Self::rows(query.query([day])?)?;
        let exists: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM event WHERE substr(stamp,1,10)=?)",
            [day],
            |r| r.get(0),
        )?;
        let (previous_date, next_date) = if !exists {
            (latest, None)
        } else {
            (
                db.query_row(
                    "SELECT max(substr(stamp,1,10)) FROM event WHERE substr(stamp,1,10)<?",
                    [day],
                    |r| r.get(0),
                )?,
                db.query_row(
                    "SELECT min(substr(stamp,1,10)) FROM event WHERE substr(stamp,1,10)>?",
                    [day],
                    |r| r.get(0),
                )?,
            )
        };
        Ok(History {
            date,
            files,
            previous_date,
            next_date,
        })
    }

    pub fn add(
        &self,
        id: String,
        name: String,
        size: u64,
        mime: String,
        source: String,
    ) -> Result<Item> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction().context("upload_sqlite_begin")?;
        let created_at = stamp();
        tx.execute(
            "INSERT INTO item(id,name,size,mime,created_at,day,source,active) VALUES (?,?,?,?,?,?,?,1)",
            params![id,name,i64::try_from(size)?,mime,created_at,&created_at[..10],source],
        ).context("upload_sqlite_insert")?;
        tx.execute(
            "INSERT INTO event(item_id,stamp,kind) VALUES (?,?,'add')",
            params![id, created_at],
        )
        .context("upload_sqlite_event")?;
        tx.commit().context("upload_sqlite_commit")?;
        Ok(Item {
            id,
            name,
            size,
            mime,
            created_at,
            active: true,
        })
    }

    pub fn remove(&self, id: &str) -> Result<bool> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        let removed = tx.execute("UPDATE item SET active=0 WHERE id=? AND active=1", [id])?;
        if removed != 0 {
            tx.execute(
                "INSERT INTO event(item_id,stamp,kind) VALUES (?,?,'remove')",
                params![id, stamp()],
            )?;
        }
        tx.commit()?;
        Ok(removed != 0)
    }

    pub fn clear(&self) -> Result<usize> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        tx.execute("INSERT INTO event(item_id,stamp,kind) SELECT id,?,'clear' FROM item WHERE active=1 ORDER BY seq", [stamp()])?;
        let removed = tx.execute("UPDATE item SET active=0 WHERE active=1", [])?;
        tx.commit()?;
        Ok(removed)
    }

    pub fn recall(&self, id: &str) -> Result<Option<Item>> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        let Some(mut item) = tx
            .query_row(&format!("SELECT {FIELDS} FROM item WHERE id=?"), [id], row)
            .optional()?
        else {
            return Ok(None);
        };
        let file = safe_file(&self.files.join(id)).context("preserved original unavailable")?;
        ensure!(
            file.metadata()?.len() == item.size,
            "original size mismatch"
        );
        if !item.active {
            tx.execute("UPDATE item SET active=1 WHERE id=?", [id])?;
            tx.execute(
                "INSERT INTO event(item_id,stamp,kind) VALUES (?,?,'recall')",
                params![id, stamp()],
            )?;
            item.active = true;
        }
        tx.commit()?;
        Ok(Some(item))
    }
}

#[derive(Debug)]
pub(crate) struct ReserveReached;

impl std::fmt::Display for ReserveReached {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("storage reserve reached")
    }
}

impl std::error::Error for ReserveReached {}

fn free_at(path: &Path) -> Result<u64> {
    let stat = statvfs(path).context("storage_statvfs")?;
    if !inode_reserve_available(stat.f_files, stat.f_favail) {
        return Err(anyhow::Error::new(ReserveReached).context("storage_inode_reserve"));
    }
    Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
}

pub(crate) fn log_storage_error(fallback: &'static str, error: &anyhow::Error) {
    let operation = error
        .downcast_ref::<&'static str>()
        .copied()
        .unwrap_or(fallback);
    let (errno, sqlite_code) = storage_error_codes(error);
    let os_error = errno.map(|code| std::io::Error::from_raw_os_error(code).to_string());
    eprintln!(
        "level=warn event=storage_error operation={operation} errno={} sqlite_code={} os_error={}",
        serde_json::json!(errno),
        serde_json::json!(sqlite_code),
        serde_json::json!(os_error),
    );
}

pub(crate) fn storage_error_codes(error: &anyhow::Error) -> (Option<i32>, Option<i32>) {
    let mut errno = None;
    let mut sqlite_code = None;
    for cause in error.chain() {
        if let Some(io) = cause.downcast_ref::<std::io::Error>() {
            errno = errno.or(io.raw_os_error());
        } else if let Some(os) = cause.downcast_ref::<rustix::io::Errno>() {
            errno = errno.or(Some(os.raw_os_error()));
        } else if let Some(rusqlite::Error::SqliteFailure(sqlite, _)) =
            cause.downcast_ref::<rusqlite::Error>()
        {
            sqlite_code = Some(sqlite.extended_code.get());
        }
    }
    (errno, sqlite_code)
}

// Filesystems without a fixed inode pool can report zero total inodes.
fn inode_reserve_available(total: u64, available: u64) -> bool {
    total == 0 || available > 64
}

#[cfg(test)]
mod inode_reserve_tests {
    use super::{free_at, inode_reserve_available, storage_error_codes};

    #[test]
    fn reports_missing_statvfs_directory() {
        let temp = tempfile::tempdir().unwrap();
        let error = free_at(&temp.path().join("missing")).unwrap_err();
        assert_eq!(error.downcast_ref::<&str>(), Some(&"storage_statvfs"));
        assert_eq!(
            storage_error_codes(&error),
            (Some(rustix::io::Errno::NOENT.raw_os_error()), None)
        );
    }

    #[test]
    fn accepts_btrfs_inode_reporting() {
        assert!(inode_reserve_available(0, 0));
    }

    #[test]
    fn preserves_the_reserve_when_inodes_are_counted() {
        assert!(!inode_reserve_available(10_000, 0));
        assert!(!inode_reserve_available(10_000, 64));
        assert!(inode_reserve_available(10_000, 65));
    }
}
