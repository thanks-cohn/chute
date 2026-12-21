# Performance

The build environment is Debian 13 x86-64 with five virtual CPUs on an AMD
EPYC 9V74. Browser runtime qualification is pending. The automated harness
writes per-cycle JSONL and CSV timing, byte throughput and SHA-256 evidence.
It samples process CPU ticks, resident memory and file descriptors. Latency
percentiles use the most recent 10,000 successful cycles. Load throughput is
verified transferred bytes divided by elapsed workload seconds, including any
configured pause between batches.

Both extracted release packages ran seed 42 with 1,000 mixed cycles and four
concurrent tasks, completing all cycles without failures.

| Bounded load | GNU | musl |
| --- | --- | --- |
| 1,000 cycles with 16 KiB originals and 4 KiB ranges | 31.84 s, p95 154.22 ms | 30.30 s, p95 136.58 ms |
| 12 cycles with 16 MiB originals and 512 KiB ranges | 1.12 s | 1.24 s |
| Verified bytes in the 12-cycle load | 408,944,640 | 408,944,640 |
| Full-day history with 100,000 synthetic entries, three reads | 123–213 ms | 126–168 ms |

The August Python oracle took 1,090–1,416 ms for the equivalent 100,000-entry
history across the two sessions. It sent 17,600,075 response bytes. Both Rust
packages sent 16,400,069 bytes. Peak RSS during those Rust queries was
82,748 KiB for GNU and 48,300 KiB for musl. The history benchmark seeds
metadata directly and measures a populated query.

A separate paired test alternated the GNU and musl Workers across six
trials per Worker, with four clients verifying 16 downloads of a 16 MiB
fixture per trial. Median aggregate loopback throughput, including the Python
client SHA-256 work, was 814 MiB/s for GNU and 870 MiB/s for musl. Median
full-download p95s across the trials were 93.2 ms and 92.8 ms. Median peak
Worker RSS was 9,160 KiB and 6,986 KiB. Short-run variation remains visible
in the media load and individual trials. These figures cover Debian 13 and
its local filesystem, CPU and cache conditions. They do not establish
sustained 4K behavior, 50 GB transfers or 100 GB mixed traffic.

The repeatable local comparison uses 16 full downloads in four parallel
connections and three history reads over 100,000 synthetic records per worker.
Run it on an idle host with the benchmark and Python variables below.

```sh
PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=.linux-build/august/src \
  python3 linux-worker/tests/benchmark.py linux-worker/target/release/chutey-worker \
  .linux-build/benchmark.json
```

Repeat the alternating ABI comparison with the extracted packages.

```sh
PYTHONDONTWRITEBYTECODE=1 python3 linux-worker/tests/compare_abi.py \
  dist/linux-beta/Chutey-Linux-x86_64/chutey-worker \
  dist/linux-beta/musl/Chutey-Linux-x86_64/chutey-worker \
  .linux-build/paired-performance.json
```
