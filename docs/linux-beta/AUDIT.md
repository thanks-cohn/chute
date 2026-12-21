# Audit traceability

The August behaviors below were identified in source. The Python oracle
captures representative compatibility behavior without using real data.

| Mandate concern | Rust correction and evidence | Status |
| --- | --- | --- |
| A fixed port, readiness identity and process ownership | `serve` binds loopback exclusively, `status` checks protocol and storage-scoped challenge proof, and unit uses PID verification during install. Harness verifies its isolated listener and abrupt restart | Isolated HTTP exercised. Real systemd lifecycle and cross-user matrix pending |
| A single writer and invalid frozen CLI child | `Store::open` takes an OS file lock. Foreground invokes the native executable directly. Import/export also acquire the lock | Tested in migration flow. Dedicated concurrent-process and reboot qualification pending |
| B arbitrary Origin and cross-site mutation | `api::dispatch` validates Host and exact Origin. Harness tests unknown extension/web Origin and missing Origin on privileged routes | Targeted checks passed |
| B page-specific reads and active content | Original opaque read-by-ID, HTTP(S) CORS, no-store, nosniff, sandbox and active MIME attachment | Synthetic two-origin downloads passed. Browser UI and LNA pending |
| B untrusted path construction | Strict dates, fixed UUID basenames, legacy name validation, no-follow reads and canonical root | Malformed dates and IDs exercised. Broader filesystem boundary matrix pending |
| B oversized, slow, truncated uploads | Length limits, streaming backpressure and idle deadlines. Harness checks oversized thumbnail and kills worker mid-upload | Interrupted and oversized tested. Slow-consumer matrix pending |
| C partial/failed writes | Unique temp staging, fsync, atomic original publication, transaction with event, quarantine partial on restart | Crash during receive and retention of acknowledged bytes tested. Crash after each fsync/commit stage pending |
| C corruption and concurrent mutations | SQLite quick-check, transactional SQL, explicit serialization. Invalid legacy queue causes a failure. Harness concurrent remove/recall and list of restart state | Core paths exercised. Full fault matrix pending |
| C long/duplicate names and thumbnails | Display names separate from UUID path, byte limits, independent atomic thumbnail replacements and no-store | Unicode, duplicate names, empty uploads, separate thumbnail and bytes passed. Name-boundary and simultaneous thumbnail writers pending |
| C migration safety | Explicit dry run, schema version and rollback/backup instructions. Source queue, history and originals are retained, export checked by August Store | Python-backed migration and export round trip passed |
| C exhaustion, scale and retention | Disk/inode admission, bounded transfer concurrency, indexed queries and explicit retained history | Large fixtures, mount interruption and exhaustion tests remain pending |
| Reliability | Separate monitor report and deterministic accounting. Crash/restart and shutdown are in the native harness | Functional smoke passed. Actual suspend, logout and reboot pending |

The Linux CLI targets the service and data administration. The August native
send/ZIP path is not included. No public-release qualification is asserted.

The preliminary RustSec run found RUSTSEC-2026-0459 in
`libsqlite3-sys 0.35.0`. The dependency lock now uses
`libsqlite3-sys 0.41.0` with SQLite 3.55.0. RustSec's advisory snapshot
`6fe4086e32f60eab01f048dee05c271c9b681994` scanned all 162 locked crate
entries without finding a vulnerability. The optional crates.io index
was unavailable during that scan. The advisory database was available
and applied. This scan does not cover OS libraries outside Cargo.lock.
