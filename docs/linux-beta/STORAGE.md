# Storage and recovery

The root is `CHUTE_HOME` or `~/Chute`. The Worker adds `linux-worker-v1/` with
mode 0700, `writer.lock`, `basket.sqlite3`, `originals/<uuid>`,
`thumbs/<uuid>.webp`, `instance` and reliability files. New roots have mode 0700.
Existing roots must belong to the current UID, permit no group/other writes, and
resolve beneath a canonical parent. Private folders and data file opens reject
symlinks. Same-user processes can still modify the basket by design.

SQLite schema version 1 has an `item` table for IDs, display name, stored size,
MIME, UTC creation date/time, source, insertion sequence and active membership.
The `event` table records add/remove/clear/recall with a timestamp and stable
sequence. Unique ID, active-time, item-day and event-day indexes support
reads. Startup checks the schema and SQLite quick-check. SQLite uses FULL
synchronous transactions and rollback-journal recovery. A root lock
coordinates Worker, export and import. SQLite operations in one process are
serialized. Clear commits the membership and clear-event changes together;
recall keeps the original creation timestamp and ID. Operations overlapping
in time take effect in transaction order.

A transfer progresses from admitted to staged, then durable file publication,
metadata commit and acknowledgment. Only committed metadata makes an original
reachable. A disconnect before full length never adds a row. A crash between
durable file publication and metadata commit can leave an orphan original. The
Worker leaves it in place for inspection. A restarted Worker moves recognized
upload partials to a private quarantine. It retains all originals, history and
quarantine indefinitely. Thumbnail publication is atomic and independent;
concurrent replacements follow rename order. Storage can fail after a commit
but before acknowledgment, so retrying can create another ID. No idempotency
key exists in the extension.

## Backup, migration and rollback

Stop the service before backing up the whole root, including legacy files,
the Linux directory and its reliability record. Use a filesystem snapshot or
a byte-preserving copy and verify hashes on a second destination. Run

```sh
chutey-worker migrate --dry-run
chutey-worker migrate --import
chutey-worker export /absolute/new-directory
```

Import validates August queue JSON, UTC TSV v1, item IDs, source-file containment,
sizes and consistency. An import copies legacy originals and optional thumbnails
into Linux storage, then commits old IDs, history, active state and an import
marker. It leaves legacy inputs readable. A retry after an interrupted import
can replace unacknowledged staging copies using the same validated source.
Keep the legacy service stopped throughout. An export is an offline snapshot
of the Linux basket in August queue/TSV format with safe stored basenames.
An `INCOMPLETE` file marks an interrupted export. Its removal marks final
publication. History source metadata is included in data exports.

Roll back binaries with a known previous package while the service is stopped.
If rolling back to August storage after using Linux, export to a new root first
so the August service sees new items. To repair storage, stop the Worker, keep
a complete copy, inspect `doctor`, the journal and offline database/files, and
restore into a separate root from a validated snapshot. Report the exact
incident and hashes. Unknown schemas, corrupt queue input and corrupt
reliability reports block the associated operation. Never open a corrupted
root as if it were a fresh basket.
