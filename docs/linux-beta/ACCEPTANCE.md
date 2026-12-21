# Acceptance record

| Gate | Status |
| --- | --- |
| Pinned August corpus and source boundary | PASS. Verified beta base and pinned reference tree |
| Python golden HTTP bodies/status and original/thumbnail hashes | PASS. 20 native responses and both file-effect hashes matched the recorded oracle |
| Legacy dry run, import, unchanged input, recall/export | PASS in an isolated fixture |
| Native HTTP, Origin, Range, crash during upload, monitor restart and graceful stop | PASS in preliminary smoke. Six mixed cycles and 221,184 verified bytes |
| Actual Store ID and package identity | ID provided by owner. Installed manifest, version and script hash verification pending |
| Chrome attachment, drag-out, shelf, popup, bin, thumbnails and Chrome restart | NOT_RUN. Test the real Chrome Store package in Garuda as described in STORE-CHECKLIST.md |
| Wayland/X11, Linux-user separation and OS lifecycle | NOT_RUN. Cloud shell lacks the Garuda desktop and a systemd user manager |
| Extended, 72-hour and very-large media tests | 72-hour and very-large media NOT_RUN. See the delivered native harness reports for executed bounded loads |
| Installer, packaging and ABI | The package's BUILDINFO and delivery report record final artifact inspection and installation checks |

Release remains gated on real Store behavior, second-user isolation, systemd
upgrade/rollback, the remaining integrity/performance matrix, and a continuous
72-hour owner-local soak. Run qualification with an explicit isolated report
directory and confirm Worker/harness SHA-256 across runs.
