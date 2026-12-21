# Operations

Start with the [package instructions](../../linux-worker/package/README.md).
The regular owner is `chutey-linux.service`. It waits for a native readiness
check, retries failed starts up to three times per 75 seconds with a five-second
delay, and stops with a bounded graceful drain. It starts with the systemd
user session. The installer enables its user unit and leaves the user's
lingering setting alone. For hosts without a user manager use the foreground
mode with Ctrl+C for shutdown. Keep one installation and one browser user
per fixed-port machine.

The installer verifies SHA-256, stages releases by content hashes, switches
the executable link atomically and uses the same storage during upgrades. It
tries to restore the old executable/unit if the new service fails readiness.
Keep prior package copies for manual rollback. For rollback run the older
installer against the same basket after taking an offline backup and
verifying the storage schema expected by that package. The uninstall script
stops only its own unit or asks the owner to stop the foreground process,
then removes installer-owned files. The basket, reliability state and
configuration remain.

| Observation | Check |
| --- | --- |
| `status` emits ready, PID, protocol and build | Verify the Store extension ID and request Origin if the browser shows an empty basket |
| `doctor` emits `port_conflict` | Inspect `ss -ltnp 'sport = :17891'` and the user journal. Resolve the identified service manually |
| Legacy data detected | Stop the old companion, copy data and follow [STORAGE.md](STORAGE.md) |
| Storage/identity failure | Inspect configured CHUTE_HOME, disk space, directory ownership, read-only mounts, and `journalctl --user -u chutey-linux.service` |
| Browser byte request fails | Record HTTP status, Origin, browser permission prompt, and the verified installed package version |
| Reliability checkpoint failure | Back up the original report, check space, permissions and storage integrity, and review monitor logs before replacing it |

Service errors carry bounded categories and a request correlation ID. Journal
per-unit message rate limiting is configured. Journal retention and rotation
follow host configuration. Foreground output goes to stderr. Use
`chutey-worker reliability --json` or `--export NEW_FILE` for privacy-preserving
history. Use `--record-intervention` only after a required manual action.

Garuda Chrome, KDE Plasma Wayland/X11, additional distros and browser packaging
styles need owner qualification. The verified package ABI is recorded in
BUILDINFO. See [ACCEPTANCE.md](ACCEPTANCE.md).
