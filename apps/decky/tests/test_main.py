"""Tests of main.py, the Python adapter. Run: python3 -m unittest discover -s apps/decky/tests -p "test_*.py"

``decky`` (Decky Loader's module) is replaced by a fake, and ``bin/fgsa-backend`` by
``fake_backend.py``, which speaks the same JSON-RPC line protocol.
"""

import asyncio
import importlib.util
import logging
import os
import pwd
import shutil
import signal
import stat
import sys
import tempfile
import time
import types
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
MAIN_PATH = os.path.join(os.path.dirname(HERE), "main.py")


class FakeDecky(types.ModuleType):
    """The names of Decky's module that main.py uses."""

    def __init__(self):
        super().__init__("decky")
        self.emitted = []
        self.records = []
        self.logger = logging.getLogger("fgsa-decky-test")
        self.logger.setLevel(logging.DEBUG)
        self.logger.propagate = False
        handler = logging.Handler()
        handler.emit = self.records.append  # type: ignore[assignment]
        self.logger.addHandler(handler)

    async def emit(self, event, *args):
        self.emitted.append((event, args))

    def configure(self, root):
        self.DECKY_USER = pwd.getpwuid(os.getuid()).pw_name
        self.DECKY_USER_HOME = os.path.join(root, "home")
        self.HOME = "/root"
        self.DECKY_PLUGIN_DIR = os.path.join(root, "plugin")
        self.DECKY_PLUGIN_RUNTIME_DIR = os.path.join(root, "runtime")
        self.emitted.clear()
        self.records.clear()


fake_decky = FakeDecky()
sys.modules["decky"] = fake_decky
_spec = importlib.util.spec_from_file_location("fgsa_decky_main", MAIN_PATH)
assert _spec is not None and _spec.loader is not None
main = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(main)


def install_fake_backend(plugin_dir, executable=False):
    bin_dir = os.path.join(plugin_dir, "bin")
    os.makedirs(bin_dir, exist_ok=True)
    target = os.path.join(bin_dir, "fgsa-backend")
    shutil.copyfile(os.path.join(HERE, "fake_backend.py"), target)
    os.chmod(target, 0o755 if executable else 0o644)
    seven_zip = os.path.join(bin_dir, "7zzs")
    with open(seven_zip, "w") as handle:
        handle.write("#!/bin/sh\nexit 0\n")
    os.chmod(seven_zip, 0o644)
    return target


class AdapterTestCase(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        self.root = tempfile.mkdtemp(prefix="fgsa-decky-test-")
        self.addCleanup(shutil.rmtree, self.root, True)
        os.makedirs(os.path.join(self.root, "home"))
        fake_decky.configure(self.root)
        self.home = fake_decky.DECKY_USER_HOME
        self.binary = install_fake_backend(fake_decky.DECKY_PLUGIN_DIR)
        self.plugin = main.Plugin()
        self.backend = main.Backend(main.make_launch_spec, fake_decky.emit, restart_delays=(0.0, 0.3, 0.6), stop_grace=3.0, terminate_grace=2.0)
        self.plugin.backend = self.backend

    async def asyncTearDown(self):
        await self.backend.stop()

    def starts(self):
        with open(os.path.join(self.home, "starts.log")) as handle:
            return [line.strip() for line in handle if line.strip()]


class RequestResponseTests(AdapterTestCase):
    async def test_a_call_returns_the_result(self):
        reply = await self.plugin.rpc("echo", {"a": 1, "text": "測試"})
        self.assertEqual(reply, {"ok": True, "result": {"a": 1, "text": "測試"}})

    async def test_missing_params_are_an_empty_object(self):
        reply = await self.plugin.rpc("echo")
        self.assertEqual(reply, {"ok": True, "result": {}})

    async def test_overlapping_calls_are_matched_by_id(self):
        finished = []

        async def call(label, seconds):
            reply = await self.plugin.rpc("sleep", {"seconds": seconds, "value": label})
            finished.append(label)
            return reply

        slow, fast, middle = await asyncio.gather(call("slow", 0.6), call("fast", 0.0), call("middle", 0.3))
        self.assertEqual(slow["result"], "slow")
        self.assertEqual(fast["result"], "fast")
        self.assertEqual(middle["result"], "middle")
        self.assertEqual(finished, ["fast", "middle", "slow"])  # answers arrive out of request order

    async def test_the_backends_error_object_is_returned_unchanged(self):
        reply = await self.plugin.rpc("fail", {})
        self.assertEqual(
            reply,
            {
                "ok": False,
                "error": {"code": "not_found", "params": {"kind": "game", "id": "steam:1"}, "message_key": "error.not_found", "detail": "fake"},
            },
        )

    async def test_unknown_method_error_comes_from_the_backend(self):
        reply = await self.plugin.rpc("nothing.here", {})
        self.assertFalse(reply["ok"])
        self.assertEqual(reply["error"]["code"], "method_not_found")
        self.assertEqual(reply["error"]["params"], {"method": "nothing.here"})

    async def test_a_protocol_error_becomes_an_internal_error(self):
        reply = await self.plugin.rpc("proto", {})
        self.assertFalse(reply["ok"])
        self.assertEqual(reply["error"]["code"], "internal")
        self.assertEqual(reply["error"]["message_key"], "error.internal")
        self.assertIn("jsonrpc", reply["error"]["detail"])

    async def test_bad_arguments_are_refused_without_calling_the_backend(self):
        self.assertEqual((await self.plugin.rpc("", {}))["error"]["code"], "invalid_params")
        self.assertEqual((await self.plugin.rpc(5, {}))["error"]["code"], "invalid_params")
        self.assertEqual((await self.plugin.rpc("echo", "text"))["error"]["params"], {"field": "params"})
        self.assertFalse(self.backend.running)


class EventTests(AdapterTestCase):
    async def test_events_are_forwarded_in_order(self):
        events = [
            {"type": "progress", "task_id": "t1", "stage": "download", "done": 5, "total": 10, "text_key": "progress.x"},
            {"type": "games_rescanned"},
            {"type": "task_finished", "task_id": "t1", "ok": True},
        ]
        reply = await self.plugin.rpc("emit", {"events": events})
        self.assertEqual(reply["result"], "emitted")
        self.assertEqual(fake_decky.emitted, [("fgsa_event", (event,)) for event in events])

    async def test_stderr_lines_go_to_the_decky_logger(self):
        await self.plugin.rpc("echo", {})
        for _ in range(50):
            if any("backend: fake: started" in record.getMessage() for record in fake_decky.records):
                break
            await asyncio.sleep(0.05)
        matching = [record for record in fake_decky.records if "backend: fake: started" in record.getMessage()]
        self.assertTrue(matching)
        self.assertEqual(matching[0].levelno, logging.WARNING)


class RestartTests(AdapterTestCase):
    async def test_a_crash_fails_the_call_and_the_next_call_restarts_the_backend(self):
        self.assertTrue((await self.plugin.rpc("echo", {}))["ok"])
        crashed = await self.plugin.rpc("crash", {})
        self.assertFalse(crashed["ok"])
        self.assertEqual(crashed["error"]["code"], "backend_unavailable")
        self.assertEqual(crashed["error"]["message_key"], "error.backend_unavailable")
        self.assertEqual(crashed["error"]["params"], {})
        again = await self.plugin.rpc("echo", {"back": True})
        self.assertEqual(again, {"ok": True, "result": {"back": True}})
        pids = self.starts()
        self.assertEqual(len(pids), 2)
        self.assertNotEqual(pids[0], pids[1])

    async def test_calls_in_flight_fail_with_backend_unavailable(self):
        waiting = asyncio.ensure_future(self.plugin.rpc("sleep", {"seconds": 30, "value": "never"}))
        await asyncio.sleep(0.3)
        crashed = await self.plugin.rpc("crash", {})
        self.assertEqual(crashed["error"]["code"], "backend_unavailable")
        reply = await asyncio.wait_for(waiting, 5)
        self.assertFalse(reply["ok"])
        self.assertEqual(reply["error"]["code"], "backend_unavailable")

    async def test_crashes_in_a_row_are_restarted_after_a_backoff(self):
        self.assertTrue((await self.plugin.rpc("echo", {}))["ok"])
        await self.plugin.rpc("crash", {})
        first = time.monotonic()
        self.assertTrue((await self.plugin.rpc("echo", {}))["ok"])  # first restart: no wait
        self.assertLess(time.monotonic() - first, 0.25)
        await self.plugin.rpc("crash", {})
        second = time.monotonic()
        self.assertTrue((await self.plugin.rpc("echo", {}))["ok"])  # second in a row: waits
        self.assertGreaterEqual(time.monotonic() - second, 0.2)
        self.assertEqual(len(self.starts()), 3)

    async def test_a_missing_backend_answers_backend_unavailable(self):
        os.remove(self.binary)
        reply = await self.plugin.rpc("echo", {})
        self.assertFalse(reply["ok"])
        self.assertEqual(reply["error"]["code"], "backend_unavailable")
        self.assertIn("fgsa-backend", reply["error"]["detail"])

    async def test_main_survives_a_missing_backend(self):
        os.remove(self.binary)
        await self.plugin._main()  # must not raise: the panel still opens
        self.assertTrue(any("fgsa-backend" in record.getMessage() for record in fake_decky.records))


class EnvironmentTests(AdapterTestCase):
    async def test_the_child_gets_the_deck_users_folders_and_a_clean_environment(self):
        dirty = {"LD_LIBRARY_PATH": "/frozen/lib", "LD_PRELOAD": "/frozen/x.so", "PYTHONHOME": "/frozen", "PYTHONPATH": "/frozen/py", "SECRET_TOKEN": "x"}
        with mock.patch.dict(os.environ, dirty):
            reply = await self.plugin.rpc("env", {})
        info = reply["result"]
        env = info["env"]
        self.assertEqual(env["HOME"], self.home)
        self.assertEqual(env["XDG_CONFIG_HOME"], os.path.join(self.home, ".config"))
        self.assertEqual(env["XDG_DATA_HOME"], os.path.join(self.home, ".local", "share"))
        self.assertEqual(env["XDG_RUNTIME_DIR"], "/run/user/%d" % os.getuid())
        self.assertEqual(env["USER"], fake_decky.DECKY_USER)
        self.assertEqual(env["FGSA_7Z"], os.path.join(fake_decky.DECKY_PLUGIN_DIR, "bin", "7zzs"))
        self.assertTrue(os.access(env["FGSA_7Z"], os.X_OK))
        for name in dirty:
            self.assertNotIn(name, env)
        self.assertEqual(os.path.realpath(info["cwd"]), os.path.realpath(self.home))

    async def test_only_known_variables_reach_the_child(self):
        reply = await self.plugin.rpc("env", {})
        allowed = {"HOME", "USER", "LOGNAME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS", "PATH", "LANG", "FGSA_7Z", "FGSA_LOG", "PWD", "SHLVL", "_", "LC_CTYPE"}
        self.assertLessEqual(set(reply["result"]["env"]), allowed)

    async def test_the_log_level_is_passed_on_only_when_valid(self):
        with mock.patch.dict(os.environ, {"FGSA_LOG": "debug"}):
            self.assertEqual(main.make_launch_spec().env["FGSA_LOG"], "debug")
        with mock.patch.dict(os.environ, {"FGSA_LOG": "whatever"}):
            self.assertNotIn("FGSA_LOG", main.make_launch_spec().env)

    def test_child_environment_is_built_only_from_its_arguments(self):
        env = main.child_environment("/home/deck", 1000, "deck", "/p/7zzs", {"LD_PRELOAD": "x", "LANG": "zh_TW.UTF-8"})
        self.assertEqual(
            env,
            {
                "HOME": "/home/deck",
                "XDG_CONFIG_HOME": "/home/deck/.config",
                "XDG_DATA_HOME": "/home/deck/.local/share",
                "XDG_RUNTIME_DIR": "/run/user/1000",
                "DBUS_SESSION_BUS_ADDRESS": "unix:path=/run/user/1000/bus",
                "PATH": "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
                "LANG": "zh_TW.UTF-8",
                "USER": "deck",
                "LOGNAME": "deck",
                "FGSA_7Z": "/p/7zzs",
            },
        )

    def test_the_user_home_comes_from_decky_user_home_not_from_home(self):
        self.assertEqual(main.user_home(), self.home)
        self.assertNotEqual(main.user_home(), fake_decky.HOME)


class UserDropTests(unittest.TestCase):
    def test_root_runs_the_child_as_the_deck_user(self):
        extra = main.drop_privileges(0, 1000, 1001, None)
        self.assertEqual(extra, {"user": 1000, "group": 1001, "extra_groups": [1001]})

    def test_the_deck_users_supplementary_groups_are_kept(self):
        with mock.patch.object(main.os, "getgrouplist", return_value=[1001, 10, 998]) as groups:
            extra = main.drop_privileges(0, 1000, 1001, "deck")
        groups.assert_called_once_with("deck", 1001)
        self.assertEqual(extra["extra_groups"], [1001, 10, 998])

    def test_nothing_changes_when_not_root(self):
        self.assertEqual(main.drop_privileges(1000, 1000, 1000, "deck"), {})

    def test_nothing_changes_when_the_user_is_root(self):
        self.assertEqual(main.drop_privileges(0, 0, 0, "root"), {})

    def test_the_spec_carries_the_drop_when_this_process_is_root(self):
        root = tempfile.mkdtemp(prefix="fgsa-decky-test-")
        self.addCleanup(shutil.rmtree, root, True)
        os.makedirs(os.path.join(root, "home"))
        fake_decky.configure(root)
        install_fake_backend(fake_decky.DECKY_PLUGIN_DIR)
        with mock.patch.object(main.os, "geteuid", return_value=0):
            spec = main.make_launch_spec()
        self.assertEqual(spec.extra["user"], os.getuid())
        self.assertIn("group", spec.extra)
        with mock.patch.object(main.os, "geteuid", return_value=os.getuid()):
            self.assertEqual(main.make_launch_spec().extra, {})


class ExecutableTests(unittest.TestCase):
    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="fgsa-decky-test-")
        self.addCleanup(shutil.rmtree, self.root, True)
        self.source = os.path.join(self.root, "bin", "tool")
        os.makedirs(os.path.dirname(self.source))
        with open(self.source, "w") as handle:
            handle.write("#!/bin/sh\nexit 0\n")
        os.chmod(self.source, 0o644)

    def test_the_execute_bit_is_set_in_place(self):
        path = main.ensure_executable(self.source, os.path.join(self.root, "run"))
        self.assertEqual(path, self.source)
        self.assertTrue(os.stat(path).st_mode & stat.S_IXUSR)
        self.assertTrue(os.access(path, os.X_OK))

    def test_a_copy_is_used_when_the_original_cannot_be_changed(self):
        real = os.chmod

        def refuse(path, mode, *args, **kwargs):
            if os.fspath(path) == self.source:
                raise PermissionError(1, "Operation not permitted")
            return real(path, mode, *args, **kwargs)

        with mock.patch.object(main.os, "chmod", side_effect=refuse):
            path = main.ensure_executable(self.source, os.path.join(self.root, "run"))
        self.assertEqual(path, os.path.join(self.root, "run", "tool"))
        self.assertTrue(os.access(path, os.X_OK))
        with open(path) as copied, open(self.source) as original:
            self.assertEqual(copied.read(), original.read())

    def test_a_missing_file_is_reported(self):
        with self.assertRaises(FileNotFoundError):
            main.ensure_executable(os.path.join(self.root, "nothing"), self.root)



class UnpackedWithoutExecuteBitTests(unittest.IsolatedAsyncioTestCase):
    async def test_the_backend_runs_although_the_zip_had_no_execute_bit(self):
        root = tempfile.mkdtemp(prefix="fgsa-decky-test-")
        self.addCleanup(shutil.rmtree, root, True)
        fake_decky.configure(root)
        os.makedirs(fake_decky.DECKY_USER_HOME)
        binary = install_fake_backend(fake_decky.DECKY_PLUGIN_DIR, executable=False)
        self.assertFalse(os.access(binary, os.X_OK))
        plugin = main.Plugin()
        self.assertEqual(await plugin.backend_info(), {"ok": True, "version": "9.9.9", "running": False})
        self.assertTrue(os.access(binary, os.X_OK))


class ShutdownTests(AdapterTestCase):
    async def test_stop_closes_stdin_and_the_backend_ends_cleanly(self):
        await self.plugin.rpc("echo", {})
        proc = self.backend._proc
        self.assertTrue(self.backend.running)
        await self.plugin._unload()
        self.assertFalse(self.backend.running)
        self.assertEqual(proc.returncode, 0)  # ended by itself on end of input, not killed

    async def test_calls_after_unload_are_not_restarted(self):
        await self.plugin.rpc("echo", {})
        await self.plugin._unload()
        reply = await self.plugin.rpc("echo", {})
        self.assertEqual(reply["error"]["code"], "backend_unavailable")
        self.assertEqual(len(self.starts()), 1)

    async def test_uninstall_stops_it_too(self):
        await self.plugin.rpc("echo", {})
        await self.plugin._uninstall()
        self.assertFalse(self.backend.running)

    async def test_a_backend_that_ignores_end_of_input_is_terminated(self):
        self.backend._stop_grace = 0.4
        await self.plugin.rpc("hang", {})
        proc = self.backend._proc
        started = time.monotonic()
        await self.plugin._unload()
        self.assertLess(time.monotonic() - started, 5)
        self.assertEqual(proc.returncode, -signal.SIGTERM)

    async def test_waiting_calls_fail_when_unloading(self):
        waiting = asyncio.ensure_future(self.plugin.rpc("sleep", {"seconds": 30, "value": "x"}))
        await asyncio.sleep(0.3)
        self.backend._stop_grace = 0.3
        await self.plugin._unload()
        reply = await asyncio.wait_for(waiting, 5)
        self.assertEqual(reply["error"]["code"], "backend_unavailable")

    async def test_unload_without_a_started_backend_is_fine(self):
        plugin = main.Plugin()
        await plugin._unload()
        await plugin._uninstall()


class OldProcessTests(AdapterTestCase):
    async def test_calls_waiting_for_a_process_that_was_replaced_still_fail(self):
        """A newer process may already run when the end of the older one is noticed."""

        class Gone:
            returncode = 1

            async def wait(self):
                return 1

        old, new = Gone(), Gone()
        loop = asyncio.get_running_loop()
        waiting_old, waiting_new = loop.create_future(), loop.create_future()
        self.backend._proc = new
        self.backend._pending = {1: (old, waiting_old), 2: (new, waiting_new)}
        await self.backend._exited(old, "the backend exited")
        self.assertEqual(waiting_old.result()["error"]["code"], "backend_unavailable")
        self.assertFalse(waiting_new.done())  # the newer process's call is not touched
        self.backend._pending = {}
        self.backend._proc = None


class BackendInfoTests(AdapterTestCase):
    async def test_the_version_comes_from_dash_dash_version(self):
        self.assertEqual(await self.plugin.backend_info(), {"ok": True, "version": "9.9.9", "running": False})
        await self.plugin.rpc("echo", {})
        self.assertEqual((await self.plugin.backend_info())["running"], True)

    async def test_a_missing_backend_has_no_version(self):
        os.remove(self.binary)
        info = await self.plugin.backend_info()
        self.assertFalse(info["ok"])
        self.assertEqual(info["error"]["code"], "backend_unavailable")


class ReadWarningTests(AdapterTestCase):
    def write(self, relative, text="Do not use online.\n"):
        path = os.path.join(self.home, relative)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as handle:
            handle.write(text)
        return path

    async def test_a_warning_file_in_the_home_is_returned(self):
        path = self.write(".local/share/fg-scaler-assistant/components/lossy/WARNING.txt")
        self.assertEqual(await self.plugin.read_warning(path), {"ok": True, "text": "Do not use online.\n"})

    async def test_other_file_names_are_refused(self):
        path = self.write("notes.txt")
        self.assertFalse((await self.plugin.read_warning(path))["ok"])

    async def test_files_outside_the_home_are_refused(self):
        outside = os.path.join(self.root, "outside", "WARNING.txt")
        os.makedirs(os.path.dirname(outside))
        with open(outside, "w") as handle:
            handle.write("x")
        self.assertFalse((await self.plugin.read_warning(outside))["ok"])

    async def test_a_link_out_of_the_home_is_refused(self):
        outside = os.path.join(self.root, "secret.txt")
        with open(outside, "w") as handle:
            handle.write("x")
        link = os.path.join(self.home, "WARNING.txt")
        os.symlink(outside, link)
        self.assertFalse((await self.plugin.read_warning(link))["ok"])

    async def test_big_or_missing_files_and_wrong_types_are_refused(self):
        big = self.write("big/WARNING.txt", "x" * (65 * 1024))
        self.assertFalse((await self.plugin.read_warning(big))["ok"])
        self.assertFalse((await self.plugin.read_warning(os.path.join(self.home, "none", "WARNING.txt")))["ok"])
        self.assertFalse((await self.plugin.read_warning(None))["ok"])


class ReplyMappingTests(unittest.TestCase):
    def test_a_result(self):
        self.assertEqual(main.reply_from_message({"jsonrpc": "2.0", "id": 1, "result": [1, 2]}), {"ok": True, "result": [1, 2]})
        self.assertEqual(main.reply_from_message({"jsonrpc": "2.0", "id": 1, "result": None}), {"ok": True, "result": None})

    def test_an_error_keeps_the_rpc_error_object(self):
        data = {"code": "busy", "params": {"running": "games.scan"}, "message_key": "error.busy"}
        reply = main.reply_from_message({"id": 2, "error": {"code": -32000, "message": "busy", "data": data}})
        self.assertEqual(reply, {"ok": False, "error": data})
        self.assertIs(reply["error"], data)

    def test_an_error_without_a_rpc_error_object_is_internal(self):
        reply = main.reply_from_message({"id": 3, "error": {"code": -32700, "message": "parse_error", "data": "expected value"}})
        self.assertEqual(reply["error"]["code"], "internal")
        self.assertEqual(reply["error"]["detail"], "expected value")


if __name__ == "__main__":
    unittest.main()
