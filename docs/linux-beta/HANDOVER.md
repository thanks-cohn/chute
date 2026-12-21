# Linux beta handover

Start with [README.md](README.md), [BASELINE.md](BASELINE.md),
[CONTRACT.md](CONTRACT.md) and [ACCEPTANCE.md](ACCEPTANCE.md). The branch is
`linux-worker-rust-beta`, and the exact August commit is
`4c6a9a89620a7de63a0331bbd7f1f5bf403b5d3a`. The current artifact's source Git
identity and toolchain are recorded in its BUILDINFO and the diagnostic
report. The package only requires native Linux runtime components.

Core behavior resides under `linux-worker/src/`; the mapping is in
[ARCHITECTURE.md](ARCHITECTURE.md). `linux-worker/tests/` contains the Python
reference collector and comparison, and `linux-worker/package/` has the
user installer, service, uninstaller, bundle script and owner checklist.

```sh
cd linux-worker
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
cd ..
linux-worker/package/package.sh
```

See [PORTABILITY.md](PORTABILITY.md) for the separate static package.

Package from a clean beta branch. The build script records the source commit,
compiler, CPU target, library versions, dependency notices, archive checksum
and content checksum manifest. Use [TESTING.md](TESTING.md) to re-run the
oracle and native harness. Check `SHA256SUMS` in the extracted bundle and the
separate archive checksum.

For a future contract change, collect the normally installed Store package
identity, diff its scripts against the frozen source, and collect normal
browser network headers with safe synthetic data. Update the route matrix
and compatibility checks together. A new Worker change needs short regression,
package verification and owner acceptance with the new executable checksum.
Preserve August references and existing customer storage. Owner approval
controls publication.

Carefully preserve the distinction between ACK durability, HTTP status counts
and end-to-end integrity evidence. Do not move large file bodies onto the
event-loop heap or loosen privileged Origin to fix a missing browser header.
Use the owner checklist, review the Linux UID results, and record unresolved
gates before proposing wider release.
