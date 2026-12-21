"""Exercise the Windows source worker HTTP contract in an isolated basket."""
import argparse
import hashlib
import http.client
import json
import os
import socket
import tempfile
import threading
import time
from pathlib import Path

from chute.runtime_log import resource_snapshot
from chute.server import ChuteServer
from chute.store import Store

ORIGIN = "chrome-extension://hpcpnigfadojjmnbflfhkfkallfafajb"
FIXTURES = (
    ("image.png", "image/png"),
    ("document.pdf", "application/pdf"),
    ("video.mp4", "video/mp4"),
    ("file.bin", "application/octet-stream"),
)


def request(port, method, route, expected, body=None, headers=None):
    link = http.client.HTTPConnection("127.0.0.1", port, timeout=20)
    try:
        link.request(method, route, body, headers or {})
        response = link.getresponse()
        data = response.read()
        if response.status != expected:
            raise RuntimeError(f"{method} {route}: HTTP {response.status}, expected {expected}")
        return data
    finally:
        link.close()


def exercise(report, cycles):
    with tempfile.TemporaryDirectory(prefix="Chutey qualification ") as directory:
        root = Path(directory)
        last_id = None
        for start in range(0, cycles, 100):
            server = ChuteServer(("127.0.0.1", 0), Store(root))
            thread = threading.Thread(target=server.serve_forever)
            thread.start()
            port = server.server_port
            try:
                request(port, "GET", "/health", 200)
                request(port, "POST", "/api/upload", 403, b"denied")
                if last_id is not None:
                    request(port, "POST", f"/api/recall/{last_id}", 200, headers={"Origin": ORIGIN})
                    if request(port, "GET", f"/api/files/{last_id}", 200) != last_payload:
                        raise RuntimeError("Restart or recall changed bytes")
                    request(port, "DELETE", f"/api/files/{last_id}", 200, headers={"Origin": ORIGIN})
                    report["restart_recalls"] += 1
                with socket.create_connection(("127.0.0.1", port), 10) as connection:
                    connection.sendall(
                        f"POST /api/upload HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n"
                        f"Origin: {ORIGIN}\r\nContent-Length: 2048\r\n\r\npartial".encode()
                    )
                    connection.shutdown(socket.SHUT_WR)
                    response = http.client.HTTPResponse(connection)
                    response.begin()
                    if response.status != 400:
                        raise RuntimeError(f"Interrupted upload returned {response.status}")
                    response.read()
                if list(root.rglob("*.part")):
                    raise RuntimeError("Interrupted upload left staging files")
                report["interrupted"] += 1
                for cycle in range(start, min(cycles, start + 100)):
                    name, mime = FIXTURES[cycle % len(FIXTURES)]
                    size = 32 * 1024**2 if cycle < len(FIXTURES) else 8192 + cycle
                    payload = os.urandom(size)
                    digest = hashlib.sha256(payload).hexdigest()
                    response = request(port, "POST", "/api/upload", 201, payload, {
                        "Origin": ORIGIN, "X-Chute-Filename": name, "Content-Type": mime,
                    })
                    item = json.loads(response)
                    last_id = item["file"]["id"]
                    last_payload = payload
                    downloaded = request(port, "GET", f"/api/files/{last_id}", 200)
                    if downloaded != payload or item["receipt"]["sha256"] != digest:
                        raise RuntimeError("Transfer or receipt hash mismatch")
                    request(port, "DELETE", f"/api/files/{last_id}", 200, headers={"Origin": ORIGIN})
                    report["completed"] += 1
                    report["verified_bytes"] += size
                report["resources"].append(resource_snapshot())
            finally:
                server.shutdown()
                thread.join()
                server.server_close()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--cycles", type=int, default=1000)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    start = time.monotonic()
    report = dict(result="FAIL", completed=0, verified_bytes=0, restart_recalls=0,
                  interrupted=0, resources=[], platform=os.name, media="synthetic MIME fixtures")
    try:
        exercise(report, args.cycles)
        report["result"] = "PASS"
    finally:
        report["elapsed_seconds"] = round(time.monotonic() - start, 3)
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
