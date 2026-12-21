from __future__ import annotations

import json
import mimetypes
import os
import shutil
import tempfile
import threading
import uuid
import zipfile
from dataclasses import asdict, dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import BinaryIO, Callable, Iterable
from urllib.parse import quote, unquote

_LOCK = threading.RLock()
_HISTORY_MAGIC = "# CHUTE-HISTORY\t1\tUTF-8\tTSV\tPCT\n"
_HISTORY_COLUMNS = "# timestamp_utc\tevent\tid\tname\tstored_name\tsize\tmime\tsource_path\n"
_CUSTOM_PREFIX = "custom-thumbnails/"


def data_home() -> Path:
    override = os.environ.get("CHUTE_HOME")
    if override:
        return Path(override).expanduser().resolve()
    return (Path.home() / "Chute").resolve()


def utc_timestamp() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="microseconds").replace("+00:00", "Z")


def _encode_field(value: str) -> str:
    return quote(str(value), safe="-._~")


def _decode_field(value: str) -> str:
    return unquote(value)


@dataclass(frozen=True)
class QueueItem:
    id: str
    name: str
    stored_name: str
    size: int
    mime: str
    created_at: str
    source_path: str


class Store:
    def __init__(self, root: Path | None = None) -> None:
        self.root = (root or data_home()).expanduser().resolve()
        self.files_dir = self.root / "files"
        self.thumbs_dir = self.root / "thumbs"
        self.custom_thumbs_dir = self.root / "custom-thumbnails"
        self.history_dir = self.root / "history"
        self.queue_path = self.root / "queue.json"
        self.highlights = None
        self.intakes = {}
        self.files_dir.mkdir(parents=True, exist_ok=True)
        self.thumbs_dir.mkdir(parents=True, exist_ok=True)
        self.custom_thumbs_dir.mkdir(parents=True, exist_ok=True)
        self.history_dir.mkdir(parents=True, exist_ok=True)
        if not self.queue_path.exists():
            self._write_queue([])
        if (self.root/'highlights.sqlite3').exists():
            from .highlights import Highlights
            self.highlights = Highlights(self)

    def _read_queue(self) -> list[dict]:
        try:
            data = json.loads(self.queue_path.read_text(encoding="utf-8"))
        except FileNotFoundError:
            return []
        except (UnicodeError, json.JSONDecodeError) as exc:
            raise OSError("Basket index is unreadable; repair or restore it before writing") from exc
        if not isinstance(data, list) or any(not isinstance(row, dict) for row in data):
            raise OSError("Basket index has an invalid format; repair or restore it before writing")
        return data

    def _write_queue(self, rows: list[dict]) -> None:
        self.root.mkdir(parents=True, exist_ok=True)
        fd, temp_name = tempfile.mkstemp(prefix="queue-", suffix=".json", dir=self.root)
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as handle:
                json.dump(rows, handle, separators=(",", ":"), ensure_ascii=False)
                handle.write("\n")
                handle.flush()
                os.fsync(handle.fileno())
            os.replace(temp_name, self.queue_path)
        finally:
            if os.path.exists(temp_name):
                os.unlink(temp_name)

    def _append_queue(self, item: QueueItem) -> None:
        rows = self._read_queue()
        if not any(row.get("id") == item.id for row in rows):
            rows.append(asdict(item))
            self._write_queue(rows)

    def _stored_path(self, stored_name: object) -> Path:
        value = str(stored_name or "")
        leaf = Path(value).name
        if value.startswith(_CUSTOM_PREFIX):
            return self.custom_thumbs_dir / leaf
        return self.files_dir / leaf

    def _history_path(self, timestamp: str) -> Path:
        return self.history_dir / f"{timestamp[:10]}.tsv"

    def _append_history(self, event: str, item: QueueItem, timestamp: str | None = None) -> None:
        stamp = timestamp or utc_timestamp()
        path = self._history_path(stamp)
        new_file = not path.exists() or path.stat().st_size == 0
        fields = (
            stamp,
            event,
            item.id,
            item.name,
            item.stored_name,
            str(item.size),
            item.mime,
            item.source_path,
        )
        with path.open("a", encoding="utf-8", newline="\n") as handle:
            if new_file:
                handle.write(_HISTORY_MAGIC)
                handle.write(_HISTORY_COLUMNS)
            handle.write("\t".join(_encode_field(field) for field in fields))
            handle.write("\n")
            handle.flush()
            os.fsync(handle.fileno())

    def _parse_history_line(self, line: str) -> tuple[str, str, QueueItem] | None:
        if not line or line.startswith("#"):
            return None
        parts = line.rstrip("\n").split("\t")
        if len(parts) != 8:
            return None
        stamp, event, item_id, name, stored_name, size, mime, source_path = (
            _decode_field(part) for part in parts
        )
        try:
            item_size = int(size)
        except ValueError:
            return None
        item = QueueItem(
            id=item_id,
            name=name,
            stored_name=stored_name,
            size=item_size,
            mime=mime,
            created_at=stamp,
            source_path=source_path,
        )
        return stamp, event, item

    def history_dates(self) -> list[str]:
        dates = [
            path.stem
            for path in self.history_dir.glob("????-??-??.tsv")
            if path.is_file()
        ]
        dates.sort(reverse=True)
        return dates

    def history_month_counts(self, month: str) -> dict[str, int]:
        """Count original saves per UTC history date, independent of live basket.

        This reads preserved 'add' events, not queue.json: clearing and recalling
        items never reduces or increases the number of original saves.
        """
        if (
            len(month) != 7
            or month[4] != "-"
            or not (month[:4].isdigit() and month[5:].isdigit())
            or not 1 <= int(month[5:]) <= 12
        ):
            raise ValueError("month must be YYYY-MM")

        counts: dict[str, int] = {}
        for day in self.history_dates():
            if not day.startswith(month + "-"):
                continue
            seen: set[str] = set()
            path = self.history_dir / f"{day}.tsv"
            for line in path.read_text(encoding="utf-8").splitlines():
                parsed = self._parse_history_line(line)
                if parsed is None:
                    continue
                _timestamp, event, item = parsed
                if event == "add":
                    seen.add(item.id)
            if seen:
                counts[day] = len(seen)
        return counts

    def history_day(self, day: str | None = None) -> list[QueueItem]:
        dates = self.history_dates()
        if day is None:
            if not dates:
                return []
            day = dates[0]
        path = self.history_dir / f"{day}.tsv"
        if not path.is_file():
            return []
        items: list[QueueItem] = []
        for line in path.read_text(encoding="utf-8").splitlines():
            parsed = self._parse_history_line(line)
            if parsed and parsed[1] == "add":
                items.append(parsed[2])
        items.reverse()
        return items

    def history_page(
        self, offset: int, limit: int, day: str | None = None
    ) -> tuple[list[QueueItem], bool]:
        """Read at most one page of saved metadata across dates, newest first.

        The original 'add' events remain intact after clear/remove. Only
        metadata for the requested page is returned to the browser; bytes and
        thumbnails are retrieved on demand by separate endpoints.
        """
        if offset < 0 or not 1 <= limit <= 500:
            raise ValueError("invalid history pagination")
        dates = [day] if day is not None else self.history_dates()
        remaining = offset
        page: list[QueueItem] = []
        for history_date in dates:
            # Retain only one day's metadata in memory at a time.
            entries = self.history_day(history_date)
            if remaining >= len(entries):
                remaining -= len(entries)
                continue
            for item in entries[remaining:]:
                page.append(item)
                if len(page) > limit:
                    return page[:limit], True
            remaining = 0
        return page, False

    def live_page(self, offset: int, limit: int) -> tuple[list[QueueItem], bool]:
        if offset < 0 or not 1 <= limit <= 500:
            raise ValueError("invalid live pagination")
        active = self.list()
        return active[offset:offset + limit], len(active) > offset + limit

    def previous_history_date(self, day: str) -> str | None:
        dates = self.history_dates()
        try:
            index = dates.index(day)
        except ValueError:
            return dates[0] if dates else None
        return dates[index + 1] if index + 1 < len(dates) else None

    def next_history_date(self, day: str) -> str | None:
        dates = self.history_dates()
        try:
            index = dates.index(day)
        except ValueError:
            return None
        return dates[index - 1] if index > 0 else None

    def _find_history_item(self, item_id: str) -> QueueItem | None:
        for day in self.history_dates():
            path = self.history_dir / f"{day}.tsv"
            with path.open(encoding="utf-8") as history:
                for line in history:
                    parsed = self._parse_history_line(line) if line.endswith("\n") else None
                    if parsed and parsed[1] == "add" and parsed[2].id == item_id:
                        return parsed[2]
        return None

    def list(self) -> list[QueueItem]:
        with _LOCK:
            # Never silently rewrite queue metadata because an artifact is
            # momentarily unavailable. Missing files can be recovered later.
            valid = [
                row
                for row in self._read_queue()
                if self._stored_path(row.get("stored_name", "")).is_file()
            ]
            valid.sort(key=lambda row: row.get("created_at", ""), reverse=True)
            return [QueueItem(**row) for row in valid]

    def active_ids(self) -> set[str]:
        return {item.id for item in self.list()}

    def add_many(self, paths: Iterable[Path]) -> list[QueueItem]:
        return [self.add(path) for path in paths]

    def add(self, path: Path) -> QueueItem:
        source = path.expanduser().resolve()
        if not source.exists():
            raise FileNotFoundError(f"No such file or directory: {path}")

        prepared, display_name, cleanup = self._prepare(source)
        try:
            item_id = uuid.uuid4().hex
            safe_name = Path(display_name).name or "file"
            stored_name = f"{item_id}-{safe_name}"
            destination = self.files_dir / stored_name
            shutil.copy2(prepared, destination)
            mime = mimetypes.guess_type(display_name)[0] or "application/octet-stream"
            item = QueueItem(
                id=item_id,
                name=display_name,
                stored_name=stored_name,
                size=destination.stat().st_size,
                mime=mime,
                created_at=utc_timestamp(),
                source_path=str(source),
            )
            with _LOCK:
                self._append_queue(item)
                self._append_history("add", item, item.created_at)
            return item
        finally:
            cleanup()

    def add_stream(
        self,
        name: str,
        stream: BinaryIO,
        size: int,
        mime: str | None = None,
        source_path: str = "browser-drop",
        *, expected_sha256: str | None = None, check: Callable[[], None] = lambda: None, item_id: str | None = None,
    ) -> QueueItem:
        return self._add_stream_to(
            self.files_dir,
            "",
            name,
            stream,
            size,
            mime=mime,
            source_path=source_path, expected_sha256=expected_sha256, check=check, item_id=item_id,
        )

    def add_custom_stream(
        self,
        name: str,
        stream: BinaryIO,
        size: int,
        mime: str | None = "image/webp",
        source_path: str = "browser-custom-thumbnail",
    ) -> QueueItem:
        return self._add_stream_to(
            self.custom_thumbs_dir,
            _CUSTOM_PREFIX,
            name,
            stream,
            size,
            mime=mime,
            source_path=source_path,
        )

    def _add_stream_to(
        self,
        directory: Path,
        stored_prefix: str,
        name: str,
        stream: BinaryIO,
        size: int,
        *,
        mime: str | None,
        source_path: str,
        expected_sha256: str | None = None, check: Callable[[], None] = lambda: None, item_id: str | None = None,
    ) -> QueueItem:
        if size < 0:
            raise ValueError("Upload size cannot be negative")

        display_name = Path(name).name.strip() or "browser-file"
        item_id = item_id or uuid.uuid4().hex
        if len(item_id)!=32 or any(c not in "0123456789abcdef" for c in item_id):raise ValueError("Invalid intake identity")
        leaf_name = f"{item_id}-{display_name}"
        stored_name = f"{stored_prefix}{leaf_name}"
        destination = directory / leaf_name
        partial = directory / f".{leaf_name}.part"
        remaining = size
        if shutil.disk_usage(directory).free < size + 1024*1024:raise ValueError("Insufficient destination disk space for this file.")
        if destination.exists():raise ValueError("Intake already exists; reconcile its receipt before retrying.")
        import hashlib
        incoming=hashlib.sha256();staging_owned=False
        with _LOCK:
            if item_id in self.intakes:raise ValueError('Import is already active. Wait and reconcile its receipt.')
            if len(self.intakes)>=2:raise ValueError('The companion is receiving two files. Wait before another import.')
            self.intakes[item_id]={'id':item_id,'state':'RECEIVING','size':size,'bytes':0}
        try:
            with partial.open("xb") as handle:
                staging_owned=True
                while remaining:
                    check()
                    chunk = stream.read(min(1024 * 1024, remaining))
                    if not chunk:
                        raise ValueError("Upload ended before the declared size")
                    handle.write(chunk);incoming.update(chunk)
                    remaining -= len(chunk)
                    self.intakes[item_id]['bytes']=size-remaining
                handle.flush();os.fsync(handle.fileno())
            self.intakes[item_id]['state']='VERIFYING'
            digest=hashlib.sha256()
            with partial.open('rb') as verify:
                while chunk:=verify.read(262144):check();digest.update(chunk)
            if digest.hexdigest()!=incoming.hexdigest() or (expected_sha256 is not None and digest.hexdigest()!=expected_sha256):raise ValueError('Staged file integrity verification failed.')
            check()
            os.replace(partial, destination)

            item = QueueItem(
                id=item_id,
                name=display_name,
                stored_name=stored_name,
                size=destination.stat().st_size,
                mime=mime or mimetypes.guess_type(display_name)[0] or "application/octet-stream",
                created_at=utc_timestamp(),
                source_path=source_path,
            )
            with _LOCK:
                self._append_queue(item)
                self._append_history("add", item, item.created_at)
            receipts=self.root/'upload-receipts';receipts.mkdir(exist_ok=True)
            receipt_path=receipts/(item.id+'.json');receipt_temp=receipt_path.with_suffix('.part')
            info=destination.stat()
            with receipt_temp.open('w',encoding='utf-8') as receipt:
                json.dump({'id':item.id,'size':item.size,'sha256':digest.hexdigest(),'mtime_ns':info.st_mtime_ns},receipt);receipt.flush();os.fsync(receipt.fileno())
            os.replace(receipt_temp,receipt_path)
            return item
        except Exception:
            if staging_owned:partial.unlink(missing_ok=True)
            raise
        finally:
            with _LOCK:self.intakes.pop(item_id,None)

    def upload_receipt(self,ident):
        if not isinstance(ident,str) or len(ident)!=32 or any(c not in '0123456789abcdef' for c in ident):raise ValueError('Invalid import ID.')
        with _LOCK:
            if ident in self.intakes:return dict(self.intakes[ident])
        found=self.get(ident)
        if not found:return {'id':ident,'state':'NOT_FOUND','error':'No saved item receipt. Inspect pending files before a manual retry.'}
        try:receipt=json.loads((self.root/'upload-receipts'/(ident+'.json')).read_text())
        except (OSError,ValueError):return {'id':ident,'state':'UNCERTAIN','error':'File exists but its verified import receipt is unavailable. Do not repeat the upload.'}
        info=found[1].stat()
        return {**receipt,'state':'COMMITTED' if (info.st_size,info.st_mtime_ns)==(receipt['size'],receipt['mtime_ns']) else 'UNCERTAIN'}

    def _prepare(self, source: Path) -> tuple[Path, str, Callable[[], None]]:
        if source.is_file():
            return source, source.name, lambda: None
        if not source.is_dir():
            raise ValueError(f"Unsupported path type: {source}")

        temp_dir = Path(tempfile.mkdtemp(prefix="chute-zip-"))
        archive = temp_dir / f"{source.name or 'directory'}.zip"
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as zf:
            for child in sorted(source.rglob("*")):
                if child.is_file():
                    zf.write(child, Path(source.name) / child.relative_to(source))
        return archive, archive.name, lambda: shutil.rmtree(temp_dir, ignore_errors=True)

    def get(self, item_id: str) -> tuple[QueueItem, Path] | None:
        item = next((candidate for candidate in self.list() if candidate.id == item_id), None)
        if item is None:
            item = self._find_history_item(item_id)
        if item is None:
            return None
        path = self._stored_path(item.stored_name)
        return (item, path) if path.is_file() else None

    def remove(self, item_id: str) -> bool:
        with _LOCK:
            rows = self._read_queue()
            kept: list[dict] = []
            removed_item: QueueItem | None = None
            for row in rows:
                if row.get("id") == item_id:
                    removed_item = QueueItem(**row)
                else:
                    kept.append(row)
            if removed_item is None:
                return False
            self._write_queue(kept)
            self._append_history("remove", removed_item)
            return True

    def clear(self) -> int:
        with _LOCK:
            rows = self._read_queue()
            items = [QueueItem(**row) for row in rows]
            self._write_queue([])
            for item in items:
                self._append_history("clear", item)
            return len(items)

    def recall(self, item_id: str) -> QueueItem | None:
        with _LOCK:
            active = next((item for item in self.list() if item.id == item_id), None)
            if active is not None:
                return active
            item = self._find_history_item(item_id)
            if item is None:
                return None
            path = self._stored_path(item.stored_name)
            if not path.is_file():
                return None
            self._append_queue(item)
            self._append_history("recall", item)
            return item

    def thumbnail_path(self, item_id: str) -> Path:
        return self.thumbs_dir / f"{item_id}.webp"

    def get_thumbnail(self, item_id: str) -> Path | None:
        path = self.thumbnail_path(item_id)
        return path if path.is_file() else None

    def save_thumbnail(self, item_id: str, stream: BinaryIO, size: int) -> Path:
        if size < 0 or size > 256 * 1024:
            raise ValueError("Thumbnail must be 256 KiB or smaller")
        found = self.get(item_id)
        if found is None or not found[0].mime.startswith("image/"):
            raise ValueError("Thumbnail target is not a known image")
        destination = self.thumbnail_path(item_id)
        fd, partial_name = tempfile.mkstemp(prefix=f".{item_id}-", suffix=".part", dir=self.thumbs_dir)
        partial = Path(partial_name)
        remaining = size
        try:
            with os.fdopen(fd, "wb") as handle:
                while remaining:
                    chunk = stream.read(min(64 * 1024, remaining))
                    if not chunk:
                        raise ValueError("Thumbnail upload ended before the declared size")
                    handle.write(chunk)
                    remaining -= len(chunk)
                handle.flush()
                os.fsync(handle.fileno())
            os.replace(partial, destination)
            return destination
        except Exception:
            partial.unlink(missing_ok=True)
            raise
