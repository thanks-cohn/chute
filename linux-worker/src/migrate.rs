use crate::store::{self, Store};
use anyhow::{Context, Result, ensure};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Component, Path},
};

const MAGIC: &str = "# CHUTE-HISTORY\t1\tUTF-8\tTSV\tPCT";
const COLUMNS: &str = "# timestamp_utc\tevent\tid\tname\tstored_name\tsize\tmime\tsource_path";
const PCT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq, Clone)]
struct Legacy {
    id: String,
    name: String,
    stored_name: String,
    size: u64,
    mime: String,
    created_at: String,
    source_path: String,
}

struct Event {
    kind: String,
    item: Legacy,
}

fn validate(item: &Legacy) -> Result<()> {
    ensure!(store::valid_id(&item.id), "invalid legacy ID");
    let mut parts = Path::new(&item.stored_name).components();
    ensure!(
        matches!(parts.next(), Some(Component::Normal(_)))
            && parts.next().is_none()
            && item.stored_name.starts_with(&format!("{}-", item.id))
            && !item.stored_name.contains('/'),
        "invalid legacy stored filename"
    );
    ensure!(
        item.created_at.ends_with('Z')
            && time::OffsetDateTime::parse(
                &item.created_at,
                &time::format_description::well_known::Rfc3339
            )
            .is_ok(),
        "invalid legacy UTC timestamp"
    );
    ensure!(
        item.name.len() <= 4096
            && item.source_path.len() <= 8192
            && item.mime.len() <= 255
            && item.mime.parse::<mime_guess::mime::Mime>().is_ok()
            && axum::http::HeaderValue::from_str(&item.mime).is_ok(),
        "invalid legacy display metadata"
    );
    Ok(())
}

fn input_dir(path: &Path) -> Result<()> {
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_dir()
            && meta.uid() == rustix::process::geteuid().as_raw()
            && meta.mode() & 0o022 == 0,
        "unsafe legacy directory"
    );
    Ok(())
}

fn parse_event(line: &str, day: &str) -> Result<Event> {
    let fields: Vec<_> = line
        .split('\t')
        .map(|value| {
            percent_decode_str(value)
                .decode_utf8()
                .map(|value| value.into_owned())
        })
        .collect::<std::result::Result<_, _>>()?;
    let [timestamp, kind, id, name, stored_name, size, mime, source]: [String; 8] = fields
        .try_into()
        .map_err(|_| anyhow::anyhow!("invalid TSV column count"))?;
    ensure!(
        matches!(kind.as_str(), "add" | "remove" | "clear" | "recall"),
        "unknown history event"
    );
    ensure!(
        timestamp.get(..10) == Some(day),
        "event in incorrect UTC day file"
    );
    let item = Legacy {
        id,
        name,
        stored_name,
        size: size.parse()?,
        mime,
        created_at: timestamp,
        source_path: source,
    };
    validate(&item)?;
    Ok(Event { kind, item })
}

fn recent_file(path: &Path, limit: u64) -> Result<File> {
    let file = store::safe_file(path)?;
    ensure!(
        file.metadata()?.len() <= limit,
        "legacy input exceeds import limit"
    );
    Ok(file)
}

struct Basket {
    events: Vec<Event>,
    active: HashSet<String>,
}

fn validate_basket(root: &Path) -> Result<Basket> {
    for dir in [root.to_owned(), root.join("files"), root.join("history")] {
        input_dir(&dir)?;
    }
    ensure!(
        root.canonicalize()? == root,
        "legacy path must be canonical"
    );
    let queue: Vec<Legacy> = serde_json::from_reader(BufReader::new(recent_file(
        &root.join("queue.json"),
        256 << 20,
    )?))
    .context("invalid legacy queue")?;
    let history = root.join("history");
    let mut paths = fs::read_dir(history)?.collect::<io::Result<Vec<_>>>()?;
    paths.sort_by_key(|entry| entry.file_name());
    let mut events = Vec::new();
    let mut adds = BTreeMap::new();
    for entry in paths {
        let name = entry.file_name();
        let Some(day) = name.to_str().and_then(|s| s.strip_suffix(".tsv")) else {
            continue;
        };
        ensure!(store::valid_date(day), "invalid legacy history filename");
        let mut lines = BufReader::new(recent_file(&entry.path(), 256 << 20)?).lines();
        ensure!(
            lines.next().transpose()?.as_deref() == Some(MAGIC),
            "unknown history version"
        );
        ensure!(
            lines.next().transpose()?.as_deref() == Some(COLUMNS),
            "unknown history columns"
        );
        for line in lines {
            let event = parse_event(&line?, day)?;
            ensure!(
                events.len() < 1_000_000,
                "legacy event count exceeds import limit"
            );
            if event.kind == "add" {
                let file = store::safe_file(&root.join("files").join(&event.item.stored_name))?;
                ensure!(
                    file.metadata()?.len() == event.item.size,
                    "legacy original size mismatch"
                );
                ensure!(
                    adds.insert(event.item.id.clone(), event.item.clone())
                        .is_none(),
                    "duplicate legacy add"
                );
            } else {
                let original = adds
                    .get(&event.item.id)
                    .context("legacy event references unknown original")?;
                let mut comparable = event.item.clone();
                comparable.created_at.clone_from(&original.created_at);
                ensure!(
                    *original == comparable,
                    "inconsistent legacy event metadata"
                );
            }
            events.push(event);
        }
    }
    let mut active = HashSet::new();
    for item in queue {
        validate(&item)?;
        ensure!(
            adds.get(&item.id) == Some(&item),
            "legacy queue and history disagree"
        );
        ensure!(active.insert(item.id), "duplicate active legacy item");
    }
    Ok(Basket { events, active })
}

fn copy(original: &Path, target: &Path, expected: u64) -> Result<()> {
    let mut source = store::safe_file(original)?;
    let before = source.metadata()?;
    ensure!(before.len() == expected, "source size changed");
    let mut temp =
        tempfile::NamedTempFile::new_in(target.parent().context("copy destination needs parent")?)?;
    let count = io::copy(
        &mut (&mut source).take(expected.saturating_add(1)),
        &mut temp,
    )?;
    let after = source.metadata()?;
    ensure!(
        count == expected
            && after.len() == expected
            && before.mtime() == after.mtime()
            && before.mtime_nsec() == after.mtime_nsec()
            && before.ctime() == after.ctime()
            && before.ctime_nsec() == after.ctime_nsec(),
        "source changed during copy"
    );
    temp.as_file().sync_all()?;
    temp.persist(target)?;
    Ok(())
}

pub fn migrate(root: &Path, apply: bool) -> Result<()> {
    let basket = validate_basket(root)?;
    let adds: Vec<_> = basket.events.iter().filter(|e| e.kind == "add").collect();
    let bytes = adds
        .iter()
        .try_fold(0u64, |total, e| total.checked_add(e.item.size))
        .context("legacy size overflow")?;
    if apply {
        let store = Store::open(root, true)?;
        let mut db = store.db.lock().unwrap();
        let tx = db.transaction()?;
        let application: i64 = tx.query_row("PRAGMA application_id", [], |r| r.get(0))?;
        let existing: i64 = tx.query_row("SELECT count(*) FROM item", [], |r| r.get(0))?;
        ensure!(
            application == 0 && existing == 0,
            "Linux basket already initialized"
        );
        ensure!(
            store.free()? >= bytes.saturating_add(store::RESERVE_BYTES),
            "insufficient space to import legacy originals"
        );
        let old_thumbs = root.join("thumbs");
        if old_thumbs.symlink_metadata().is_ok() {
            input_dir(&old_thumbs)?;
        }
        for Event { item, .. } in &adds {
            copy(
                &root.join("files").join(&item.stored_name),
                &store.files.join(&item.id),
                item.size,
            )?;
            let filename = format!("{}.webp", item.id);
            let thumb = old_thumbs.join(&filename);
            if thumb.symlink_metadata().is_ok() {
                let size = recent_file(&thumb, 256 * 1024)?.metadata()?.len();
                copy(&thumb, &store.thumbs.join(filename), size)?;
            }
            tx.execute(
                "INSERT INTO item(id,name,size,mime,created_at,day,source,active) VALUES (?,?,?,?,?,?,?,?)",
                params![item.id, item.name, i64::try_from(item.size)?, item.mime, item.created_at, &item.created_at[..10],
                    item.source_path, basket.active.contains(&item.id)],
            )?;
        }
        for event in &basket.events {
            tx.execute(
                "INSERT INTO event(item_id,stamp,kind) VALUES (?,?,?)",
                params![event.item.id, event.item.created_at, event.kind],
            )?;
        }
        File::open(&store.files)?.sync_all()?;
        File::open(&store.thumbs)?.sync_all()?;
        tx.execute_batch("PRAGMA application_id=1128813908;")?;
        tx.commit()?;
    }
    println!(
        "{}",
        serde_json::json!({"imported":apply,"originals":adds.len(),"bytes":bytes,"active":basket.active.len(),"events":basket.events.len()})
    );
    Ok(())
}

pub fn export(root: &Path, destination: &Path) -> Result<()> {
    ensure!(
        destination.is_absolute() && destination.file_name().is_some(),
        "export destination must be absolute"
    );
    let parent = destination
        .parent()
        .context("export requires existing parent")?;
    ensure!(
        parent.canonicalize()? == parent && !destination.starts_with(root),
        "export requires a canonical parent outside storage"
    );
    let store = Store::open(root, false)?;
    let available = rustix::fs::statvfs(parent)?;
    let db = store.db.lock().unwrap();
    let bytes: u64 = db.query_row("SELECT coalesce(sum(size),0) FROM item", [], |r| {
        store::unsigned(r, 0)
    })?;
    ensure!(
        available.f_bavail.saturating_mul(available.f_frsize)
            >= bytes.saturating_add(store::RESERVE_BYTES),
        "insufficient export space"
    );
    fs::DirBuilder::new()
        .mode(0o700)
        .create(destination)
        .context("export destination must be new")?;
    let partial = destination.join("INCOMPLETE");
    File::create(&partial)?;
    for dir in ["files", "thumbs", "history"] {
        fs::create_dir(destination.join(dir))?;
    }
    let mut queue = Vec::new();
    let mut items = BTreeMap::new();
    let mut statement =
        db.prepare("SELECT id,name,size,mime,created_at,source,active FROM item ORDER BY seq")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        ensure!(store::valid_id(&id), "invalid stored ID");
        let item = Legacy {
            id: id.clone(),
            name: row.get(1)?,
            stored_name: format!("{id}-file"),
            size: store::unsigned(row, 2)?,
            mime: row.get(3)?,
            created_at: row.get(4)?,
            source_path: row.get(5)?,
        };
        validate(&item)?;
        copy(
            &store.files.join(&id),
            &destination.join("files").join(&item.stored_name),
            item.size,
        )?;
        let leaf = format!("{id}.webp");
        let thumb = store.thumbs.join(&leaf);
        if thumb.symlink_metadata().is_ok() {
            copy(
                &thumb,
                &destination.join("thumbs").join(leaf),
                recent_file(&thumb, 256 * 1024)?.metadata()?.len(),
            )?;
        }
        if row.get::<_, bool>(6)? {
            queue.push(item.clone());
        }
        items.insert(id, item);
    }
    let queue_file = File::create(destination.join("queue.json"))?;
    serde_json::to_writer(&queue_file, &queue)?;
    queue_file.sync_all()?;
    let mut statement =
        db.prepare("SELECT item_id,stamp,kind FROM event ORDER BY substr(stamp,1,10),seq")?;
    let mut rows = statement.query([])?;
    let mut current: Option<(String, File)> = None;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let stamp: String = row.get(1)?;
        let kind: String = row.get(2)?;
        let day = stamp
            .get(..10)
            .filter(|date| store::valid_date(date))
            .context("invalid stored date")?;
        if current.as_ref().is_none_or(|(current, _)| current != day) {
            if let Some((_, file)) = current.take() {
                file.sync_all()?;
            }
            let mut file = File::create(destination.join("history").join(format!("{day}.tsv")))?;
            writeln!(file, "{MAGIC}\n{COLUMNS}")?;
            current = Some((day.to_owned(), file));
        }
        let item = items.get(&id).context("invalid stored event reference")?;
        let fields = [
            &stamp,
            &kind,
            &id,
            &item.name,
            &item.stored_name,
            &item.size.to_string(),
            &item.mime,
            &item.source_path,
        ];
        let encoded: Vec<_> = fields
            .iter()
            .map(|field| utf8_percent_encode(field, PCT).to_string())
            .collect();
        writeln!(&mut current.as_mut().unwrap().1, "{}", encoded.join("\t"))?;
    }
    if let Some((_, file)) = current {
        file.sync_all()?;
    }
    for dir in ["files", "thumbs", "history"] {
        File::open(destination.join(dir))?.sync_all()?;
    }
    fs::remove_file(partial)?;
    File::open(destination)?.sync_all()?;
    File::open(parent)?.sync_all()?;
    println!(
        "{}",
        serde_json::json!({"exported":items.len(),"active":queue.len(),"bytes":bytes})
    );
    Ok(())
}
