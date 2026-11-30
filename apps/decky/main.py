"""FG-Scaler Assistant for Decky Loader: the Python side.

This file is a thin adapter and nothing else. The work is done by the project's Rust backend,
``bin/fgsa-backend``, which Decky's Python runs as a subprocess and talks to in JSON-RPC 2.0, one
JSON object per line on its stdin and stdout (see ``crates/fgsa-backend/src/rpc.rs``):

* the panel calls ``rpc(method, params)``; the request is written to the backend and the matching
  answer (by request id; calls may overlap) comes back as ``{"ok": true, "result": ...}`` or
  ``{"ok": false, "error": <the backend's RpcError, unchanged>}``;
* the backend's ``event`` notifications (task progress, game changes, the runtime poll) are
  forwarded to the panel with ``decky.emit("fgsa_event", event)``;
* a backend that has crashed is started again by the next call (after a short backoff) and the
  calls that were waiting fail with the typed error ``backend_unavailable``.

Standard library only. Decky's bundled Python is older than 3.12: no newer syntax.
"""

from __future__ import annotations

import asyncio
import json
import os
import pwd
import re
import shutil
import stat
import sys
import time
from typing import Any, Awaitable, Callable, Dict, List, Optional, Tuple

import decky

PLUGIN_EVENT = "fgsa_event"
BACKEND_FILE = "fgsa-backend"
SEVEN_ZIP_FILE = "7zzs"

#: A line longer than this is a protocol failure (the biggest answer is the game list).
STREAM_LIMIT = 256 * 1024 * 1024
#: Waits before the 1st, 2nd, 3rd ... restart after crashes that follow each other quickly.
RESTART_DELAYS = (0.0, 1.0, 2.0, 5.0)
#: A backend that ran this long before it exited is not counted as "crashing in a loop".
STABLE_SECONDS = 30.0
#: After stdin is closed the backend gets this long to finish, then SIGTERM, then SIGKILL.
STOP_GRACE = 5.0
TERMINATE_GRACE = 3.0

_STDERR_LEVEL = re.compile(r"^\[(ERROR|WARN|INFO|DEBUG)\]\s?(.*)$")


# ---- errors ------------------------------------------------------------------------------------

def rpc_error(code: str, params: Optional[Dict[str, Any]] = None, detail: Optional[str] = None) -> Dict[str, Any]:
    """An error object in the shape of the backend's ``RpcError``."""
    error: Dict[str, Any] = {"code": code, "params": params or {}, "message_key": "error." + code}
    if detail:
        error["detail"] = detail
    return error


def failure(code: str, params: Optional[Dict[str, Any]] = None, detail: Optional[str] = None) -> Dict[str, Any]:
    return {"ok": False, "error": rpc_error(code, params, detail)}


def reply_from_message(message: Dict[str, Any]) -> Dict[str, Any]:
    """The panel's answer for a JSON-RPC response of the backend."""
    error = message.get("error")
    if error is None:
        return {"ok": True, "result": message.get("result")}
    if isinstance(error, dict):
        data = error.get("data")
        if (
            isinstance(data, dict)
            and isinstance(data.get("code"), str)
            and isinstance(data.get("message_key"), str)
            and isinstance(data.get("params"), dict)
        ):
            return {"ok": False, "error": data}  # the backend's RpcError, unchanged
        # A protocol error (-32700 / -32600): data is a text.
        text = data if isinstance(data, str) else error.get("message")
        return failure("internal", detail=str(text) if text else None)
    return failure("internal", detail=str(error))


# ---- how the backend is started ----------------------------------------------------------------

def plugin_dir() -> str:
    return getattr(decky, "DECKY_PLUGIN_DIR", None) or os.path.dirname(os.path.abspath(__file__))


def user_home() -> str:
    """The deck user's home. Decky may run this process as root, where ``HOME`` would be /root."""
    for name in ("DECKY_USER_HOME", "HOME"):
        value = getattr(decky, name, None)
        if value:
            return str(value)
    return os.path.expanduser("~")


def user_ids(name: Optional[str], home: str) -> "tuple[int, int]":
    """The deck user's uid and gid: from the account, else from the owner of its home folder."""
    if name:
        try:
            entry = pwd.getpwnam(name)
            return entry.pw_uid, entry.pw_gid
        except KeyError:
            pass
    try:
        info = os.stat(home)
        return info.st_uid, info.st_gid
    except OSError:
        return os.getuid(), os.getgid()


def ensure_executable(source: str, fallback_dir: str) -> str:
    """The path to run ``source`` from, with the execute bit set.

    Decky unpacks plugin zips without execute bits. Setting the bit in place is tried first; when
    that is not allowed (a read-only plugin folder, another owner) a copy in ``fallback_dir`` is
    used (refreshed when the size or modification time of the original changes).
    """
    if not os.path.isfile(source):
        raise FileNotFoundError(source)
    mode = os.stat(source).st_mode
    exec_bits = stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH
    try:
        if mode & exec_bits != exec_bits:
            os.chmod(source, mode | exec_bits)
        if os.access(source, os.X_OK):
            return source
    except OSError:
        pass
    os.makedirs(fallback_dir, exist_ok=True)
    target = os.path.join(fallback_dir, os.path.basename(source))
    original = os.stat(source)
    try:
        copied = os.stat(target)
        fresh = copied.st_size == original.st_size and int(copied.st_mtime) >= int(original.st_mtime)
    except OSError:
        fresh = False
    if not fresh:
        shutil.copyfile(source, target)
    os.chmod(target, os.stat(target).st_mode | exec_bits)
    return target


def child_environment(
    home: str,
    uid: int,
    user_name: Optional[str],
    seven_zip: Optional[str],
    inherited: Optional[Dict[str, str]] = None,
) -> Dict[str, str]:
    """A clean environment for the backend: the deck user's folders, nothing from Decky's Python.

    ``LD_LIBRARY_PATH``, ``LD_PRELOAD``, ``PYTHONHOME`` and the like are never passed on (Decky
    runs a frozen Python whose library path would break a normal binary).
    """
    source = os.environ if inherited is None else inherited
    runtime_dir = "/run/user/%d" % uid
    env = {
        "HOME": home,
        "XDG_CONFIG_HOME": os.path.join(home, ".config"),
        "XDG_DATA_HOME": os.path.join(home, ".local", "share"),
        "XDG_RUNTIME_DIR": runtime_dir,
        "DBUS_SESSION_BUS_ADDRESS": "unix:path=%s/bus" % runtime_dir,
        "PATH": "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
        "LANG": source.get("LANG") or "C.UTF-8",
    }
    if user_name:
        env["USER"] = user_name
        env["LOGNAME"] = user_name
    if seven_zip:
        env["FGSA_7Z"] = seven_zip
    if source.get("FGSA_LOG") in ("error", "warn", "info", "debug"):
        env["FGSA_LOG"] = source["FGSA_LOG"]
    return env


def drop_privileges(euid: int, uid: int, gid: int, user_name: Optional[str]) -> Dict[str, Any]:
    """``subprocess`` arguments that run the child as the deck user when this process is root.

    Files the backend writes in the user's home are then owned by the user, not by root.
    """
    if euid != 0 or uid == 0:
        return {}
    groups: List[int] = [gid]
    if user_name:
        try:
            groups = list(os.getgrouplist(user_name, gid))
        except (OSError, KeyError):
            pass
    return {"user": uid, "group": gid, "extra_groups": groups}


class LaunchSpec:
    """Everything needed to start the backend, worked out once."""

    def __init__(self, argv: List[str], env: Dict[str, str], cwd: Optional[str], extra: Dict[str, Any]) -> None:
        self.argv = argv
        self.env = env
        self.cwd = cwd
        self.extra = extra


def make_launch_spec(extra_args: Optional[List[str]] = None) -> LaunchSpec:
    base = plugin_dir()
    runtime = getattr(decky, "DECKY_PLUGIN_RUNTIME_DIR", None) or os.path.join(base, "run")
    home = user_home()
    name = getattr(decky, "DECKY_USER", None)
    uid, gid = user_ids(name, home)
    binary = ensure_executable(os.path.join(base, "bin", BACKEND_FILE), os.path.join(runtime, "bin"))
    seven_zip: Optional[str] = None
    seven_zip_source = os.path.join(base, "bin", SEVEN_ZIP_FILE)
    if os.path.isfile(seven_zip_source):
        try:
            seven_zip = ensure_executable(seven_zip_source, os.path.join(runtime, "bin"))
        except OSError as error:
            decky.logger.warning("7-Zip is not usable: %s", error)
    env = child_environment(home, uid, name, seven_zip)
    extra = drop_privileges(os.geteuid(), uid, gid, name)
    return LaunchSpec([binary] + list(extra_args or []), env, home if os.path.isdir(home) else None, extra)


# ---- the backend subprocess --------------------------------------------------------------------

EmitFn = Callable[[str, Any], Awaitable[Any]]


class Backend:
    """The running ``fgsa-backend``: request / answer matching, events, restart and shutdown."""

    def __init__(
        self,
        make_spec: Callable[[], LaunchSpec],
        emit: EmitFn,
        restart_delays: "tuple[float, ...]" = RESTART_DELAYS,
        stop_grace: float = STOP_GRACE,
        terminate_grace: float = TERMINATE_GRACE,
        stable_seconds: float = STABLE_SECONDS,
    ) -> None:
        self._make_spec = make_spec
        self._emit = emit
        self._delays = restart_delays
        self._stop_grace = stop_grace
        self._terminate_grace = terminate_grace
        self._stable = stable_seconds
        self._proc: Optional["asyncio.subprocess.Process"] = None
        self._tasks: List["asyncio.Task[None]"] = []
        # request id -> (the process it was written to, its answer)
        self._pending: Dict[int, Tuple["asyncio.subprocess.Process", "asyncio.Future[Dict[str, Any]]"]] = {}
        self._next_id = 0
        self._start_lock = asyncio.Lock()
        self._stopping = False
        self._failures = 0
        self._started_at = 0.0
        self._exited_at = 0.0
        self._stdout_done = False

    # -- state --

    @property
    def running(self) -> bool:
        return self._proc is not None and self._proc.returncode is None and not self._stdout_done

    @property
    def pid(self) -> Optional[int]:
        return self._proc.pid if self.running and self._proc is not None else None

    # -- starting --

    def _restart_delay(self) -> float:
        if self._failures == 0:
            return 0.0
        wanted = self._delays[min(self._failures, len(self._delays)) - 1]
        return max(0.0, wanted - (time.monotonic() - self._exited_at))

    async def start(self) -> None:
        """Starts the backend unless it runs. Raises ``BackendUnavailable``."""
        async with self._start_lock:
            if self.running:
                return
            if self._stopping:
                raise BackendUnavailable("the plugin is unloading")
            delay = self._restart_delay()
            if delay > 0:
                await asyncio.sleep(delay)
                if self._stopping:
                    raise BackendUnavailable("the plugin is unloading")
            await self._spawn()

    async def _spawn(self) -> None:
        try:
            spec = self._make_spec()
            proc = await asyncio.create_subprocess_exec(
                *spec.argv,
                stdin=asyncio.subprocess.PIPE,
                stdout=asyncio.subprocess.PIPE,
                stderr=asyncio.subprocess.PIPE,
                env=spec.env,
                cwd=spec.cwd,
                limit=STREAM_LIMIT,
                start_new_session=True,
                **spec.extra,
            )
        except (OSError, ValueError) as error:
            self._failures += 1
            self._exited_at = time.monotonic()
            raise BackendUnavailable("cannot start %s: %s" % (BACKEND_FILE, error))
        self._proc = proc
        self._stdout_done = False
        self._started_at = time.monotonic()
        self._tasks = [
            asyncio.ensure_future(self._read_stdout(proc)),
            asyncio.ensure_future(self._read_stderr(proc)),
        ]
        decky.logger.info("backend started (pid %s)", proc.pid)

    # -- reading --

    async def _read_stdout(self, proc: "asyncio.subprocess.Process") -> None:
        assert proc.stdout is not None
        reason = "the backend exited"
        try:
            while True:
                line = await proc.stdout.readline()
                if not line:
                    break
                await self._dispatch(line)
        except asyncio.CancelledError:
            raise
        except ValueError as error:  # a line over the limit: the stream cannot be trusted any more
            reason = "the backend sent a line that is too long (%s)" % error
            self._kill(proc)
        except Exception as error:  # noqa: BLE001 - never let the reader die silently
            reason = "reading the backend failed (%s)" % error
            decky.logger.exception("backend reader")
            self._kill(proc)
        await self._exited(proc, reason)

    async def _read_stderr(self, proc: "asyncio.subprocess.Process") -> None:
        assert proc.stderr is not None
        try:
            while True:
                line = await proc.stderr.readline()
                if not line:
                    return
                self._log_line(line.decode("utf-8", "replace").rstrip())
        except asyncio.CancelledError:
            raise
        except Exception:  # noqa: BLE001
            return

    @staticmethod
    def _log_line(text: str) -> None:
        if not text:
            return
        match = _STDERR_LEVEL.match(text)
        level, body = (match.group(1), match.group(2)) if match else ("INFO", text)
        log = {
            "ERROR": decky.logger.error,
            "WARN": decky.logger.warning,
            "INFO": decky.logger.info,
            "DEBUG": decky.logger.debug,
        }[level]
        log("backend: %s", body)

    async def _dispatch(self, line: bytes) -> None:
        try:
            message = json.loads(line)
        except ValueError:
            decky.logger.warning("backend: a line that is not JSON was ignored")
            return
        if not isinstance(message, dict):
            return
        if message.get("method") == "event" and "id" not in message:
            try:
                await self._emit(PLUGIN_EVENT, message.get("params"))
            except Exception:  # noqa: BLE001
                decky.logger.exception("forwarding an event")
            return
        request_id = message.get("id")
        entry = self._pending.pop(request_id, None) if isinstance(request_id, int) else None
        if entry is not None and not entry[1].done():
            entry[1].set_result(reply_from_message(message))

    async def _exited(self, proc: "asyncio.subprocess.Process", reason: str) -> None:
        try:
            await asyncio.wait_for(proc.wait(), 2.0)
        except asyncio.TimeoutError:
            self._kill(proc)
            await proc.wait()
        # The calls waiting for this process fail, even when a newer process has been started since.
        self._fail_pending("%s (status %s)" % (reason, proc.returncode), proc)
        if proc is not self._proc:
            return
        self._stdout_done = True
        now = time.monotonic()
        if not self._stopping:
            if now - self._started_at >= self._stable:
                self._failures = 0
            self._failures += 1
            self._exited_at = now
            decky.logger.warning("backend exited with status %s", proc.returncode)

    @staticmethod
    def _kill(proc: "asyncio.subprocess.Process") -> None:
        try:
            proc.kill()
        except ProcessLookupError:
            pass

    def _fail_pending(self, detail: str, proc: Optional["asyncio.subprocess.Process"] = None) -> None:
        """Answers the waiting calls (of one process, or all) with ``backend_unavailable``."""
        for request_id in [key for key, (owner, _) in self._pending.items() if proc is None or owner is proc]:
            _, future = self._pending.pop(request_id)
            if not future.done():
                future.set_result(failure("backend_unavailable", detail=detail))

    # -- calling --

    async def call(self, method: str, params: Any) -> Dict[str, Any]:
        """Sends one request and waits for its answer."""
        try:
            await self.start()
        except BackendUnavailable as error:
            return failure("backend_unavailable", detail=str(error))
        proc = self._proc
        if proc is None or proc.stdin is None:
            return failure("backend_unavailable", detail="the backend is not running")
        self._next_id += 1
        request_id = self._next_id
        future: "asyncio.Future[Dict[str, Any]]" = asyncio.get_running_loop().create_future()
        self._pending[request_id] = (proc, future)
        line = json.dumps(
            {"jsonrpc": "2.0", "id": request_id, "method": method, "params": params},
            ensure_ascii=False,
            separators=(",", ":"),
        )
        try:
            proc.stdin.write(line.encode("utf-8") + b"\n")
            await proc.stdin.drain()
        except (BrokenPipeError, ConnectionResetError, OSError) as error:
            self._pending.pop(request_id, None)
            return failure("backend_unavailable", detail="cannot write to the backend: %s" % error)
        try:
            return await future
        except asyncio.CancelledError:
            self._pending.pop(request_id, None)
            raise

    # -- stopping --

    async def stop(self) -> None:
        """Closes stdin, waits for the backend to finish, then terminates it."""
        self._stopping = True
        proc = self._proc
        if proc is not None and proc.returncode is None:
            try:
                if proc.stdin is not None:
                    proc.stdin.close()
            except (OSError, RuntimeError):
                pass
            try:
                await asyncio.wait_for(proc.wait(), self._stop_grace)
            except asyncio.TimeoutError:
                decky.logger.warning("backend did not finish: terminating it")
                try:
                    proc.terminate()
                except ProcessLookupError:
                    pass
                try:
                    await asyncio.wait_for(proc.wait(), self._terminate_grace)
                except asyncio.TimeoutError:
                    self._kill(proc)
                    await proc.wait()
        for task in self._tasks:
            try:
                await asyncio.wait_for(task, 3.0)
            except (asyncio.TimeoutError, asyncio.CancelledError):
                task.cancel()
            except Exception:  # noqa: BLE001
                pass
        self._tasks = []
        self._fail_pending("the plugin is unloading")
        self._stdout_done = True


class BackendUnavailable(Exception):
    """The backend cannot be started."""


# ---- one-shot: the backend's version -----------------------------------------------------------

async def read_version(make_spec: Callable[[], LaunchSpec]) -> Optional[str]:
    """``fgsa-backend --version``: the version number, or ``None`` when it cannot be run."""
    try:
        spec = make_spec()
        proc = await asyncio.create_subprocess_exec(
            spec.argv[0],
            "--version",
            stdin=asyncio.subprocess.DEVNULL,
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.DEVNULL,
            env=spec.env,
            cwd=spec.cwd,
            **spec.extra,
        )
        out, _ = await asyncio.wait_for(proc.communicate(), 10.0)
    except (OSError, ValueError, asyncio.TimeoutError):
        return None
    text = out.decode("utf-8", "replace").strip()
    if proc.returncode != 0 or not text:
        return None
    return text.split()[-1]


def read_warning_file(path: Any, home: str) -> Optional[str]:
    """The contents of ``path`` when it is a ``WARNING.txt`` of at most 64 KiB under ``home``."""
    if not isinstance(path, str) or os.path.basename(path) != "WARNING.txt":
        return None
    try:
        real = os.path.realpath(path)
        root = os.path.realpath(home)
        if os.path.commonpath([real, root]) != root or not os.path.isfile(real):
            return None
        if os.path.getsize(real) > 64 * 1024:
            return None
        with open(real, "rb") as handle:
            return handle.read().decode("utf-8", "replace")
    except (OSError, ValueError):
        return None


# ---- the Decky plugin class --------------------------------------------------------------------

class Plugin:
    backend: Optional[Backend] = None
    _version: Optional[str] = None

    def _backend(self) -> Backend:
        if self.backend is None:
            self.backend = Backend(make_launch_spec, decky.emit)
        return self.backend

    async def _main(self) -> None:
        decky.logger.info("FG-Scaler Assistant loaded")
        try:
            await self._backend().start()
        except BackendUnavailable as error:
            # The panel still opens; every call answers backend_unavailable until the file is there.
            decky.logger.error("%s", error)

    async def _unload(self) -> None:
        if self.backend is not None:
            await self.backend.stop()
        decky.logger.info("FG-Scaler Assistant unloaded")

    async def _uninstall(self) -> None:
        if self.backend is not None:
            await self.backend.stop()

    async def rpc(self, method: Any, params: Any = None) -> Dict[str, Any]:
        """Calls a backend method; always answers ``{ok, result}`` or ``{ok: false, error}``."""
        if not isinstance(method, str) or not method:
            return failure("invalid_params", {"field": "method"})
        if params is None:
            params = {}
        if not isinstance(params, (dict, list)):
            return failure("invalid_params", {"field": "params"})
        try:
            return await self._backend().call(method, params)
        except asyncio.CancelledError:
            raise
        except Exception as error:  # noqa: BLE001
            decky.logger.exception("rpc %s", method)
            return failure("internal", detail=str(error))

    async def read_warning(self, path: Any) -> Dict[str, Any]:
        """The text of an upstream ``WARNING.txt`` that the backend named in a confirmation.

        The panel cannot read files. Only a file called ``WARNING.txt`` inside the deck user's home,
        at most 64 KiB, is returned: nothing else can be read through this.
        """
        text = read_warning_file(path, user_home())
        if text is None:
            return failure("not_found", {"kind": "file", "id": "WARNING.txt"})
        return {"ok": True, "text": text}

    async def backend_info(self) -> Dict[str, Any]:
        """The backend's version (``--version``), for the settings page."""
        backend = self._backend()
        if self._version is None:
            self._version = await read_version(make_launch_spec)
        if self._version is None:
            return {"ok": False, "error": rpc_error("backend_unavailable", detail="--version failed"), "running": backend.running}
        return {"ok": True, "version": self._version, "running": backend.running}


if __name__ == "__main__":  # pragma: no cover - a convenience when poking at the file by hand
    sys.stderr.write("main.py is loaded by Decky Loader, not run directly.\n")
