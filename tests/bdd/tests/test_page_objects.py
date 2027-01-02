"""Unit tests for Spark OO page objects and SparkAppDriver RAII process lifecycle."""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from _fake_devtools import TINY_PNG, FakeDevToolsHarness, _node
from spark_bdd.artifacts import ScenarioArtifacts
from spark_bdd.devtools_client import DevToolsClient
from spark_bdd.drivers.pages import SparkAppDriver
from spark_bdd.drivers.pages import spark_app as spark_app_mod
from spark_bdd.drivers.pages.base_page import _safe_text_chunks
from spark_bdd.fixture_builder import FixtureWorkspace
from spark_bdd.platform_backend import DevToolsBackend


def _mouse_clicks(
    cmds: list[tuple[dict[str, object], dict[str, list[str]]]],
) -> list[tuple[str, float, float, str]]:
    out: list[tuple[str, float, float, str]] = []
    for payload, _query in cmds:
        if payload.get("type") != "inject_input":
            continue
        ev = payload.get("event")
        if isinstance(ev, dict) and ev.get("action") in {"mouse_down", "mouse_up"}:
            out.append((str(ev["action"]), float(ev["x"]), float(ev["y"]), str(payload.get("window_label", ""))))
    return out


def _key_events(
    cmds: list[tuple[dict[str, object], dict[str, list[str]]]],
) -> list[tuple[str, str, list[str], str]]:
    out: list[tuple[str, str, list[str], str]] = []
    for payload, _query in cmds:
        if payload.get("type") != "inject_input":
            continue
        ev = payload.get("event")
        if isinstance(ev, dict) and ev.get("action") in {"key_down", "key_up"}:
            out.append(
                (
                    str(ev["action"]),
                    str(ev["key"]),
                    list(ev.get("modifiers", [])),
                    str(payload.get("window_label", "")),
                )
            )
    return out


def _click_cmd(test_id: str, window: str = "settings") -> dict[str, object]:
    return {"type": "click_node", "test_id": test_id, "button": "left", "window_label": window}


def _type_cmd(test_id: str, text: str, window: str = "settings") -> dict[str, object]:
    return {"type": "type_into", "test_id": test_id, "text": text, "clear": True, "window_label": window}


class PageObjectTests(unittest.TestCase):
    def test_launcher_drawer_preview_settings_emit_exact_commands(self) -> None:
        with FakeDevToolsHarness() as fake, FixtureWorkspace() as ws:
            app = SparkAppDriver(workspace=ws, platform_backend=DevToolsBackend(platform_name="linux"))
            app.client = DevToolsClient(fake.endpoint)
            try:
                self.assertEqual(app.launcher.trigger_pill_text(), "Google")
                self.assertEqual(app.launcher.result_texts(), ["Search Google for rust", "Dark Mode"])
                self.assertEqual(app.launcher.mark_chip_slots(), ["a", "z"])

                fake.take_commands()
                app.launcher.click_mark_chip("a")
                self.assertEqual(
                    _mouse_clicks(fake.take_commands()),
                    [("mouse_down", 130.0, 25.0, "main"), ("mouse_up", 130.0, 25.0, "main")],
                )

                app.launcher.pin_mark("b")
                self.assertEqual(
                    _key_events(fake.take_commands()),
                    [
                        ("key_down", "m", [], "main"),
                        ("key_up", "m", [], "main"),
                        ("key_down", "b", [], "main"),
                        ("key_up", "b", [], "main"),
                    ],
                )

                app.launcher.jump_mark("a")
                self.assertEqual(
                    _key_events(fake.take_commands()),
                    [
                        ("key_down", "'", [], "main"),
                        ("key_up", "'", [], "main"),
                        ("key_down", "a", [], "main"),
                        ("key_up", "a", [], "main"),
                    ],
                )

                app.launcher.toggle_rg_flag(0)
                self.assertEqual(
                    _mouse_clicks(fake.take_commands()),
                    [("mouse_down", 466.0, 25.0, "main"), ("mouse_up", 466.0, 25.0, "main")],
                )

                app.launcher.click_inline_toggle("Dark Mode")
                self.assertEqual(
                    _mouse_clicks(fake.take_commands()),
                    [("mouse_down", 638.0, 140.0, "main"), ("mouse_up", 638.0, 140.0, "main")],
                )

                app.launcher.click_inline_choice("High", row_title="Search Google for rust")
                self.assertEqual(
                    _mouse_clicks(fake.take_commands()),
                    [("mouse_down", 586.0, 100.0, "main"), ("mouse_up", 586.0, 100.0, "main")],
                )

                # Nearest-row pick enforces vertical bound so distant rows fail loudly.
                with self.assertRaisesRegex(AssertionError, "No control within"):
                    app.launcher.click_inline_toggle("Search Google for rust")

                app.launcher.require_absent("DefinitelyMissingText", timeout=0.2)
                with self.assertRaisesRegex(AssertionError, "stayed visible"):
                    app.launcher.require_absent("Dark Mode", timeout=0.05)

                # Action drawer exits NORMAL mode before typing into `spark-drawer-query`.
                self.assertEqual(app.drawer.visible_actions(), ["Reveal in Finder"])
                fake.take_commands()
                app.drawer.filter("Reveal")
                drawer_cmds = fake.take_commands()
                self.assertEqual(
                    _key_events(drawer_cmds[:2]),
                    [("key_down", "i", [], "main"), ("key_up", "i", [], "main")],
                )
                self.assertEqual(drawer_cmds[2][0], _type_cmd("spark-drawer-query", "Reveal", window="main"))

                # In insert mode, move_down sends ArrowDown; after enter_normal_mode, sends `j`.
                app.drawer.move_down()
                self.assertEqual(
                    _key_events(fake.take_commands()),
                    [("key_down", "down", [], "main"), ("key_up", "down", [], "main")],
                )
                app.drawer.enter_normal_mode()
                fake.take_commands()
                app.drawer.move_down()
                self.assertEqual(
                    _key_events(fake.take_commands()),
                    [("key_down", "j", [], "main"), ("key_up", "j", [], "main")],
                )
                app.drawer.close()
                self.assertEqual(
                    _key_events(fake.take_commands()),
                    [("key_down", "q", [], "main"), ("key_up", "q", [], "main")],
                )

                # Preview pane assertions including exact directory entry filtering (leap "T" excluded).
                app.preview.wait_visible()
                self.assertTrue(app.preview.has_text("Cargo.toml"))
                self.assertTrue(app.preview.has_image())
                self.assertEqual(app.preview.highlighted_grep_lines(), ["needle_match"])
                self.assertEqual(app.preview.directory_entries(), ["Cargo.toml", "needle_match"])
                fake.take_commands()
                app.preview.click_leap_entry("T")
                self.assertEqual(
                    _mouse_clicks(fake.take_commands()),
                    [("mouse_down", 288.0, 128.0, "main"), ("mouse_up", 288.0, 128.0, "main")],
                )

                # Settings window assertions with exact DevTools payloads on window_label="settings".
                app.settings.wait_open()
                rows = app.settings.permission_rows()
                self.assertEqual(
                    rows, [{"title": "Accessibility", "status_label": "Granted", "status": "granted"}]
                )

                dav_url = fake.server.url("/dav")
                fake.take_commands()
                app.settings.configure_webdav(dav_url, "alice", "secret")
                cfg_cmds = fake.take_commands()
                self.assertEqual(cfg_cmds[0][0], _click_cmd("spark-tab-sync"))
                self.assertEqual(cfg_cmds[1][0], _type_cmd("webdav-url", dav_url))
                self.assertEqual(cfg_cmds[2][0], _type_cmd("webdav-user", "alice"))
                self.assertEqual(cfg_cmds[3][0], _type_cmd("webdav-password", "secret"))
                self.assertEqual(
                    _mouse_clicks(cfg_cmds[4:]),
                    [("mouse_down", 210.0, 433.0, "settings"), ("mouse_up", 210.0, 433.0, "settings")],
                )

                app.settings.push_webdav()
                self.assertEqual(
                    _mouse_clicks(fake.take_commands()),
                    [("mouse_down", 300.0, 433.0, "settings"), ("mouse_up", 300.0, 433.0, "settings")],
                )
                app.settings.pull_webdav()
                self.assertEqual(
                    _mouse_clicks(fake.take_commands()),
                    [("mouse_down", 408.0, 433.0, "settings"), ("mouse_up", 408.0, 433.0, "settings")],
                )
                app.settings.set_theme("dark")
                self.assertEqual(fake.take_commands()[0][0], _click_cmd("spark-theme-dark"))
                app.settings.set_language("zh-CN")
                self.assertEqual(fake.take_commands()[0][0], _click_cmd("spark-lang-zh"))
                app.settings.close()
                self.assertEqual(fake.take_commands()[0][0], {"type": "close_window", "label": "settings"})
            finally:
                app.stop()

    def test_export_scenario_artifacts_routes_videos_traces_and_clears_stale(self) -> None:
        with FakeDevToolsHarness() as fake, FixtureWorkspace() as ws, tempfile.TemporaryDirectory() as art:
            app = SparkAppDriver(workspace=ws, platform_backend=DevToolsBackend(platform_name="linux"))
            app.client = DevToolsClient(fake.endpoint)
            try:
                artifacts = ScenarioArtifacts(
                    Path(art),
                    feature="features/05_gui_launcher.feature",
                    scenario="Route pass and fail videos",
                )
                with patch.object(SparkAppDriver, "is_running", new=True):
                    pass_metrics, pass_png = app.export_scenario_artifacts(artifacts, passed=True)
                    self.assertIsNone(pass_png)
                    self.assertEqual(
                        (
                            pass_metrics.frame_count,
                            pass_metrics.click_count,
                            pass_metrics.event_count,
                            pass_metrics.duration_ms,
                        ),
                        (12, 2, 5, 800),
                    )
                    assert pass_metrics.video_path is not None and pass_metrics.trace_path is not None
                    self.assertIn("videos/success/", pass_metrics.video_path.as_posix())
                    self.assertIn("traces/success/", pass_metrics.trace_path.as_posix())
                    self.assertTrue(pass_metrics.video_path.is_file())
                    self.assertTrue(pass_metrics.trace_path.is_file())

                    fail_metrics, fail_png = app.export_scenario_artifacts(artifacts, passed=False)
                    assert fail_png is not None
                    self.assertEqual(fail_png.read_bytes(), TINY_PNG)
                    assert fail_metrics.video_path is not None and fail_metrics.trace_path is not None
                    self.assertIn("videos/failed/", fail_metrics.video_path.as_posix())
                    self.assertIn("traces/failed/", fail_metrics.trace_path.as_posix())
                    self.assertTrue(fail_metrics.video_path.is_file())
                    self.assertTrue(fail_metrics.trace_path.is_file())
                    # Stale passing video and trace were cleared on re-export.
                    self.assertFalse(pass_metrics.video_path.exists())
                    self.assertFalse(pass_metrics.trace_path.exists())
            finally:
                app.stop()

    def test_wait_ready_raises_when_launcher_never_settles(self) -> None:
        with FakeDevToolsHarness() as fake, FixtureWorkspace() as ws:
            fake.set_nodes(
                [
                    _node("page:Home#0", "spark-shell", "Container", None, 0, 0, 720, 520),
                    _node("page:Home#1", "spark-query", "Input", "", 16, 14, 520, 34),
                    _node("page:Home#2", "spark-results", "ScrollArea", None, 0, 60, 720, 400),
                    _node("page:Home#3", "spark-searching-pill", "Text", "Searching…", 600, 14, 70, 20),
                ]
            )
            app = SparkAppDriver(workspace=ws, platform_backend=DevToolsBackend(platform_name="linux"))
            app.client = DevToolsClient(fake.endpoint)
            try:
                with self.assertRaisesRegex(AssertionError, "Launcher did not settle"):
                    app.launcher.wait_ready(timeout=0.25)
            finally:
                app.stop()

    def test_enter_insert_mode_raises_if_stuck_and_search_does_not_stall_multiword(self) -> None:
        with FakeDevToolsHarness() as fake, FixtureWorkspace() as ws:
            app = SparkAppDriver(workspace=ws, platform_backend=DevToolsBackend(platform_name="linux"))
            app.client = DevToolsClient(fake.endpoint)
            try:
                # Launcher stays in NORMAL mode -> enter_insert_mode raises loudly.
                fake.set_nodes(
                    [
                        _node("page:Home#0", "spark-shell", "Container", None, 0, 0, 720, 520),
                        _node("page:Home#1", "spark-query", "Input", "", 16, 14, 520, 34),
                        _node("page:Home#10", "spark-vim-mode", "Container", "NORMAL", 610, 14, 55, 20),
                    ]
                )
                with self.assertRaisesRegex(AssertionError, "remained in NORMAL mode"):
                    app.launcher.enter_insert_mode(timeout=0.2)

                # Non-trigger multi-word query ("dark mode") emits a single type_into with no pill stall.
                fake.set_nodes(
                    [
                        _node("page:Home#0", "spark-shell", "Container", None, 0, 0, 720, 520),
                        _node("page:Home#1", "spark-query", "Input", "", 16, 14, 520, 34),
                        _node("page:Home#10", "spark-vim-mode", "Container", "INSERT", 610, 14, 55, 20),
                    ]
                )
                fake.take_commands()
                app.launcher.search("dark mode")
                cmds = fake.take_commands()
                self.assertEqual(
                    cmds[-1][0],
                    {
                        "type": "type_into",
                        "test_id": "spark-query",
                        "text": "dark mode",
                        "clear": False,
                        "window_label": "main",
                    },
                )
                # Named GPUI keys (`tab `, `left`) are split so GPUI shortcuts never swallow them.
                self.assertEqual(_safe_text_chunks("tab "), ["t", "ab "])
                self.assertEqual(_safe_text_chunks("left"), ["l", "eft"])
                self.assertEqual(_safe_text_chunks("dark mode"), ["dark mode"])
            finally:
                app.stop()


class SparkAppLifecycleTests(unittest.TestCase):
    def test_failed_launch_cleans_up_process_handles_and_registry(self) -> None:
        with FixtureWorkspace() as ws, tempfile.TemporaryDirectory() as tmp:
            log_path = Path(tmp) / "spark.log"
            sock_path = Path(tmp) / "spark-failed.sock"
            sock_path.write_bytes(b"")
            app = SparkAppDriver(workspace=ws, binary=Path(sys.executable), log_path=log_path)
            log_handle = log_path.open("wb")
            proc = subprocess.Popen(
                [sys.executable, "-c", "import time; time.sleep(30)"],
                start_new_session=(sys.platform != "win32"),
                stdout=log_handle,
                stderr=subprocess.STDOUT,
            )
            try:
                with (
                    patch.dict(os.environ, {"SPARK_BDD_ARTIFACTS_DIR": str(Path(tmp) / "art")}, clear=False),
                    patch.object(spark_app_mod, "allocate_ipc_endpoint", return_value=f"ipc://{sock_path}"),
                    patch.object(spark_app_mod, "spawn_spark_process", return_value=(proc, log_handle)),
                    patch.object(
                        spark_app_mod,
                        "wait_for_devtools_health",
                        side_effect=AssertionError("health timeout"),
                    ),
                ):
                    with self.assertRaisesRegex(AssertionError, "health timeout"):
                        app.launch(timeout=1.0)

                self.assertIsNotNone(proc.poll())
                self.assertTrue(log_handle.closed)
                self.assertIsNone(app.client)
                self.assertIsNone(app._log_handle)
                self.assertEqual(app.endpoint, "")
                self.assertFalse(sock_path.exists())
                self.assertEqual(app.port, 0)
                self.assertIsNone(app.window)
                self.assertNotIn(app, spark_app_mod._ACTIVE_APPS)
            finally:
                if proc.poll() is None:
                    proc.kill()
                    proc.wait(timeout=3)
                if not log_handle.closed:
                    log_handle.close()


if __name__ == "__main__":
    unittest.main()
