# Decisions

- Keep the August HTTP route shapes and fixed port. Native Messaging would
  require permission and client changes. Exact-Origin privileged reads protect
  basket discovery and must be checked with the installed package. User-selected
  page attachment uses original read-by-ID with HTTP(S) CORS because August
  fetches there.
- Use SQLite rollback-journal transactions behind one storage lock. It provides
  consistent history and membership without rewriting queue JSON. Publishing
  originals before metadata means a crash can leave an orphan while an
  acknowledged original remains locatable. Retain orphans for manual recovery.
- Separate UUID storage names from visible names. Stable IDs and safe lengths
  handle duplicate and Unicode names independently of filesystem limits.
- Use the kernel TCP tuple's UID for cross-user separation. An IPv4 loopback
  address is shared by user sessions. A privileged firewall setup would
  complicate user-level installs. This approach fails closed when the
  kernel cannot provide the required information. Namespace behavior and
  concurrent-user isolation need host qualification.
- Keep SQLite and HTTP in separate modules and isolate filesystem calls from
  Tokio. Direct ranges add seeking without background media processing.
- Use a persistent atomic monitor report with a separate lock to keep
  reliability persistence apart from basket transactions. A platform-independent
  accounting module can use Windows-specific clocks and probes later.
- Build for baseline x86-64 and inspect actual glibc compatibility. Static
  musl distribution remains a future option. Cargo.lock freezes resolution.
