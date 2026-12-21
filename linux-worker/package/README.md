# Chutey Linux Worker beta

This package contains the native x86-64 Worker for Chute's August Chrome Web Store
protocol and a standalone qualification harness. BUILDINFO identifies the
runtime ABI of both executables and records their exact sizes. Both require
an x86-64 Linux kernel with readable TCP ownership and process tables.

The musl archive contains two statically linked executables without external
shared-library dependencies. The preserved GNU archive uses
`/lib64/ld-linux-x86-64.so.2`, glibc and `libgcc_s.so.1`.
The GNU Worker requires glibc 2.34 and its qualification harness requires
glibc 2.39. Installation uses standard shell tools and, by default, a systemd
user manager. Chrome Store acceptance on Garuda is pending.

## Start on Garuda

Run from the extracted directory. The install script verifies package files, stages
the binaries and starts one systemd user service. The Worker listens on port 17891
on IPv4 loopback. Configure Chrome by installing Chute normally from Chrome Web Store.

```sh
sha256sum -c SHA256SUMS
./install.sh
~/.local/bin/chutey-worker status
~/.local/bin/chutey-worker doctor
~/.local/bin/chutey-worker reliability
```

For manual startup use `./install.sh --manual` and run the named foreground command.
Set `CHUTE_HOME` to an absolute path with an existing canonical parent to select
another basket on first install. The default is `~/Chute`. Use the same setting with
standalone commands such as `status`, `doctor` and `reliability`.

If the installer detects a legacy basket, stop its Worker and back up the entire
data directory. Run `./chutey-worker migrate --dry-run` and then
`./chutey-worker migrate --import`. This copies the originals and metadata into
new Linux storage within the chosen basket. Downloaded archive and installed
binary can be used to export with `chutey-worker export /absolute/new-directory`
while the service is stopped.

Run `./uninstall.sh` from the extracted package. It preserves basket data,
configuration and monitor records. Inspect service logs with
`journalctl --user -u chutey-linux.service`.

## Qualify

The synthetic tests use an ephemeral port and disposable basket under a new report
directory. The targeted suite kills and restarts only the process it launched.
Use a separate report directory per run.

```sh
./chutey-qualify --profile smoke --out ./smoke
./chutey-qualify --profile quick --duration 5m --seed 42 --out ./quick
./chutey-qualify --profile endurance --duration 72h --seed 42 --out ./endurance
./chutey-qualify --manual-checklist --out ./store-checklist
```

Use `--help` for fixture size, disk budget, range size, concurrency and workload
limits. Read `SUMMARY.txt`, `summary.json`, `metrics.csv`, `operations.jsonl` and
`reliability.json`. See STORE-CHECKLIST.md for the real browser and OS lifecycle
tests. No telemetry leaves your computer. Copy the reports if you want to share them.

For a background run from the package directory on systemd, using a report path that
does not exist yet

```sh
systemd-run --user --unit=chutey-soak --working-directory="$PWD" \
  "$PWD/chutey-qualify" --profile endurance --duration 72h --seed 42 --out "$PWD/endurance"
journalctl --user -u chutey-soak -f
systemctl --user kill --signal=SIGINT --kill-whom=main chutey-soak
```

This keeps the run independent of the terminal. Configure the machine to stay awake
for an uninterrupted run. User services can stop at logout. Send SIGINT for an
orderly cancellation and a partial report.
