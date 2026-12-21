"""Compare the native HTTP candidate and migration with the pinned Python fixture."""
import hashlib
import http.client
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import monotonic, sleep
from urllib.parse import quote

from chute.store import Store

HERE = Path(__file__).resolve().parent
GOLDEN = json.loads((HERE / "august-golden.json").read_text())
ORIGIN = "chrome-extension://hpcpnigfadojjmnbflfhkfkallfafajb"
WEB = "https://attachment.example"
BINARY = Path(sys.argv[1]).resolve()


def normalize(values, ids, day):
    encoded = json.dumps(values)
    for index, item in enumerate(ids, start=1):
        encoded = encoded.replace(item["id"], f"<id{index}>").replace(item["created_at"], f"<time{index}>")
    return json.loads(encoded.replace(day, "<utc-day>"))


def start(root):
    ready = root / "ready"
    ready.unlink(missing_ok=True)
    (root / "qualification.marker").write_text("chutey-qualification-v1\n")
    process = subprocess.Popen([BINARY, "qualify-serve", root], stdout=subprocess.DEVNULL)
    end = monotonic() + 5
    while not ready.exists() and monotonic() < end and process.poll() is None:
        sleep(0.025)
    if not ready.exists():
        process.kill()
        process.wait()
        raise RuntimeError("candidate failed to start")
    return process, int(ready.read_text())


def call(port, method, path, body=None, origin=ORIGIN, headers=None):
    headers = dict(headers or {})
    if origin:
        headers["Origin"] = origin
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        connection.request(method, path, body=body, headers=headers)
        response = connection.getresponse()
        data = response.read()
        content_type = response.getheader("Content-Type", "")
        result = json.loads(data) if content_type.startswith("application/json") else {
            "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()
        }
        return response.status, result
    finally:
        connection.close()


def contract(root):
    process, port = start(root)
    try:
        def request(method, path, **kwargs):
            return call(port, method, path, **kwargs)

        def check(label, method, path, **kwargs):
            results[label] = list(request(method, path, **kwargs))

        results = {}
        check("health", "GET", "/health")
        check("empty_history", "GET", "/api/history")
        check("preflight", "OPTIONS", "/api/upload")
        check("forbidden_upload", "POST", "/api/upload", body=b"x", origin=None)
        check("missing_length", "POST", "/api/upload", headers={"Transfer-Encoding": "chunked"})
        headers = {"X-Chute-Filename": quote("café.png"), "X-Chute-Mime": "image/png"}
        check("upload", "POST", "/api/upload", body=b"original\x00\xff", headers=headers)
        check("duplicate", "POST", "/api/upload", body=b"", headers=headers)
        item, duplicate = (results[key][1]["file"] for key in ("upload", "duplicate"))
        file_path = f'/api/files/{item["id"]}'
        thumb_path = f'/api/thumbnails/{item["id"]}'
        check("list", "GET", "/api/files")
        check("original", "GET", file_path, origin=WEB)
        check("missing_thumb", "GET", thumb_path)
        check("bad_thumb_mime", "POST", thumb_path, body=b"thumb")
        check("write_thumb", "POST", thumb_path, body=b"thumb", headers={"Content-Type": "image/webp"})
        check("read_thumb", "GET", thumb_path)
        check("delete", "DELETE", f'/api/files/{duplicate["id"]}')
        check("delete_again", "DELETE", f'/api/files/{duplicate["id"]}')
        check("clear", "POST", "/api/clear")
        day = item["created_at"][:10]
        check("history", "GET", f"/api/history?date={day}")
        check("read_after_clear", "GET", file_path)
        check("recall", "POST", f'/api/recall/{item["id"]}')
        check("unknown", "GET", "/does-not-exist")
        results = normalize(results, (item, duplicate), day)
        for label, (status, value) in results.items():
            assert (status, value) == (GOLDEN[label][0], GOLDEN[label][2]), (label, status, value)
        data = root / "basket/linux-worker-v1"
        assert hashlib.sha256((data / "originals" / item["id"]).read_bytes()).hexdigest() == GOLDEN["effects"]["original_sha256"]
        assert hashlib.sha256((data / "thumbs" / f'{item["id"]}.webp').read_bytes()).hexdigest() == GOLDEN["effects"]["thumbnail_sha256"]
        print(f"matched {len(results)} August golden status/body captures and 2 disk hashes")
    finally:
        process.terminate()
        assert process.wait(timeout=15) == 0


def migration(root):
    basket = root / "basket"
    original = b"legacy original bytes\x00\xff"
    reference = Store(basket)
    from io import BytesIO

    stored = reference.add_stream("same-name.txt", BytesIO(original), len(original))
    reference.clear()
    backups = {path.relative_to(basket): path.read_bytes() for path in basket.rglob("*") if path.is_file()}
    env = dict(os.environ, CHUTE_HOME=str(basket))
    subprocess.run([BINARY, "migrate", "--dry-run"], env=env, check=True)
    assert not (basket / "linux-worker-v1").exists()
    subprocess.run([BINARY, "migrate", "--import"], env=env, check=True)
    assert all((basket / relative).read_bytes() == saved for relative, saved in backups.items())
    process, port = start(root)
    try:
        status, item = call(port, "POST", f"/api/recall/{stored.id}")
        assert status == 200 and item["file"]["name"] == stored.name
        status, binary = call(port, "GET", f"/api/files/{stored.id}", origin=WEB)
        assert status == 200 and binary["sha256"] == hashlib.sha256(original).hexdigest()
    finally:
        process.terminate()
        assert process.wait(timeout=15) == 0
    export = root / "export"
    subprocess.run([BINARY, "export", export], env=env, check=True)
    restored = Store(export)
    assert restored.get(stored.id)[1].read_bytes() == original
    assert restored.list()[0].id == stored.id
    print("validated read-only dry run, import, recall, original hash, and August export")


if __name__ == "__main__":
    for test in (contract, migration):
        with TemporaryDirectory(dir=Path.cwd()) as temp:
            test(Path(temp))
