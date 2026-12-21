# Reliability monitor

The Worker runs a probe at startup and then every 30 seconds by default.
Set `CHUTE_HEALTH_INTERVAL_SECONDS` to 5–3600 seconds. A check exercises the
Worker's local HTTP health contract and queries SQLite. If an original exists,
the probe opens the most recent one and checks its size and type. This is a
small representative functional test. A successful probe cannot establish
whole-basket integrity, Chrome availability, or the completion of a transfer.
Qualification checks the complete bytes by SHA-256.

`linux-worker/src/reliability.rs` computes results from supplied timestamps,
outcomes and counts so Windows can supply its own clocks, boot identity,
functional probes and storage adapter. `monitor.rs` implements the Linux
adapter. Records persist in private `linux-worker-v1/reliability.json` under
an interprocess lock. Replacement uses a same-directory temporary file,
file fsync, rename and directory fsync. Reports contain counters and the
most recent 128 categorized events with UTC Unix seconds. Public exports
omit boot identity and personal data. No telemetry is sent.

| Measurement | Calculation |
| --- | --- |
| Process uptime | Monotonic seconds since monitor start, as of the last persisted sample |
| Continuous and longest health | Monotonic interval between two healthy observations on either side of a valid sample span. The series resets on a failed check, missing observation, reboot, new process or shutdown |
| Cumulative verified availability | Sum of credited healthy seconds across runs. Percentage divides healthy seconds by healthy plus confirmed unavailable seconds. The latter requires adjacent unhealthy samples |
| Unobserved periods | Shutdown/boot gaps and transitions between healthy and unavailable are excluded from the percentage. Pending time after the last sample is shown separately |
| Major failure and MTBF | An incident opens on functional unavailability, an integrity violation or a same-boot process exit without its stop record. MTBF divides completed verified healthy exposure preceding those incidents by the count of major incidents |
| Automatic recovery and MTTR | Each subsequent automatic functional verification during an incident is an attempt. A healthy check closes the incident. MTTR uses UTC elapsed between observed incident detection and the first subsequent successful check, averaged over resolved incidents |
| Success and failure counts | Application HTTP statuses for operations, excluding health and OPTIONS. A dispatched 2xx counts as success. Late streaming completion is measured by the harness. Interruption can lose counters since the last commit |
| Manual intervention | The operator explicitly records that a required manual action occurred. Time since that event and time since the last major incident use UTC elapsed and are null until observed |
| Integrity and unrecoverable failures | Missing/inconsistent representative originals or failed original integrity checks require review. No automatic original repair is performed |

Linux compares its suspend-inclusive clock with monotonic elapsed time to
identify sleep across a sample interval. Missed samples and wall-clock
discontinuities are separate. A graceful SIGTERM or SIGINT records an
intentional shutdown. A same-boot worker start without the previous stop
record records an unexpected exit. A boot-ID change without a stop
record is classified as an unclean boot transition because the prior
cause cannot be observed. Clock changes and system outages bound the
accuracy of cross-process UTC durations. Start failures before the
storage lock and monitor record are available are visible in the journal
and may be absent from the history.

```sh
chutey-worker reliability
chutey-worker reliability --json
chutey-worker reliability --export ./reliability.json
chutey-worker reliability --record-intervention
```

Upgrades and uninstall retain records. A different basket has its own series.
There is no reset flag. To intentionally reset, stop the Worker and move
`reliability.json` to a private, dated backup name. Keep both reports when
comparing across a reset. Treat report corruption as a storage incident.

The harness exercises killed-process restart, retained originals, continued
monitor recording and graceful stop against its isolated basket. It stores
periodic snapshots and a final reliability report. Actual suspend, logout
and reboot remain owner-local tests.

A separate native fault check deliberately shortened a disposable
original. The Worker returned a sanitized storage error and persisted
the integrity failure. Restoring the fixture bytes led to a subsequent
healthy observation and a recorded recovery. The cancellation check
also confirmed that SIGINT ends an isolated workload, stops its Worker
gracefully and preserves an explicitly incomplete report.
