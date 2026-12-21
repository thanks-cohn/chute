# Configuration and limits

Use `chutey-worker --help` and `chutey-worker COMMAND --help` for the executable's
argument definitions.

| Setting | Default and range |
| --- | --- |
| `CHUTE_HOME` | `$HOME/Chute`; absolute path with existing canonical parent and safe permissions. Installer records the selected path under the XDG config directory |
| `CHUTE_MAX_UPLOAD_BYTES` | 8 GiB; integer 1 byte through 64 GiB. Thumbnails always cap at 256 KiB |
| `CHUTE_HEALTH_INTERVAL_SECONDS` | 30; integer 5–3600 seconds |
| Listener | Fixed IPv4 loopback port 17891, no runtime production override |
| Extension Origin | Fixed owner-supplied Store ID in `src/lib.rs` |
| Resource budgets | 32 HTTP connections, 8 upload slots, 32 KiB HTTP/1 read buffer, 64 headers, 8 s header timeout, 20 s upload body idle timeout and 6 h absolute upload body deadline, 30 s socket I/O inactivity, 10 s graceful connection drain |
| Admission | 256 MiB reserved filesystem space and 64 reserved inodes. Concurrent declared upload lengths consume admission reservations |
| Result and metadata limits | 100,000 rows and an estimated 32 MiB per list/day response, with two metadata response slots. Filename and source limits are 4,096 and 8,192 bytes. Legacy files and event counts are checked during import |

Commands include `serve`, `status [--expect-pid N] [--wait-seconds N]`,
`doctor`, `migrate --dry-run`, `migrate --import`, `export DESTINATION` and
`reliability [--json] [--export NEW_FILE] [--record-intervention]`.
The internal harness subcommand uses a marked disposable directory and an
ephemeral port. Status validates protocol and private instance readiness.
Doctor emits a path-free JSON report with port, build and effective settings.
CLI usage failures exit 2, command failures exit 1 and success exits 0.
Doctor can succeed with a `stopped` or `port_conflict` report. Installer and
uninstaller errors exit nonzero. Harness exit codes are in [TESTING.md](TESTING.md).

Installer programs go under `${XDG_DATA_HOME:-$HOME/.local/share}/chutey-linux`,
the service under `${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user`, settings
under the sibling `chutey-linux` config directory, and launchers under
`$HOME/.local/bin` or an absolute `CHUTE_BIN_DIR` supplied to both install and uninstall. The service unit sets the selected basket root. Other
Worker environment overrides can be set using a systemd user drop-in or from
the foreground shell. Invalid values fail visibly at startup.
