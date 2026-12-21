# Performance

The build environment is Debian 13 x86-64 with five virtual CPUs on an AMD
EPYC 9V74. Browser runtime qualification is pending. The automated harness
writes per-cycle JSONL and CSV timing, byte throughput and SHA-256 evidence.
It samples process CPU ticks, resident memory and file descriptors. Latency
percentiles use the most recent 10,000 successful cycles. Load throughput is
verified transferred bytes divided by elapsed workload seconds, including any
configured pause between batches.

The preliminary native smoke completed six cycles with two workers, seed 42,
16,384-byte originals and 4,096-byte ranges. It verified 221,184 transferred
bytes. Final artifact measurements are delivered with the package. These
synthetic transfers validate the direct data path.

Measure full-segment and random seek results separately when comparing
against Python because the August server always returned whole files.
Use isolated baskets and the same disk, fixture sizes and run parameters
for the two implementations. Resource use under 50 GB objects, 100 GB
mixed traffic, four concurrent 50 Mb/s media streams, Chrome playback and
100k history are distinct gates. See [ACCEPTANCE.md](ACCEPTANCE.md).

The repeatable local comparison uses 16 full downloads in four parallel
connections and three history reads over 100,000 synthetic records per worker.
Run it on an idle host with the benchmark and Python variables below.

```sh
PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=.linux-build/august/src \
  python3 linux-worker/tests/benchmark.py linux-worker/target/release/chutey-worker \
  .linux-build/benchmark.json
```
