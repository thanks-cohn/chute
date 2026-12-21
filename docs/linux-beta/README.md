# Chutey Linux beta

The native Rust Worker targets the August Chute Chrome Web Store protocol.
[IMPLEMENTATION-MANDATE.md](IMPLEMENTATION-MANDATE.md) records the original
engineering scope. [ACCEPTANCE.md](ACCEPTANCE.md) records verified and pending
gates.

| Topic | Document |
| --- | --- |
| Frozen source, Store and script hashes | [BASELINE](BASELINE.md) |
| Request flows, process ownership and file map | [ARCHITECTURE](ARCHITECTURE.md) |
| Endpoint, headers and compatibility | [CONTRACT](CONTRACT.md) |
| SQLite, migration, export and recovery | [STORAGE](STORAGE.md) |
| CLI, environment and limits | [CONFIGURATION](CONFIGURATION.md) |
| Installation, upgrade, rollback and diagnosis | [OPERATIONS](OPERATIONS.md) |
| Localhost protections and trust | [SECURITY](SECURITY.md) |
| Health sampling and reporting | [RELIABILITY](RELIABILITY.md) |
| Verification and owner harness | [TESTING](TESTING.md) |
| Benchmark methods and measurements | [PERFORMANCE](PERFORMANCE.md) |
| Design rationale | [DECISIONS](DECISIONS.md) |
| August findings and test coverage | [AUDIT](AUDIT.md) |
| Runtime dependencies, ABI and static builds | [PORTABILITY](PORTABILITY.md) |
| Build and developer transfer | [HANDOVER](HANDOVER.md) |

Use the [package README](../../linux-worker/package/README.md) for a Garuda
installation and the [Store checklist](../../linux-worker/package/STORE-CHECKLIST.md)
for actual browser and lifecycle acceptance.
