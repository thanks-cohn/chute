"""Compare GNU and musl CPU, latency and direct-read throughput in alternating trials."""
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import statistics
import sys
from tempfile import TemporaryDirectory
from time import monotonic

import benchmark as fixture

gnu, musl, output = map(Path, sys.argv[1:4])
size = 16 * 1024 * 1024
data = bytes(range(256)) * (size // 256)
digest = hashlib.sha256(data).hexdigest()
trials = 6
downloads = 16
parallel = 4
results = {"GNU": [], "musl": []}
for round_number in range(trials):
    order = [("GNU", gnu), ("musl", musl)]
    if round_number % 2:
        order.reverse()
    for name, binary in order:
        fixture.WORKER = binary.resolve()
        with TemporaryDirectory(dir=output.resolve().parent) as temp:
            root = Path(temp)
            process, port = fixture.launch(root, "Rust")
            try:
                encoded, upload = fixture.call(port, "POST", "/api/upload", data, {
                    "X-Chute-Filename": "benchmark.bin",
                    "Content-Type": "application/octet-stream",
                })
                item_id = json.loads(encoded)["file"]["id"]
                before = fixture.get_status(process.pid)
                start = monotonic()

                def fetch(_):
                    payload, latency = fixture.call(port, "GET", f"/api/files/{item_id}")
                    assert hashlib.sha256(payload).hexdigest() == digest
                    return latency

                with ThreadPoolExecutor(max_workers=parallel) as pool:
                    latencies = sorted(pool.map(fetch, range(downloads)))
                wall = monotonic() - start
                after = fixture.get_status(process.pid)
                results[name].append({
                    "trial": round_number + 1,
                    "median_ms": statistics.median(latencies) * 1000,
                    "p95_ms_nearest_rank": latencies[-1] * 1000,
                    "upload_mib_per_sec": (size / 2**20) / upload,
                    "download_mib_per_sec_including_client_hashes": (size / 2**20) * downloads / wall,
                    "cpu_ticks_load": after["cpu_ticks"] - before["cpu_ticks"],
                    "peak_rss_kib": after["VmHWM_kib"],
                })
            finally:
                fixture.stop(process)
report = {
    "worker_sha256": {name: hashlib.sha256(path.read_bytes()).hexdigest() for name, path in (("GNU", gnu), ("musl", musl))},
    "fixture_bytes": size, "fixture_sha256": digest, "parallel_clients": parallel, "downloads_per_trial": downloads,
    "alternating_order": True, "measurements": results,
    "trial_medians": {
        name: {key: statistics.median(trial[key] for trial in measurements) for key in measurements[0] if key != "trial"}
        for name, measurements in results.items()
    },
}
output.write_text(json.dumps(report, indent=2) + "\n")
print(json.dumps(report["trial_medians"], indent=2))
