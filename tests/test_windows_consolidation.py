"""Regressions shared by the Windows worker's source and Windows CI."""
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from chute.native_host import bridge_alive
from chute.store import Store
from chute.windows_app import _copy_installed_exe


class ConsolidationTests(unittest.TestCase):
    def test_health_requires_chute_payload(self):
        with patch("chute.native_host.urllib.request.build_opener") as build:
            response = build.return_value.open.return_value.__enter__.return_value
            response.status = 200
            response.read.return_value = b"<html>another local service</html>"
            self.assertFalse(bridge_alive())
            response.read.return_value = b'{"ok":true,"service":"chute"}'
            self.assertTrue(bridge_alive())

    def test_corrupt_queue_is_preserved(self):
        with tempfile.TemporaryDirectory() as directory:
            store = Store(Path(directory))
            store.queue_path.write_bytes(b'{"broken":')
            with self.assertRaises(OSError):
                store.clear()
            self.assertEqual(store.queue_path.read_bytes(), b'{"broken":')

    def test_interrupted_setup_copy_keeps_installed_worker(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "setup.exe"
            target = Path(directory) / "installed.exe"
            source.write_bytes(b"new worker")
            target.write_bytes(b"installed worker")

            def fail_copy(_source, staged):
                staged.write_bytes(b"partial")
                raise OSError("injected disk failure")

            with patch("chute.windows_app.shutil.copy2", side_effect=fail_copy):
                with self.assertRaises(OSError):
                    _copy_installed_exe(source, target)
            self.assertEqual(target.read_bytes(), b"installed worker")
            self.assertFalse(list(target.parent.glob(".chute-setup-*.tmp")))
            _copy_installed_exe(source, target)
            self.assertEqual(target.read_bytes(), b"new worker")
