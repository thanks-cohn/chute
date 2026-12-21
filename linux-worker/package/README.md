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

## Btrfs and origin-less read candidate for an existing systemd user installation

The Btrfs repair is based on `e24dd3a3c6234d94252b3fe3fa330d42a1fd543a`;
this update builds on `feeb3e901ef78bdd930bdda571b137ee377e7ff9` and accepts
origin-less basket, history and thumbnail reads for the published extension.
It retains the exact Store Origin check for mutations. Origin-less reads
provide no extension identity, and a same-user local program or another
extension with loopback permission can read those routes. Ordinary websites
receive no CORS grant for private reads.
It uses the same basket schema, configuration locations, destination bindings,
and browser protocol as that revision. Compatibility with the unavailable
`6c82474ff2aa843ef26b95b77fe1cbe61f2be570` source has not been established.
Garuda qualification requires actual transfers through the installed service.

1. Verify the archive against its accompanying SHA-256 file. Extract it to a new
   directory and run `sha256sum -c SHA256SUMS` inside the extracted package.
2. Stop the existing worker with `systemctl --user stop chutey-linux.service`.
   Make a private backup or filesystem snapshot of the complete basket,
   existing program installation, Chutey configuration, and service unit
   before proceeding. Keep the previous archive and record the installed
   executable and package identity for rollback.
3. From the extracted package, run `env -u CHUTE_HOME ./install.sh` as the
   original user with the same XDG settings. The installer reuses its saved
   basket path and switches the installed binaries. If the installer reports
   an unrecognized installation or different basket, stop there and retain
   the original installation. Keep the installed browser extension.
4. Use `systemctl --user status chutey-linux.service` to check startup and
   `journalctl --user -u chutey-linux.service -n 80 --no-pager` to inspect
   diagnostics. Wait through at least two probe intervals. Open the toolbar popup and history, check a thumbnail, then upload and
   download a small test file using the installed browser extension. Compare
   contents, then verify an existing item and any configured destination
   bindings. Repeat after restarting the service. Startup alone does not
   establish transfer readiness.
5. If the candidate fails, stop it and reinstall the previous verified
   package with its original settings. If it cannot be reinstalled, use the
   program and unit backup. Keep the basket and its SQLite sidecars together.
