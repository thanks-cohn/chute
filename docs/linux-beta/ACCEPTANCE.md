# Acceptance record

| Gate | Status |
| --- | --- |
| Pinned August corpus and source boundary | PASS. Verified beta base and pinned reference tree |
| Python golden HTTP bodies/status and original/thumbnail hashes | PASS. 20 native responses and both file-effect hashes matched the recorded oracle |
| Legacy dry run, import, unchanged input, recall/export | PASS in an isolated fixture |
| Native HTTP, Origin, Range, crash during upload, monitor restart and graceful stop | PASS for GNU and musl packages. Each passed the smoke, 1,000 mixed cycles and a 408,944,640-byte parallel media workload |
| Actual Store ID and package identity | ID provided by owner. Installed manifest, version and script hash verification pending |
| Chrome attachment, drag-out, shelf, popup, bin, thumbnails and Chrome restart | NOT_RUN. Test the real Chrome Store package in Garuda as described in STORE-CHECKLIST.md |
| Wayland/X11, Linux-user separation and OS lifecycle | NOT_RUN. Cloud shell lacks the Garuda desktop and a systemd user manager |
| Extended, 72-hour and very-large media tests | The shortened 1,000-cycle tests and 100,000-history benchmark ran. The 72-hour and very-large media gates remain NOT_RUN |
| Installer, packaging and ABI | Both manual install/reinstall/uninstall flows passed with spaces in paths. Unit definition passed static verification. A fixed-port conflict was rejected without creating a basket. GNU → musl → GNU storage and monitor state passed. The systemd user lifecycle itself is pending |

See [PORTABILITY.md](PORTABILITY.md) for ABI, size and archive identities.

Release remains gated on real Store behavior, second-user isolation, systemd
upgrade/rollback, the remaining integrity/performance matrix, and a continuous
72-hour owner-local soak. Run qualification with an explicit isolated report
directory and confirm Worker/harness SHA-256 across runs.
