"""Capture the August HTTP oracle in a temporary basket using an ephemeral IPv4 port."""
import hashlib
import http.client
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Thread
from urllib.parse import quote

from chute.server import ChuteServer
from chute.store import Store

os.environ["CHUTE_QUIET"] = "1"
origin = "chrome-extension://" + "a" * 32
with TemporaryDirectory() as root:
    server = ChuteServer(("127.0.0.1", 0), Store(Path(root)))
    thread = Thread(target=server.serve_forever)
    thread.start()
    results = {}

    def call(label, method, path, body=None, headers=None):
        with_connection = http.client.HTTPConnection(*server.server_address, timeout=3)
        with_connection.request(method, path, body=body, headers=headers or {})
        response = with_connection.getresponse()
        data = response.read()
        selected = {
            key.lower(): response.getheader(key)
            for key in ("Content-Type", "Cache-Control", "Access-Control-Allow-Origin", "Content-Disposition")
            if response.getheader(key)
        }
        payload = json.loads(data) if selected.get("content-type", "").startswith("application/json") else {
            "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()
        }
        results[label] = [response.status, selected, payload]
        with_connection.close()
        return payload

    try:
        call("health", "GET", "/health")
        call("empty_history", "GET", "/api/history")
        call("preflight", "OPTIONS", "/api/upload", headers={"Origin": origin})
        call("forbidden_upload", "POST", "/api/upload", b"x")
        call("missing_length", "POST", "/api/upload", headers={
            "Origin": origin, "Transfer-Encoding": "chunked"
        })
        headers = {"Origin": origin, "X-Chute-Filename": quote("café.png"), "X-Chute-Mime": "image/png"}
        item = call("upload", "POST", "/api/upload", b"original\x00\xff", headers)["file"]
        duplicate = call("duplicate", "POST", "/api/upload", b"", headers)["file"]
        item_id = item["id"]
        file_path = f"/api/files/{item_id}"
        thumb_path = f"/api/thumbnails/{item_id}"
        call("list", "GET", "/api/files")
        call("original", "GET", file_path, headers={"Origin": "https://example.test"})
        call("missing_thumb", "GET", thumb_path)
        call("bad_thumb_mime", "POST", thumb_path, b"thumb", {"Origin": origin})
        call("write_thumb", "POST", thumb_path, b"thumb", {"Origin": origin, "Content-Type": "image/webp"})
        call("read_thumb", "GET", thumb_path)
        call("delete", "DELETE", f"/api/files/{duplicate['id']}")
        call("delete_again", "DELETE", f"/api/files/{duplicate['id']}")
        call("clear", "POST", "/api/clear")
        day = item["created_at"][:10]
        call("history", "GET", f"/api/history?date={day}")
        call("read_after_clear", "GET", file_path)
        call("recall", "POST", f"/api/recall/{item_id}")
        call("unknown", "GET", "/does-not-exist")
        root = Path(root)
        results["effects"] = {
            "original_sha256": hashlib.sha256(next((root / "files").glob(f"{item_id}-*")).read_bytes()).hexdigest(),
            "thumbnail_sha256": hashlib.sha256((root / "thumbs" / f"{item_id}.webp").read_bytes()).hexdigest(),
            "queue": json.loads((root / "queue.json").read_text()),
            "history_events": [
                line.split("\t")[1] for line in (root / "history" / f"{day}.tsv").read_text().splitlines()
                if not line.startswith("#")
            ],
        }
        normalized = json.dumps(results, indent=2, ensure_ascii=False)
        for index, row in enumerate((item, duplicate), start=1):
            normalized = normalized.replace(row["id"], f"<id{index}>").replace(row["created_at"], f"<time{index}>")
        print(normalized.replace(day, "<utc-day>"))
    finally:
        server.shutdown()
        server.server_close()
        thread.join()
