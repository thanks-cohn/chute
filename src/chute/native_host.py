from __future__ import annotations

import json
import os
import re
import shutil
import struct
import subprocess
import sys
import time
import tempfile
import urllib.error
import urllib.request
from pathlib import Path

from .server import DEFAULT_HOST, DEFAULT_PORT

HOST_NAME = "com.thankscohn.chute"
STORE_EXTENSION_ID = "hpcpnigfadojjmnbflfhkfkallfafajb"
_NATIVE_KEY = rf"Software\Google\Chrome\NativeMessagingHosts\{HOST_NAME}"
_RUN_KEY = r"Software\Microsoft\Windows\CurrentVersion\Run"
_UNINSTALL_KEY = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Chute"
_EXTENSION_ID_RE = re.compile(r"^[a-p]{32}$")


def install_dir() -> Path:
    local = os.environ.get("LOCALAPPDATA")
    base = Path(local) if local else (Path.home() / "AppData" / "Local")
    return base / "Programs" / "Chute"


def companion_exe() -> Path:
    return install_dir() / "Chute.exe"


def native_host_exe() -> Path:
    return install_dir() / "Chute-NativeHost.exe"


def native_manifest_path() -> Path:
    return install_dir() / f"{HOST_NAME}.json"


def extra_origins_path() -> Path:
    return install_dir() / "native-origins.txt"


def data_dir() -> Path:
    return (Path.home() / "Chute").resolve()


def _health_url() -> str:
    return f"http://{DEFAULT_HOST}:{DEFAULT_PORT}/health"


def bridge_alive(timeout: float = 0.35) -> bool:
    try:
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        with opener.open(_health_url(), timeout=timeout) as response:
            if response.status != 200:
                return False
            health = json.loads(response.read(4097))
            return isinstance(health, dict) and health.get("ok") is True and health.get("service") == "chute"
    except (OSError, ValueError):
        return False


def _creation_flags() -> int:
    if os.name != "nt":
        return 0
    return subprocess.CREATE_NEW_PROCESS_GROUP | subprocess.DETACHED_PROCESS | subprocess.CREATE_NO_WINDOW


def launch_bridge() -> bool:
    target = companion_exe()
    if not target.is_file():
        return False
    try:
        subprocess.Popen(
            [str(target), "--background"],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            close_fds=True,
            creationflags=_creation_flags(),
        )
        return True
    except OSError:
        return False


def terminate_stale_bridge() -> bool:
    """Compatibility hook: a slow health probe never authorizes termination.

    There is no automatic kill path. A live/unidentified process might hold a
    pending save; callers must report the uncertainty, not destroy that work.
    """
    return False


_last_bridge_reason = 'UNKNOWN'


def _bridge_result(ok,reason):
    global _last_bridge_reason
    _last_bridge_reason=reason
    return ok


def ensure_bridge(timeout: float = 6.0) -> bool:
    if bridge_alive(): return _bridge_result(True,"READY")
    if os.name != 'nt': return _bridge_result(False,"UNSUPPORTED_PLATFORM")
    from .windows_processes import matching_pids, launch_guard
    target=companion_exe()
    with launch_guard(target) as acquired:
        if not acquired: return _bridge_result(bridge_alive(timeout=0.5),"BUSY")
        if bridge_alive(timeout=0.5): return _bridge_result(True,"READY")
        # Exact image identity, not a name or a pair of failed short probes.
        # Alive/unknown means no restart and no kill, even when /health hangs.
        pids=matching_pids(target)
        if pids is None: return _bridge_result(False,"PROCESS_IDENTITY_UNKNOWN")
        if pids: return _bridge_result(False,"LIVE_UNRESPONSIVE")
        state_path=target.parent/'chutey-recovery-state.json'
        now=time.time()
        try:
            if state_path.stat().st_size>2048:return _bridge_result(False,'RECOVERY_STATE_INVALID')
            state=json.loads(state_path.read_text(encoding='utf-8'))
        except FileNotFoundError:state={}
        except (OSError,ValueError):return _bridge_result(False,"RECOVERY_STATE_UNAVAILABLE")
        if (not isinstance(state,dict) or not isinstance(state.get('attempts',[]),list)
                or not isinstance(state.get('not_before',0),(int,float))):return _bridge_result(False,'RECOVERY_STATE_INVALID')
        attempts=[stamp for stamp in state.get('attempts',[]) if isinstance(stamp,(int,float)) and now-stamp<600]
        if now<state.get('not_before',0): return _bridge_result(False,'BACKOFF')
        if len(attempts)>=3: return _bridge_result(False,"CIRCUIT_OPEN")
        attempts.append(now)
        state={'attempts':attempts,'not_before':now+(120 if len(attempts)>=3 else 2**len(attempts))}
        try:
            # Tiny rate-limit metadata only; never paths, tokens or file data.
            descriptor,pending=tempfile.mkstemp(prefix='.recovery-',dir=target.parent)
            try:
                with os.fdopen(descriptor,'w',encoding='utf-8') as output:json.dump(state,output)
                os.replace(pending,state_path)
            finally:Path(pending).unlink(missing_ok=True)
        except OSError: return _bridge_result(False,"RECOVERY_STATE_UNAVAILABLE") # A full/unwritable disk must not cause a launch storm.
        if not launch_bridge(): return _bridge_result(False,"LAUNCH_FAILED")
        deadline=time.monotonic()+timeout
        while time.monotonic()<deadline:
            if bridge_alive(timeout=0.25): return _bridge_result(True,"RECOVERED")
            time.sleep(0.12)
        return _bridge_result(False,"START_TIMEOUT")


def _chrome_user_data_roots() -> list[Path]:
    local = os.environ.get("LOCALAPPDATA")
    if not local:
        return []
    base = Path(local)
    return [
        base / "Google" / "Chrome" / "User Data",
        base / "Google" / "Chrome Beta" / "User Data",
        base / "Google" / "Chrome Dev" / "User Data",
        base / "Google" / "Chrome SxS" / "User Data",
        base / "Chromium" / "User Data",
    ]


def _is_chute_manifest(value: object) -> bool:
    if not isinstance(value, dict):
        return False
    name = str(value.get("name") or "").strip().lower()
    homepage = str(value.get("homepage_url") or "").strip().lower()
    return name in {"chute", "chutey"} and "github.com/thanks-cohn/chute" in homepage


def _extension_path_is_chute(raw_path: object) -> bool:
    if not raw_path:
        return False
    try:
        path = Path(str(raw_path)).expanduser()
        manifest_path = path / "manifest.json"
        payload = json.loads(manifest_path.read_text(encoding="utf-8"))
        return _is_chute_manifest(payload)
    except (OSError, ValueError, TypeError, json.JSONDecodeError):
        return False


def _discover_chute_extension_ids() -> list[str]:
    """Find installed/unpacked Chute extension IDs in local Chrome profiles.

    GitHub/unpacked extensions do not necessarily share the Chrome Web Store ID.
    Chrome records their generated ID and source path in each profile's
    Preferences file, so the Windows companion can safely authorize only entries
    whose embedded or on-disk manifest identifies this Chute repository.
    """
    found: list[str] = []
    seen_preferences: set[Path] = set()

    for root in _chrome_user_data_roots():
        if not root.is_dir():
            continue
        candidates = list(root.glob("*/Preferences")) + list(root.glob("*/Secure Preferences"))
        root_preferences = root / "Preferences"
        if root_preferences.is_file():
            candidates.append(root_preferences)

        for preferences in candidates:
            try:
                resolved = preferences.resolve()
            except OSError:
                resolved = preferences
            if resolved in seen_preferences:
                continue
            seen_preferences.add(resolved)

            try:
                payload = json.loads(preferences.read_text(encoding="utf-8"))
            except (OSError, ValueError, TypeError, json.JSONDecodeError):
                continue

            settings = payload.get("extensions", {}).get("settings", {})
            if not isinstance(settings, dict):
                continue

            for extension_id, entry in settings.items():
                candidate = str(extension_id or "").strip().lower()
                if not _EXTENSION_ID_RE.fullmatch(candidate) or not isinstance(entry, dict):
                    continue
                if not (_is_chute_manifest(entry.get("manifest")) or _extension_path_is_chute(entry.get("path"))):
                    continue
                if candidate not in found:
                    found.append(candidate)

    return found


def _allowed_extension_ids() -> list[str]:
    ids = [STORE_EXTENSION_ID]

    for candidate in _discover_chute_extension_ids():
        if candidate not in ids:
            ids.append(candidate)

    # The manifest is also an explicit local enrollment record. Regeneration
    # must not drop IDs merely because a test profile is temporarily unavailable.
    try:
        existing = json.loads(native_manifest_path().read_text(encoding="utf-8"))
        if existing.get("name") == HOST_NAME and existing.get("type") == "stdio":
            for origin in existing.get("allowed_origins", []):
                if not isinstance(origin, str): continue
                match = re.fullmatch(r"chrome-extension://([a-p]{32})/", origin)
                if match and match[1] not in ids: ids.append(match[1])
    except (OSError, ValueError, TypeError, AttributeError):
        pass
    path = extra_origins_path()
    if path.is_file():
        try:
            for line in path.read_text(encoding="utf-8").splitlines():
                candidate = line.strip().lower()
                if _EXTENSION_ID_RE.fullmatch(candidate) and candidate not in ids:
                    ids.append(candidate)
        except OSError:
            pass
    return ids


def register_native_host(target: Path | None = None) -> Path:
    if os.name != "nt":
        raise OSError("Native host registration is Windows-only")
    import winreg

    target = (target or native_host_exe()).resolve()
    manifest = native_manifest_path()
    manifest.parent.mkdir(parents=True, exist_ok=True)
    payload = {
        "name": HOST_NAME,
        "description": "Chute local companion wake and uninstall bridge",
        "path": str(target),
        "type": "stdio",
        "allowed_origins": [
            f"chrome-extension://{extension_id}/" for extension_id in _allowed_extension_ids()
        ],
    }
    descriptor, pending = tempfile.mkstemp(prefix='.chute-manifest-',suffix='.json',dir=manifest.parent)
    try:
        with os.fdopen(descriptor,'w',encoding='utf-8') as stream:
            stream.write(json.dumps(payload,indent=2)+'\n'); stream.flush(); os.fsync(stream.fileno())
        os.replace(pending,manifest)
    finally:
        Path(pending).unlink(missing_ok=True)
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, _NATIVE_KEY) as key:
        winreg.SetValueEx(key, "", 0, winreg.REG_SZ, str(manifest.resolve()))
    return manifest


def allow_extension(extension_id: str) -> None:
    extension_id = str(extension_id or "").strip().lower()
    if not _EXTENSION_ID_RE.fullmatch(extension_id):
        raise ValueError("Chrome extension ID must be 32 letters from a through p")
    path = extra_origins_path()
    path.parent.mkdir(parents=True, exist_ok=True)
    existing = set()
    if path.is_file():
        try:
            existing = {line.strip().lower() for line in path.read_text(encoding="utf-8").splitlines()}
        except OSError:
            pass
    existing.add(extension_id)
    path.write_text("\n".join(sorted(existing)) + "\n", encoding="utf-8")
    register_native_host()


def unregister_native_host() -> None:
    if os.name != "nt":
        return
    import winreg

    try:
        winreg.DeleteKey(winreg.HKEY_CURRENT_USER, _NATIVE_KEY)
    except FileNotFoundError:
        pass
    try:
        native_manifest_path().unlink()
    except FileNotFoundError:
        pass


def register_windows_uninstaller(target: Path | None = None, version: str = "2.6.0") -> None:
    if os.name != "nt":
        return
    import winreg

    target = (target or companion_exe()).resolve()
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, _UNINSTALL_KEY) as key:
        winreg.SetValueEx(key, "DisplayName", 0, winreg.REG_SZ, "Chute")
        winreg.SetValueEx(key, "DisplayVersion", 0, winreg.REG_SZ, version)
        winreg.SetValueEx(key, "Publisher", 0, winreg.REG_SZ, "Chute")
        winreg.SetValueEx(key, "InstallLocation", 0, winreg.REG_SZ, str(install_dir().resolve()))
        winreg.SetValueEx(key, "DisplayIcon", 0, winreg.REG_SZ, str(target))
        winreg.SetValueEx(key, "UninstallString", 0, winreg.REG_SZ, f'"{target}" --uninstall')
        winreg.SetValueEx(key, "QuietUninstallString", 0, winreg.REG_SZ, f'"{target}" --uninstall')
        winreg.SetValueEx(key, "NoModify", 0, winreg.REG_DWORD, 1)
        winreg.SetValueEx(key, "NoRepair", 0, winreg.REG_DWORD, 1)


def _delete_registry_key(root, path: str) -> None:
    import winreg

    try:
        winreg.DeleteKey(root, path)
    except FileNotFoundError:
        pass


def unregister_windows_components() -> None:
    if os.name != "nt":
        return
    import winreg

    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, _RUN_KEY, 0, winreg.KEY_SET_VALUE) as key:
            try:
                winreg.DeleteValue(key, "Chute")
            except FileNotFoundError:
                pass
    except FileNotFoundError:
        pass
    unregister_native_host()
    _delete_registry_key(winreg.HKEY_CURRENT_USER, _UNINSTALL_KEY)


def schedule_uninstall(delete_data: bool = False) -> None:
    unregister_windows_components()
    if os.name != "nt":
        return

    install = str(install_dir().resolve())
    data = str(data_dir())
    cleanup = (
        "timeout /t 2 /nobreak >nul"
        " & taskkill /IM Chute.exe /F >nul 2>nul"
        " & taskkill /IM Chute-NativeHost.exe /F >nul 2>nul"
        f' & rmdir /s /q "{install}"'
    )
    if delete_data:
        cleanup += f' & rmdir /s /q "{data}"'
    subprocess.Popen(
        ["cmd.exe", "/d", "/s", "/c", cleanup],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        close_fds=True,
        creationflags=_creation_flags(),
    )


def _set_binary_stdio() -> None:
    if os.name != "nt":
        return
    import msvcrt

    # Windowed PyInstaller intentionally clears sys.std*. Native Messaging
    # still supplies inherited Win32 pipes: wrap duplicates, never allocate a console.
    if sys.stdin is None or sys.stdout is None:
        import ctypes
        from ctypes import wintypes
        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        kernel.GetStdHandle.argtypes = [wintypes.DWORD]
        kernel.GetStdHandle.restype = wintypes.HANDLE
        kernel.GetCurrentProcess.restype = wintypes.HANDLE
        kernel.DuplicateHandle.argtypes = [wintypes.HANDLE, wintypes.HANDLE, wintypes.HANDLE,
                                          ctypes.POINTER(wintypes.HANDLE), wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
        process = kernel.GetCurrentProcess()
        for name, identifier, flags, mode in (("stdin", -10, os.O_RDONLY, "r"), ("stdout", -11, os.O_WRONLY, "w")):
            if getattr(sys, name) is not None: continue
            handle = kernel.GetStdHandle(identifier & 0xffffffff)
            duplicate = wintypes.HANDLE()
            if not kernel.DuplicateHandle(process, handle, process, ctypes.byref(duplicate), 0, False, 2):
                raise OSError("Native Messaging pipe unavailable")
            fd = msvcrt.open_osfhandle(duplicate.value, flags | os.O_BINARY)
            setattr(sys, name, os.fdopen(fd, mode, encoding="utf-8"))
    msvcrt.setmode(sys.stdin.fileno(), os.O_BINARY)
    msvcrt.setmode(sys.stdout.fileno(), os.O_BINARY)


def _read_message() -> dict | None:
    raw_length = sys.stdin.buffer.read(4)
    if not raw_length:
        return None
    if len(raw_length) != 4:
        raise EOFError("Incomplete native message header")
    length = struct.unpack("=I", raw_length)[0]
    if length > 64 * 1024 * 1024:
        raise ValueError("Native message too large")
    payload = sys.stdin.buffer.read(length)
    if len(payload) != length:
        raise EOFError("Incomplete native message body")
    value = json.loads(payload.decode("utf-8"))
    return value if isinstance(value, dict) else {}


def _write_message(payload: dict) -> None:
    data = json.dumps(payload, separators=(",", ":")).encode("utf-8")
    sys.stdout.buffer.write(struct.pack("=I", len(data)))
    sys.stdout.buffer.write(data)
    sys.stdout.buffer.flush()


def native_main() -> int:
    _set_binary_stdio()
    while True:
        message = _read_message()
        if message is None:
            return 0
        action = str(message.get("action") or "")
        if action == "get_native_capabilities":
            origin = sys.argv[1].rstrip("/") if len(sys.argv) > 1 else ""
            if not origin.startswith("chrome-extension://") or origin.removeprefix("chrome-extension://") not in _allowed_extension_ids():
                _write_message({"ok":False,"error":"Unenrolled native caller"})
            else:
                _write_message({"ok":True,"explorer_protocol":"1.1","persistent_consent":True,"safe_recovery":1})
            continue
        if action in {"explorer_select_folder", "explorer_select_write_folder", "explorer_resume"}:
            try:
                # Chrome supplies the caller origin as argv[1]; ignore message-supplied origins/paths.
                origin = sys.argv[1].rstrip("/") if len(sys.argv) > 1 else ""
                if not origin.startswith("chrome-extension://") or origin.removeprefix("chrome-extension://") not in _allowed_extension_ids():
                    raise ValueError("Unenrolled native caller")
                if not ensure_bridge(): raise OSError("Companion unavailable")
                from .explorer.native import control_path
                config = json.loads(control_path().read_text(encoding="utf-8"))
                request = urllib.request.Request(
                    f"http://{DEFAULT_HOST}:{DEFAULT_PORT}/api/explorer/native/session",
                    json.dumps({"origin": origin, "select": action != "explorer_resume", "writable":action == "explorer_select_write_folder"}).encode(),
                    {"Content-Type": "application/json", "Authorization": "Bearer " + config["token"]})
                opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
                with opener.open(request, timeout=120) as response:
                    _write_message(json.load(response))
            except urllib.error.HTTPError as exc:
                try:
                    receipt=json.load(exc)
                    _write_message({"ok":False,"error":receipt.get("error","Folder access unavailable."),"code":receipt.get("code","UNAVAILABLE")})
                except (ValueError, OSError):
                    _write_message({"ok":False,"error":"Folder access unavailable."})
            except ValueError:
                _write_message({"ok": False, "code": "UNAUTHORIZED", "error": "This Chutey installation is not enrolled."})
            except Exception:
                _write_message({"ok": False, "code": "BRIDGE_UNAVAILABLE", "error": "The local companion could not reconnect. Retry in Folder Access settings."})
            continue
        if action == "ensure_bridge":
            ok = ensure_bridge()
            _write_message({"ok": ok, "bridge": "ready" if ok else "unavailable", "code":_last_bridge_reason})
            continue
        if action == "ping":
            _write_message({"ok": True, "bridge": bridge_alive()})
            continue
        if action == "uninstall":
            delete_data = bool(message.get("delete_data"))
            _write_message({"ok": True, "delete_data": delete_data})
            schedule_uninstall(delete_data=delete_data)
            return 0
        _write_message({"ok": False, "error": "Unsupported Chute native action"})


def _same_file_contents(source: Path, target: Path) -> bool:
    try:
        if source.stat().st_size != target.stat().st_size:
            return False
        import hashlib
        with source.open('rb') as left, target.open('rb') as right:
            return hashlib.file_digest(left,'sha256').digest() == hashlib.file_digest(right,'sha256').digest()
    except OSError:
        return False


def install_bundled_native_host(bundle_root: Path) -> Path:
    source = bundle_root / "Chute-NativeHost.exe"
    target = native_host_exe()
    if not source.is_file():
        raise FileNotFoundError(f"Bundled native host missing: {source}")
    target.parent.mkdir(parents=True, exist_ok=True)

    # Do a real byte comparison, not a size-only check. Two different helper
    # builds can have the same length, and leaving the old helper installed can
    # strand a browser on an obsolete recovery protocol after an update.
    if not target.is_file() or not _same_file_contents(source, target):
        import tempfile
        fd, name = tempfile.mkstemp(prefix='.chute-native-',suffix='.exe',dir=target.parent)
        os.close(fd)
        staged=Path(name)
        try:
            shutil.copy2(source,staged)
            if not _same_file_contents(source,staged):
                raise OSError('Native companion verification failed; existing host preserved.')
            os.replace(staged,target)
        finally:
            staged.unlink(missing_ok=True)
    if not _same_file_contents(source,target):
        raise OSError('Installed native host does not match this companion. Close Chrome and retry the paired installer.')

    register_native_host(target)
    return target
