# Windows Worker consolidation

## Verified references

| Reference | Repository evidence | Strengths retained |
| --- | --- | --- |
| November 3 Windows foundation | Annotated tag `chute-v2.6.1-main-upgrades-2026-11-03-working` peels to `8fc7a3f698632ffa42f2f14db59fa5be7d271e86`; the commit is an ancestor of the named November 3 branch tip and the official Windows baseline. | Native messaging wake, per-user installation and startup, basket and TSV history, browse/calendar/reveal and stable health markers. |
| Official Windows | Release provenance and successful Actions run 44213998146 name `07cd88d143ec32d53bc65dec44b1d400e4736f15`. The release records owner verification of the original binary. | Windows-specific Explorer authorizations, DPAPI-backed grants, native helper, bounded diagnostics and request lanes, two-phase file verification and intake receipts. |
| Official Linux beta | Branch and release point at `8de322abe23f6cbf11773338d6ab051c531fa1d3`. | Strict loopback readiness, durable staging and sanitized storage diagnostics. Origin-less reads provide a Store compatibility example. |

## Findings and choices

- Both Windows references report the November 3 health build marker. It is useful for browser compatibility and cannot identify the binary. The candidate preserves it and records the exact source commit in BUILDINFO. The previous startup/native probe accepted any local HTTP 200. The candidate now requires the Chute health payload and sends the probe directly to loopback with no proxy. This is service recognition, not process authentication.
- Both Windows references can treat a corrupt queue as empty and later overwrite it. The candidate fails closed, keeps the original index, and flushes queue and history writes before return. It preserves the Windows basket format and Linux's principle of keeping published bytes when metadata commits fail. The Windows originals, queue, history and receipts still do not share a transaction. An error after publication remains ambiguous and needs receipt reconciliation.
- Both Windows references share a fixed thumbnail temporary filename. The candidate uses exclusive per-upload staging and flushes before replacement. The public file layout and thumbnail names stay compatible.
- November 3 used a process-name kill during upgrade. Current Windows instead refuses to replace a live or unknown installed process. Keep that protection and stage the new binary before atomic replacement. Quit the existing Worker normally before upgrading. Program replacement is atomic; registry and helper updates do not form a single transaction.
- The official Windows source bounds worker threads and upload body reads but previously left idle header reads open indefinitely. The candidate adds a connection idle timeout. It returns a clear timeout response when possible and logs sanitized upload errors. The legacy Origin policy, existing Explorer checks and loopback configuration stay in place. The Windows reference already allows origin-less basket reads. Linux's Btrfs inode fix is filesystem-specific; Windows keeps the existing free-byte check, staging and hash receipts. Linux SQLite and systemd changes are outside the Windows data and startup contract.
- Preserve the pinned extension files and Windows-specific data, native-host configuration, and destination grants. Usable compatibility with the currently published Store binary requires owner testing in a normal Chrome profile.

## Evidence and gates

`scripts/qualify-windows-transfers.py` measures byte-for-byte downloads, SHA-256 receipts, truncated request cleanup, restart/recall, and per-batch process resource samples. It uses synthetic image, document, video and binary MIME fixtures, including four 32 MiB files. It does not decode those fixtures. The independent Windows CI playback suite uses a real video fixture with the original checked-in extension source in a disposable profile. Neither harness represents a full owner-profile qualification.

The dedicated Actions workflow runs the Windows tests, builds the per-user setup EXE, and retains the checksum, BUILDINFO and qualification reports as Actions artifacts. Owner confirmation still covers the published extension, a real configured-basket upgrade, uninstall through Windows Settings, reboot persistence, filesystem/permission variants and extended use on the target machine. Keep the existing official releases in place until those checks succeed.
