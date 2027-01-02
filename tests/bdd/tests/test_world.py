"""Unit tests for ScenarioWorld, X11 fallback recording, WebDAV PUT checks, and process env."""

from __future__ import annotations

import contextlib
import importlib.util
import json
import os
import socket
import subprocess
import tempfile
import threading
import time
import unittest
from pathlib import Path
from unittest.mock import patch

import requests

from _fake_devtools import TINY_PNG, FakeDevToolsHarness
from spark_bdd.artifacts import ScenarioArtifacts
from spark_bdd.devtools_client import DevToolsClient, DevToolsError
from spark_bdd.drivers import RecordingMetrics, SparkAppDriver
from spark_bdd.drivers import _process as process_mod
from spark_bdd.drivers.pages import spark_app as spark_app_mod
from spark_bdd.platform_backend import DevToolsBackend
from spark_bdd.world import ScenarioWorld


class ScenarioWorldTests(unittest.TestCase):
    def test_teardown_reroutes_video_and_captures_screenshot_when_recording_fails_validation(self) -> None:
        with FakeDevToolsHarness() as fake, tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            artifacts = ScenarioArtifacts(root, feature="features/01.feature", scenario="Zero frame pass")
            world = ScenarioWorld(artifacts)
            self.addCleanup(world.workspace.cleanup)
            app = SparkAppDriver(
                workspace=world.workspace, platform_backend=DevToolsBackend(platform_name="linux")
            )
            app.client = DevToolsClient(fake.endpoint)
            world.app = app

            video = artifacts.video_path(passed=True)
            trace = artifacts.trace_path(passed=True)

            def _fake_export(*_a: object, video_path: Path, trace_path: Path, **_kw: object) -> RecordingMetrics:
                video_path.parent.mkdir(parents=True, exist_ok=True)
                video_path.write_bytes(b"mp4-bytes")
                trace_path.parent.mkdir(parents=True, exist_ok=True)
                trace_path.write_text("{}", encoding="utf-8")
                return RecordingMetrics(frame_count=0, video_path=video_path, trace_path=trace_path)

            with (
                patch.object(SparkAppDriver, "is_running", new=True),
                patch.object(spark_app_mod, "export_devtools_recording", side_effect=_fake_export),
                patch.object(app._x11_recorder, "finish", return_value=None),
            ):
                metrics, screenshot, final_passed, error = world.teardown(passed=True)

            self.assertFalse(final_passed)
            self.assertIn("Screen recording invalid", error or "")
            self.assertIn("frames=0", error or "")
            assert metrics.video_path is not None and metrics.trace_path is not None
            self.assertIn("videos/failed/", metrics.video_path.as_posix())
            self.assertTrue(metrics.video_path.is_file())
            self.assertFalse(video.exists())
            self.assertIn("traces/failed/", metrics.trace_path.as_posix())
            self.assertTrue(metrics.trace_path.is_file())
            self.assertFalse(trace.exists())
            assert screenshot is not None
            self.assertEqual(screenshot.read_bytes(), TINY_PNG)
            self.assertIsNone(world.app)
            self.assertIsNone(app.client)

    def test_teardown_fails_passing_scenario_that_never_launched_app(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            artifacts = ScenarioArtifacts(Path(tmp), feature="features/01.feature", scenario="No launch")
            world = ScenarioWorld(artifacts)
            self.addCleanup(world.workspace.cleanup)
            _metrics, screenshot, final_passed, error = world.teardown(passed=True)
            self.assertFalse(final_passed)
            self.assertIsNone(screenshot)
            self.assertIn("never launched SparkAppDriver", error or "")

    def test_x11_fallback_sets_nonzero_frame_count_and_passes_teardown(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            artifacts = ScenarioArtifacts(root, feature="features/01.feature", scenario="X11 fallback")
            world = ScenarioWorld(artifacts)
            app = SparkAppDriver(
                workspace=world.workspace, platform_backend=DevToolsBackend(platform_name="linux")
            )
            fallback = root / "x11grab-1234.mp4"
            fallback.write_bytes(b"fake-x11-mp4")
            world.app = app

            with (
                patch.object(
                    spark_app_mod,
                    "export_devtools_recording",
                    return_value=RecordingMetrics(frame_count=0, video_path=None),
                ),
                patch.object(app._x11_recorder, "finish", return_value=fallback),
            ):
                metrics, screenshot, final_passed, error = world.teardown(passed=True)

            self.assertTrue(final_passed, f"unexpected error: {error}")
            self.assertIsNone(error)
            self.assertIsNone(screenshot)
            self.assertEqual(metrics.frame_count, 1)
            assert metrics.video_path is not None
            self.assertIn("videos/success/", metrics.video_path.as_posix())
            self.assertEqual(metrics.video_path.read_bytes(), b"fake-x11-mp4")

    def test_webdav_put_validation_checks_json_files_and_rejects_leaks(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            artifacts = ScenarioArtifacts(Path(tmp), feature="features/05.feature", scenario="WebDAV checks")
            world = ScenarioWorld(artifacts)
            try:
                url = world.start_webdav_server("/dav", username="alice", password="top-secret-value")
                self.assertEqual(world.webdav_url, url)

                # Valid config backup passes and returns decoded payload.
                good = json.dumps({"version": 1, "files": {"preferences.json": {"theme": "dark"}}})
                resp = requests.put(
                    f"{url}/spark-sync.json", auth=("alice", "top-secret-value"), data=good, timeout=3
                )
                self.assertIn(resp.status_code, (200, 201, 204))
                payload = world.wait_for_webdav_put(timeout=1.0)
                self.assertIn("preferences.json", payload["files"])

                # Uploading `webdav.json` credentials is rejected loudly.
                bad_creds = json.dumps({"files": {"webdav.json": "{}"}})
                requests.put(
                    f"{url}/spark-sync.json", auth=("alice", "top-secret-value"), data=bad_creds, timeout=3
                )
                with self.assertRaisesRegex(AssertionError, "webdav.json"):
                    world.wait_for_webdav_put(timeout=0.5)

                # Leaking the WebDAV password anywhere in the body is rejected loudly.
                leaked = json.dumps({"files": {"preferences.json": "top-secret-value"}})
                requests.put(f"{url}/spark-sync.json", auth=("alice", "top-secret-value"), data=leaked, timeout=3)
                with self.assertRaisesRegex(AssertionError, "leaked"):
                    world.wait_for_webdav_put(timeout=0.5)
            finally:
                if world.http_server is not None:
                    world.http_server.stop()
                world.workspace.cleanup()

    def test_assert_secret_never_rendered_rejects_empty_secret(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            world = ScenarioWorld(ScenarioArtifacts(Path(tmp), feature="f.feature", scenario="Empty secret"))
            try:
                with self.assertRaisesRegex(AssertionError, "non-empty"):
                    world.assert_secret_never_rendered("")
            finally:
                world.workspace.cleanup()

    def test_permission_rows_does_not_reclick_tab_when_rows_are_visible(self) -> None:
        with FakeDevToolsHarness() as fake, tempfile.TemporaryDirectory() as tmp:
            world = ScenarioWorld(ScenarioArtifacts(Path(tmp), feature="f.feature", scenario="Perms"))
            app = SparkAppDriver(
                workspace=world.workspace, platform_backend=DevToolsBackend(platform_name="linux")
            )
            app.client = DevToolsClient(fake.endpoint)
            try:
                fake.take_commands()
                rows = app.settings.permission_rows()
                self.assertEqual(rows[0]["title"], "Accessibility")
                self.assertEqual(fake.take_commands(), [])
            finally:
                app.stop()
                world.workspace.cleanup()

    def test_process_env_uses_dynamic_artifacts_dir_and_parses_screen_size(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            custom_art = Path(tmp) / "custom-art"
            with patch.dict(
                os.environ,
                {"SPARK_BDD_ARTIFACTS_DIR": str(custom_art), "DRAKI_BDD_SCREEN": "1440x960x24"},
                clear=False,
            ):
                env = process_mod.build_spark_env(
                    endpoint="ipc:///tmp/spark-bdd-test.sock",
                    config_dir=Path(tmp) / "cfg",
                    data_dir=Path(tmp) / "data",
                )
                self.assertEqual(env["SPARK_HEADLESS_TEST"], "1")
                self.assertEqual(env["DRAKI_DEVTOOLS"], "1")
                self.assertEqual(env["DRAKI_DEVTOOLS_CONTROL"], "1")
                self.assertEqual(env["DRAKI_DEVTOOLS_ENDPOINT"], "ipc:///tmp/spark-bdd-test.sock")
                self.assertEqual(Path(env["DRAKI_DEVTOOLS_EXPORT_DIR"]).resolve(), custom_art.resolve())
                self.assertEqual(process_mod.x11_screen_size(), "1440x960")
            with patch.dict(os.environ, {"DRAKI_BDD_SCREEN": "invalid"}, clear=False):
                self.assertEqual(process_mod.x11_screen_size(), "1360x900")

    def test_linux_clipboard_write_detaches_xclip_stdio_and_session(self) -> None:
        backend = DevToolsBackend(platform_name="linux")
        with (
            patch("spark_bdd.platform_backend.shutil.which", return_value="/usr/bin/xclip"),
            patch("spark_bdd.platform_backend.subprocess.run") as mock_run,
        ):
            backend.clipboard_write("hello spark")
        mock_run.assert_called_once()
        args, kwargs = mock_run.call_args
        self.assertEqual(args[0], ["xclip", "-i", "-selection", "clipboard"])
        self.assertEqual(kwargs.get("input"), b"hello spark")
        self.assertIs(kwargs.get("stdout"), subprocess.DEVNULL)
        self.assertIs(kwargs.get("stderr"), subprocess.DEVNULL)
        self.assertIs(kwargs.get("start_new_session"), True)
        self.assertIs(kwargs.get("check"), True)

    @unittest.skipIf(os.name == "nt", "POSIX process-group sweep test")
    def test_terminate_process_sweeps_surviving_grandchildren_after_leader_exits(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            pid_file = Path(tmp) / "grandchild.pid"
            leader = subprocess.Popen(
                ["sh", "-c", 'sleep 60 & printf "%s\\n" "$!" > "$1"', "_", str(pid_file)],
                start_new_session=True,
            )
            grandchild_pid: int | None = None
            try:
                leader.wait(timeout=5.0)
                grandchild_pid = int(pid_file.read_text(encoding="utf-8").strip())
                os.kill(grandchild_pid, 0)
                process_mod.terminate_process(leader, term_timeout=1.0, kill_timeout=1.0)
                with self.assertRaises(ProcessLookupError):
                    os.kill(grandchild_pid, 0)
            finally:
                with contextlib.suppress(ProcessLookupError, PermissionError, OSError):
                    os.killpg(leader.pid, 9)
                if grandchild_pid is not None:
                    with contextlib.suppress(ProcessLookupError, PermissionError, OSError):
                        os.kill(grandchild_pid, 9)

    def test_devtools_transport_does_not_retry_timeouts_and_bounds_trickle_reads(self) -> None:
        server = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        server.bind(("127.0.0.1", 0))
        server.listen(4)
        port = server.getsockname()[1]
        accepted = 0
        accepted_lock = threading.Lock()
        stop_trickle = threading.Event()
        handlers: list[threading.Thread] = []

        def _trickle(conn: socket.socket) -> None:
            try:
                conn.recv(4096)
                deadline = time.monotonic() + 3.0
                while not stop_trickle.wait(0.04) and time.monotonic() < deadline:
                    conn.sendall(b" ")
            except OSError:
                pass
            finally:
                conn.close()

        def _serve() -> None:
            nonlocal accepted
            while True:
                try:
                    conn, _ = server.accept()
                except OSError:
                    return
                with accepted_lock:
                    accepted += 1
                t = threading.Thread(target=_trickle, args=(conn,), daemon=True)
                handlers.append(t)
                t.start()

        worker = threading.Thread(target=_serve, daemon=True)
        worker.start()
        try:
            with DevToolsClient(f"tcp://127.0.0.1:{port}", timeout=0.15) as client:
                started = time.monotonic()
                with self.assertRaisesRegex(DevToolsError, r"(?i)timed out") as ctx:
                    client.health()
                elapsed = time.monotonic() - started
            self.assertIsInstance(ctx.exception.__cause__, TimeoutError)
            with accepted_lock:
                self.assertEqual(accepted, 1)
            self.assertLess(elapsed, 1.5)
        finally:
            stop_trickle.set()
            server.close()
            worker.join(timeout=1.0)
            for t in handlers:
                t.join(timeout=1.0)

    @unittest.skipIf(os.name == "nt", "POSIX process-group suite timeout test")
    def test_run_bdd_bounded_suite_kills_hung_process_group_on_timeout(self) -> None:
        run_bdd_path = process_mod.config.BDD_ROOT / "scripts" / "run_bdd.py"
        spec = importlib.util.spec_from_file_location("run_bdd_mod", run_bdd_path)
        assert spec is not None and spec.loader is not None
        run_bdd_mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(run_bdd_mod)
        with tempfile.TemporaryDirectory() as tmp:
            pid_file = Path(tmp) / "child.pid"
            child_pid: int | None = None
            try:
                rc = run_bdd_mod.run_bounded_suite(
                    ["sh", "-c", 'sleep 60 & printf "%s\\n" "$!" > "$1"; wait', "_", str(pid_file)],
                    cwd=Path(tmp),
                    env=dict(os.environ),
                    timeout_s=0.6,
                )
                self.assertEqual(rc, 124)
                child_pid = int(pid_file.read_text(encoding="utf-8").strip())
                with self.assertRaises(ProcessLookupError):
                    os.kill(child_pid, 0)
            finally:
                if child_pid is not None:
                    with contextlib.suppress(ProcessLookupError):
                        os.kill(child_pid, 9)

            normal_pid_file = Path(tmp) / "normal_child.pid"
            normal_child_pid: int | None = None
            try:
                rc = run_bdd_mod.run_bounded_suite(
                    ["sh", "-c", 'sleep 60 & printf "%s\\n" "$!" > "$1"', "_", str(normal_pid_file)],
                    cwd=Path(tmp),
                    env=dict(os.environ),
                    timeout_s=5.0,
                )
                self.assertEqual(rc, 0)
                normal_child_pid = int(normal_pid_file.read_text(encoding="utf-8").strip())
                with self.assertRaises(ProcessLookupError):
                    os.kill(normal_child_pid, 0)
            finally:
                if normal_child_pid is not None:
                    with contextlib.suppress(ProcessLookupError):
                        os.kill(normal_child_pid, 9)


if __name__ == "__main__":
    unittest.main()
