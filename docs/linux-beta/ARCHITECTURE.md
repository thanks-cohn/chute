# Architecture

```mermaid
flowchart LR
  Chrome[Chrome extension] --> TCP[IPv4 loopback listener]
  Page[Page attachment or drag] --> TCP
  Systemd[systemd user service or foreground] --> TCP
  TCP --> Peer[Linux peer UID check]
  Peer --> Router[Axum dispatch]
  Router --> Store[SQLite basket and immutable originals]
  Router --> Media[Bounded HTTP byte stream]
  Store --> Media
  Monitor[Periodic local functional probe] --> TCP
  Monitor --> Store
  Monitor --> Report[Atomic reliability record]
```

| Source | Responsibilities |
| --- | --- |
| `linux-worker/src/main.rs` | CLI configuration, `serve`, `owner_is_local`, bounded connections, signal shutdown and instance-specific readiness |
| `linux-worker/src/api.rs` | `handle`, `dispatch`, validation, compatibility responses, bounded upload stream and publication |
| `linux-worker/src/media.rs` | `response`, range validation, MIME/disposition, HEAD and streaming |
| `linux-worker/src/store.rs` | `Store::open`, storage ownership, durable item/event transactions, indexed history and latest-original probe |
| `linux-worker/src/migrate.rs` | `migrate`, `export`, strict August metadata and format bridge |
| `linux-worker/src/monitor.rs` | Linux sampling, report persistence, local HTTP and storage functional checks |
| `linux-worker/src/reliability.rs` | Platform-independent accounting and deterministic clock-input tests |
| `linux-worker/src/bin/chutey-qualify.rs` | Native isolated harness, deterministic fixtures, fault test, metrics and reports |

The Chrome connection runs on Tokio's four worker threads. Hyper HTTP/1.1 caps
buffers and headers and services a fixed number of accepted connections. The
async API yields while receiving body frames and writing files. Connection and
upload permits remain held through their scope, including slow clients.
Filesystem and SQLite work use blocking tasks with one connection and a
mutex. There is no timer-based basket refresh in the Worker. The monitor
performs one periodic probe and uses an independent report file.

```mermaid
sequenceDiagram
  participant C as Browser
  participant W as API
  participant F as Original store
  participant D as SQLite
  C->>W: Authorized POST with length
  W->>F: Write unique temporary file
  W->>F: Verify length, fsync, publish by ID, fsync directory
  W->>D: Insert item and add event in one transaction
  D-->>W: Durable commit
  W-->>C: 201 with opaque ID
  C->>W: GET by ID with optional range
  W->>D: Find metadata
  W->>F: Open file without following symlink, seek and stream
  W-->>C: File bytes
```

```mermaid
sequenceDiagram
  participant W as Worker
  participant F as Original store
  participant D as SQLite
  W->>F: Receive upload into temporary file
  Note over W,F: Process exits unexpectedly
  W->>F: Restart, lock storage and quarantine partial
  W->>D: Validate schema and SQLite recovery
  W->>F: Serve previously committed originals
```

New media handlers can reuse safe file opens and bounded response bodies.
The beta does original-byte streaming. The unchanged extension can still
buffer full blobs in memory. Playback or transcoding requires separately
qualified future clients.
