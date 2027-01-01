"""Unit tests for ScenarioWorld, X11 fallback recording, WebDAV PUT checks, and process env."""

from __future__ import annotations

import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import MagicMock, patch

import requests

from _fake_devtools import TINY_PNG, FakeDevToolsHarness
from spark_bdd.artifacts import ScenarioArtifacts
from spark_bdd.devtools_client import DevToolsClient
from spark_bdd.drivers import RecordingMetrics, SparkAppDriver
from spark_bdd.drivers import _process as process_mod
from spark_bdd.drivers.pages import spark_app as spark_app_mod
from spark_bdd.platform_backend import DevToolsBackend
from spark_bdd.world import ScenarioWorld


class ScenarioWorldTests(unittest.TestCase):
    def test_teardown_reroutes_video_and_captures_screenshot_when_recording_fails_validation(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            artifacts = ScenarioArtifacts(root, feature="features/01.feature", scenario="Zero frame pass")
            world = ScenarioWorld(artifacts)
            fake_app = MagicMock()
            fake_app.is_running = True

            video = artifacts.video_path(passed=True)
            video.write_bytes(b"mp4-bytes")
            trace = artifacts.trace_path(passed=True)
            trace.write_text("{}", encoding="utf-8")

            def _fake_export(_art: ScenarioArtifacts, *, passed: bool) -> tuple[RecordingMetrics, Path | None]:
                self.assertTrue(passed)
                return RecordingMetrics(frame_count=0, video_path=video, trace_path=trace), None

            def _fake_shot(path: Path) -> Path:
                path.write_bytes(TINY_PNG)
                return path

            fake_app.export_scenario_artifacts.side_effect = _fake_export
            fake_app.save_screenshot.side_effect = _fake_shot
            world.app = fake_app

            metrics, screenshot, final_passed, error = world.teardown(passed=True)
            self.assertFalse(final_passed)
            self.assertIsNotNone(error)
            assert metrics.video_path is not None and metrics.trace_path is not None
            self.assertIn("videos/failed/", metrics.video_path.as_posix())
            self.assertTrue(metrics.video_path.is_file())
            self.assertFalse(video.exists())
            self.assertIn("traces/failed/", metrics.trace_path.as_posix())
            self.assertTrue(metrics.trace_path.is_file())
            assert screenshot is not None
            self.assertEqual(screenshot.read_bytes(), TINY_PNG)
            fake_app.stop.assert_called_once()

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
            app.client = DevToolsClient(fake.server.base_url)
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
                    port=40001,
                    config_dir=Path(tmp) / "cfg",
                    data_dir=Path(tmp) / "data",
                )
                self.assertEqual(env["SPARK_HEADLESS_TEST"], "1")
                self.assertEqual(env["DRAKI_DEVTOOLS"], "1")
                self.assertEqual(Path(env["DRAKI_DEVTOOLS_EXPORT_DIR"]).resolve(), custom_art.resolve())
                self.assertEqual(process_mod.x11_screen_size(), "1440x960")
            with patch.dict(os.environ, {"DRAKI_BDD_SCREEN": "invalid"}, clear=False):
                self.assertEqual(process_mod.x11_screen_size(), "1360x900")


if __name__ == "__main__":
    unittest.main()
