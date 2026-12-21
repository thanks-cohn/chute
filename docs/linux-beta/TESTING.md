# Tests

Run from a clean beta checkout with pinned Rust 1.91.1.

```sh
git worktree add --detach .linux-build/august 4c6a9a89620a7de63a0331bbd7f1f5bf403b5d3a
cd linux-worker
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=../.linux-build/august/src \
  python3 tests/reference.py > ../.linux-build/august-golden.json
diff -u tests/august-golden.json ../.linux-build/august-golden.json
PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=../.linux-build/august/src \
  python3 tests/compare.py target/debug/chutey-worker
cargo audit --file Cargo.lock
```

The test scripts create an ephemeral listener and an isolated legacy or Rust
basket. `reference.py` normalizes IDs and clocks and captures headers, status,
body hashes, queue and daily event effects. `compare.py` checks native status
and payload behavior and exercises import/export. The unit tests cover
range boundaries and deterministic reliability transitions.

The standalone harness uses the same targeted tests and workload in each
profile. It varies the operation/time budgets and uses offset-indexed,
seeded fixture generation. Each mixed cycle uploads an original, hashes a
website-Origin download, hashes a requested range, removes, recalls and removes
the active membership. Reports include realized start/end and completion
order. Synthetic startup, control-plane access, body interruption, abrupt
restart and normal shutdown use a disposable basket. It never tries to
stop the production service. The amount and elapsed time are independent
limits. Defaults

| Profile | Duration limit | Operation limit |
| --- | --- | --- |
| smoke | 1 minute | 20 |
| quick | 5 minutes | 100 |
| extended | 30 minutes | 1,000 |
| endurance | 72 hours | continuous |

`--duration` accepts integer seconds/minutes/hours with a suffix, up to 168 h.
`--operations` overrides the operation target. Increase `--max-disk-bytes` if
your workload needs more than 16 GiB. The estimator counts retained originals,
in-flight fixtures, metadata and report allowance, and checks filesystem
headroom. Cancel with Ctrl+C. Reports store partial totals. Exit 0 means the
selected budget ended with verified work, 1 means a fatal fixture or runner
failure, and 2 means incomplete or workload failure. A checkpoint contains
the latest active-run measurements. Continue an interrupted soak in a new
report directory as a distinct run. Reports do not join multiple runs into
one continuous measurement.

Use [STORE-CHECKLIST.md](../../linux-worker/package/STORE-CHECKLIST.md) for actual
Chrome Web Store, Garuda, desktop, restart and cross-user scenarios. Export
reports only when you want to share them.
