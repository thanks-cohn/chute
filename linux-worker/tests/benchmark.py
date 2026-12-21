"""Local synthetic August versus Rust benchmark. Pass release Worker and new output JSON."""
from concurrent.futures import ThreadPoolExecutor
import hashlib
import http.client
import json
import os
from pathlib import Path
import sqlite3
import statistics
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import monotonic, sleep
from urllib.parse import quote

WORKER: Path
OUTPUT: Path
ORIGIN = "chrome-extension://hpcpnigfadojjmnbflfhkfkallfafajb"
SIZE = 8 * 1024 * 1024
DATA = bytes(range(256)) * (SIZE // 256)
DIGEST = hashlib.sha256(DATA).hexdigest()
DATE = "2026-08-22"
STAMP = f"{DATE}T12:00:00.000000Z"


def get_status(pid):
    root = Path("/proc") / str(pid)
    selected = {}
    for line in (root / "status").read_text().splitlines():
        key, _, value = line.partition(":")
        if key in ("VmHWM", "VmRSS"):
            selected[key + "_kib"] = int(value.split()[0])
    selected["fd_count"] = len(list((root / "fd").iterdir()))
    suffix = (root / "stat").read_text().rsplit(")", maxsplit=1)[1].split()
    selected["cpu_ticks"] = int(suffix[11]) + int(suffix[12])
    return selected


def call(port, method, path, data=None, headers=None):
    client = http.client.HTTPConnection("127.0.0.1", port, timeout=30)
    start = monotonic()
    try:
        client.request(method, path, body=data, headers={"Origin": ORIGIN, **(headers or {})})
        response = client.getresponse()
        assert response.status in (200, 201), response.status
        result = response.read()
        return result, monotonic() - start
    finally:
        client.close()


def launch(root, kind):
    ready = root / "ready"
    ready.unlink(missing_ok=True)
    if kind == "Rust":
        (root / "qualification.marker").write_text("chutey-qualification-v1\n")
        child = subprocess.Popen([WORKER, "qualify-serve", root])
    else:
        code = (
            "from pathlib import Path;"
            "from chute.server import ChuteServer;"
            "from chute.store import Store;"
            f"root=Path({str(root)!r});"
            "server=ChuteServer(('127.0.0.1',0),Store(root/'basket'));"
            "(root/'ready').write_text(str(server.server_port));"
            "server.serve_forever()"
        )
        child = subprocess.Popen([sys.executable, "-c", code], env=dict(os.environ, CHUTE_QUIET="1"))
    deadline = monotonic() + 8
    while monotonic() < deadline and child.poll() is None:
        try:
            port = int(ready.read_text())
            call(port, "GET", "/health")
            return child, port
        except (OSError, ValueError):
            sleep(0.03)
    child.kill()
    child.wait()
    raise RuntimeError(f"startup failed for {kind}")


def stop(child):
    child.terminate()
    child.wait(timeout=20)


def seed_history(root, kind):
    basket = root / "basket"
    if kind == "Rust":
        data = basket / "linux-worker-v1"
        with sqlite3.connect(data / "basket.sqlite3") as db:
            rows = ((f"{i:032x}", "fixture.bin", 0, "application/octet-stream", STAMP, DATE, "fixture", 0) for i in range(100000))
            db.executemany("INSERT INTO item(id,name,size,mime,created_at,day,source,active) VALUES(?,?,?,?,?,?,?,?)", rows)
            db.execute("INSERT INTO event(item_id,stamp,kind) SELECT id,?, 'add' FROM item ORDER BY seq", (STAMP,))
        (data / "originals" / f"{99999:032x}").touch()
    else:
        history = basket / "history" / f"{DATE}.tsv"
        with history.open("w") as stream:
            stream.write("# CHUTE-HISTORY\t1\tUTF-8\tTSV\tPCT\n")
            stream.write("# timestamp_utc\tevent\tid\tname\tstored_name\tsize\tmime\tsource_path\n")
            for i in range(100000):
                fields = (STAMP, "add", f"{i:032x}", "fixture.bin", f"{i:032x}-fixture.bin", "0", "application/octet-stream", "fixture")
                stream.write("\t".join(quote(f, safe="") for f in fields) + "\n")


def benchmark(kind):
    with TemporaryDirectory(dir=OUTPUT.parent) as temp:
        root = Path(temp)
        process, port = launch(root, kind)
        try:
            initial = get_status(process.pid)
            body, upload = call(port, "POST", "/api/upload", DATA, {
                "X-Chute-Filename": "benchmark.bin", "Content-Type": "application/octet-stream"
            })
            item_id = json.loads(body)["file"]["id"]
            start = monotonic()

            def fetch(_):
                payload, latency = call(port, "GET", f"/api/files/{item_id}")
                assert hashlib.sha256(payload).hexdigest() == DIGEST
                return latency

            with ThreadPoolExecutor(max_workers=4) as pool:
                latencies = sorted(pool.map(fetch, range(16)))
            elapsed = monotonic() - start
            after = get_status(process.pid)
            result = {
                "upload_mib_per_second": 8 / upload,
                "download_mib_per_second_wall_including_client_hashing": 128 / elapsed,
                "p50_ms": statistics.median(latencies) * 1000,
                "p95_ms": latencies[-1] * 1000,
                "before": initial, "after": after,
                "hashes_checked": len(latencies), "errors": 0,
            }
        finally:
            stop(process)

    with TemporaryDirectory(dir=OUTPUT.parent) as temp:
        root = Path(temp)
        process, _ = launch(root, kind)
        stop(process)
        seed_history(root, kind)
        process, port = launch(root, kind)
        try:
            samples = []
            for _ in range(3):
                body, latency = call(port, "GET", f"/api/history?date={DATE}")
                items = json.loads(body)["files"]
                assert len(items) == 100000
                assert items[0]["id"] == f"{99999:032x}" and items[-1]["id"] == f"{0:032x}"
                samples.append(latency * 1000)
            result["history_100k"] = {
                "response_bytes": len(body), "latency_ms": samples, "resources": get_status(process.pid)
            }
        finally:
            stop(process)
    return result


def main():
    global WORKER, OUTPUT
    WORKER = Path(sys.argv[1]).resolve()
    OUTPUT = Path(sys.argv[2]).resolve()
    findings = {
        "environment": "Debian 13 x86_64, AMD EPYC 9V74, 5 vCPUs, overlayfs",
        "reference": "4c6a9a89620a7de63a0331bbd7f1f5bf403b5d3a",
        "worker_sha256": hashlib.sha256(WORKER.read_bytes()).hexdigest(),
        "sample_bytes": SIZE, "reference_streams": 4, "downloads": 16,
        "fixture_sha256": DIGEST, "kernel": os.uname().release,
    }
    for kind in ("Python", "Rust"):
        findings[kind] = benchmark(kind)
    OUTPUT.write_text(json.dumps(findings, indent=2) + "\n")
    print(json.dumps(findings, indent=2))


if __name__ == "__main__":
    main()
