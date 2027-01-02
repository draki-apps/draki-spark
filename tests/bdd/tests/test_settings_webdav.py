"""Regression tests for Windows Settings WebDAV tab-mount sync, ScrollArea bursts, and persistence checks."""

from __future__ import annotations

import json
import unittest
from typing import Any
from unittest.mock import MagicMock, patch

from _fake_devtools import _node
from spark_bdd._devtools_types import LiveNodesResponse, parse_live_nodes_response
from spark_bdd.devtools_client import DevToolsError
from spark_bdd.drivers.pages import SparkAppDriver
from spark_bdd.fixture_builder import FixtureWorkspace
from spark_bdd.platform_backend import DevToolsBackend, WindowGeometry


def _nodes_resp(nodes: list[dict[str, Any]], *, frame_seq: int = 10) -> LiveNodesResponse:
    return parse_live_nodes_response(
        {
            "frame_seq": frame_seq,
            "viewport_width": 760.0,
            "viewport_height": 520.0,
            "nodes": nodes,
        }
    )


class SettingsWebDavSyncRegressionTests(unittest.TestCase):
    def test_configure_webdav_waits_for_deferred_sync_tab_mount_and_handles_password_fallback(self) -> None:
        general_tab_nodes = [
            _node("s#0", "spark-settings-overlay", "Container", None, 0, 0, 760, 520, "settings"),
            _node("s#1", "spark-tab-sync", "Button", "Sync", 20, 370, 140, 28, "settings"),
            _node("s#2", "spark-theme-dark", "Button", "Dark", 420, 110, 64, 26, "settings"),
        ]
        sync_tab_nodes = [
            *general_tab_nodes[:2],
            _node("s#3", "webdav-url", "Input", "", 220, 110, 480, 32, "settings"),
            _node("s#4", "webdav-user", "Input", "", 220, 180, 220, 32, "settings"),
            _node("s#5", "webdav-path", "Input", "spark/spark-config.json", 220, 250, 480, 32, "settings"),
            _node("s#6", "spark-webdav-save", "Text", "Save", 228, 460, 48, 24, "settings"),
        ]

        state = {"tab_clicked": False, "post_click_polls": 0}
        events: list[tuple[str, str]] = []
        mounted_test_ids = {"webdav-url", "webdav-user", "webdav-path"}

        def _nodes_side_effect(*_args: object, **_kwargs: object) -> LiveNodesResponse:
            if not state["tab_clicked"]:
                return _nodes_resp(general_tab_nodes, frame_seq=3)
            state["post_click_polls"] += 1
            if state["post_click_polls"] < 2:
                return _nodes_resp(general_tab_nodes, frame_seq=4)
            return _nodes_resp(sync_tab_nodes, frame_seq=5)

        def _click_node(test_id: str, **_kwargs: object) -> dict[str, object]:
            events.append(("click_node", test_id))
            if test_id == "spark-tab-sync":
                state["tab_clicked"] = True
            return {"ok": True}

        def _type_into(test_id: str, text: str, **_kwargs: object) -> dict[str, object]:
            self.assertGreaterEqual(state["post_click_polls"], 2)
            if test_id not in mounted_test_ids:
                raise DevToolsError(f"test_id {test_id!r} not mounted")
            events.append(("type_into", f"{test_id}={text}"))
            return {"ok": True}

        def _focus_input(input_id: str, **_kwargs: object) -> dict[str, object]:
            events.append(("focus_input", input_id))
            return {"ok": True}

        def _press_key(key: str, *, modifiers: list[str] | None = None, **_kwargs: object) -> dict[str, object]:
            events.append(("press_key", "+".join([*(modifiers or []), key])))
            return {"ok": True}

        def _insert_text(text: str, **_kwargs: object) -> dict[str, object]:
            events.append(("insert_text", text))
            return {"ok": True}

        def _inject_input(
            event: dict[str, Any],
            *,
            window_label: str | None = None,
            **_kwargs: object,
        ) -> dict[str, object]:
            if event.get("action") == "mouse_up":
                events.append(("mouse_up", f"{window_label}:{event['x']},{event['y']}"))
            return {"ok": True}

        with FixtureWorkspace() as ws:
            backend = DevToolsBackend(platform_name="windows")
            app = SparkAppDriver(workspace=ws, platform_backend=backend)
            client = MagicMock()
            client.nodes.side_effect = _nodes_side_effect
            client.click_node.side_effect = _click_node
            client.type_into.side_effect = _type_into
            client.focus_input.side_effect = _focus_input
            client.press_key.side_effect = _press_key
            client.insert_text.side_effect = _insert_text
            client.inject_input.side_effect = _inject_input
            app.client = client
            app.window = WindowGeometry(wid="settings", x=0, y=0, width=760, height=520, label="settings")

            with patch.object(backend, "smooth_move"), patch("spark_bdd.config.POLL_INTERVAL", 0.001):
                app.settings.configure_webdav(
                    "http://127.0.0.1:55697/dav",
                    "alice",
                    "s3cr3t-pw",
                    remote_path="team/config.json",
                )
                self.assertEqual(
                    events,
                    [
                        ("click_node", "spark-tab-sync"),
                        ("type_into", "webdav-url=http://127.0.0.1:55697/dav"),
                        ("type_into", "webdav-user=alice"),
                        ("focus_input", "webdav-password"),
                        ("press_key", "control+a"),
                        ("press_key", "backspace"),
                        ("insert_text", "s3cr3t-pw"),
                        ("type_into", "webdav-path=team/config.json"),
                        ("mouse_up", "settings:252.0,472.0"),
                    ],
                )

                # save=False fills inputs without clicking Save.
                events.clear()
                app.settings.configure_webdav(
                    "http://127.0.0.1:55697/dav",
                    "alice",
                    "",
                    save=False,
                )
                self.assertFalse(any(kind == "mouse_up" for kind, _ in events))
                self.assertNotIn(("insert_text", ""), events)

    def test_scroll_into_view_scrolls_up_and_down_in_bursts_and_raises_when_stuck(self) -> None:
        state = {"scroll_y": 150.0, "node_polls": 0, "stuck": False}
        scroll_events: list[tuple[float, bool]] = []
        clicked_positions: list[tuple[float, float]] = []

        def _current_nodes(*_args: object, **_kwargs: object) -> LiveNodesResponse:
            state["node_polls"] += 1
            sy = state["scroll_y"]
            return _nodes_resp(
                [
                    _node("s#0", "spark-settings-overlay", "Container", None, 0, 0, 760, 520, "settings"),
                    _node("s#1", "spark-tab-sync", "Button", "Sync", 20, 370, 140, 28, "settings"),
                    _node("s#2", None, "ScrollArea", None, 190, 60, 550, 440, "settings"),
                    _node("s#3", "webdav-url", "Input", "", 220, 110.0 - sy, 480, 30, "settings"),
                    _node("s#4", "webdav-user", "Input", "", 220, 180.0 - sy, 220, 30, "settings"),
                    # >600px below ScrollArea bottom (490.0) -> impossible in 80 steps without multi-click bursts.
                    _node("s#5", "spark-webdav-save", "Text", "Save", 228, 1150.0 - sy, 52, 26, "settings"),
                ]
            )

        def _inject_input(
            event: dict[str, Any],
            *,
            await_frame: bool = False,
            **_kwargs: object,
        ) -> dict[str, object]:
            action = event.get("action")
            if action == "scroll":
                dy = float(event["delta_y"])
                scroll_events.append((dy, await_frame))
                if not state["stuck"]:
                    state["scroll_y"] = max(0.0, state["scroll_y"] - dy)
            elif action == "mouse_up":
                clicked_positions.append((float(event["x"]), float(event["y"])))
            return {"ok": True}

        with FixtureWorkspace() as ws:
            backend = DevToolsBackend(platform_name="windows")
            app = SparkAppDriver(workspace=ws, platform_backend=backend)
            client = MagicMock()
            client.nodes.side_effect = _current_nodes
            client.inject_input.side_effect = _inject_input
            app.client = client
            app.window = WindowGeometry(wid="settings", x=0, y=0, width=760, height=520, label="settings")

            with patch.object(backend, "smooth_move"):
                app.settings.configure_webdav("http://127.0.0.1:50000/dav", "alice", "pw")

                first_down_idx = next(i for i, (dy, _) in enumerate(scroll_events) if dy < 0)
                self.assertGreater(first_down_idx, 0)
                self.assertTrue(all(dy == 3.0 for dy, _ in scroll_events[:first_down_idx]))
                self.assertTrue(all(dy == -3.0 for dy, _ in scroll_events[first_down_idx:]))

                awaited_bursts = sum(1 for _, awaited in scroll_events if awaited)
                self.assertLess(awaited_bursts, len(scroll_events) // 4)
                self.assertLessEqual(state["node_polls"], 35)

                self.assertEqual(len(clicked_positions), 1)
                self.assertEqual(clicked_positions[0][0], 254.0)
                self.assertGreaterEqual(clicked_positions[0][1], 70.0)
                self.assertLessEqual(clicked_positions[0][1], 490.0)

                # Stuck ScrollArea raises loudly after bounded retry cap.
                state["scroll_y"] = 0.0
                state["stuck"] = True
                with self.assertRaisesRegex(AssertionError, "Could not scroll settings button"):
                    app.settings.configure_webdav("http://127.0.0.1:50000/dav", "alice", "pw")

    def test_running_app_verifies_webdav_json_retries_handles_partial_write_and_catches_crashes(
        self,
    ) -> None:
        sync_nodes = [
            _node("s#0", "spark-settings-overlay", "Container", None, 0, 0, 760, 520, "settings"),
            _node("s#1", "spark-tab-sync", "Button", "Sync", 20, 370, 140, 28, "settings"),
            _node("s#2", "webdav-url", "Input", "", 220, 110, 480, 30, "settings"),
            _node("s#3", "webdav-user", "Input", "", 220, 180, 220, 30, "settings"),
            _node("s#4", "webdav-path", "Input", "spark/spark-config.json", 220, 250, 480, 30, "settings"),
            _node("s#5", "spark-webdav-save", "Text", "Save", 228, 420, 52, 26, "settings"),
        ]

        with FixtureWorkspace() as ws:
            webdav_json = ws.config_dir / "webdav.json"
            save_clicks = {"count": 0}

            def _inject_on_retry(event: dict[str, Any], **_kwargs: object) -> dict[str, object]:
                if event.get("action") == "mouse_up":
                    save_clicks["count"] += 1
                    if save_clicks["count"] == 1:
                        # First Save wrote truncated/empty URL.
                        webdav_json.write_text("{partial-json", encoding="utf-8")
                    else:
                        webdav_json.write_text(
                            json.dumps(
                                {
                                    "enabled": True,
                                    "server_url": "http://127.0.0.1:55697/dav/",
                                    "username": "alice",
                                    "remote_path": "team/sync.json",
                                }
                            ),
                            encoding="utf-8",
                        )
                return {"ok": True}

            backend = DevToolsBackend(platform_name="windows")
            app = SparkAppDriver(workspace=ws, platform_backend=backend)
            client = MagicMock()
            client.nodes.return_value = _nodes_resp(sync_nodes)
            client.inject_input.side_effect = _inject_on_retry
            app.client = client
            app.window = WindowGeometry(wid="settings", x=0, y=0, width=760, height=520, label="settings")

            live_proc = MagicMock()
            live_proc.poll.return_value = None
            app._proc = live_proc

            with (
                patch.object(backend, "smooth_move"),
                patch("spark_bdd.config.POLL_INTERVAL", 0.002),
                patch("spark_bdd.config.UI_TIMEOUT", 0.025),
            ):
                app.settings.configure_webdav(
                    "http://127.0.0.1:55697/dav",
                    "alice",
                    "s3cr3t-pw",
                    remote_path="team/sync.json",
                )
                self.assertEqual(save_clicks["count"], 2)
                self.assertEqual(
                    [call.args[:2] for call in client.type_into.call_args_list],
                    [
                        ("webdav-url", "http://127.0.0.1:55697/dav"),
                        ("webdav-user", "alice"),
                        ("webdav-password", "s3cr3t-pw"),
                        ("webdav-path", "team/sync.json"),
                        ("webdav-url", "http://127.0.0.1:55697/dav"),
                        ("webdav-user", "alice"),
                        ("webdav-password", "s3cr3t-pw"),
                        ("webdav-path", "team/sync.json"),
                    ],
                )

                # Mismatched remote_path or persistent empty URL raises AssertionError after retry.
                client.inject_input.side_effect = lambda *_a, **_kw: {"ok": True}
                with self.assertRaisesRegex(AssertionError, "did not persist expected url"):
                    app.settings.configure_webdav(
                        "http://127.0.0.1:55697/dav",
                        "alice",
                        "s3cr3t-pw",
                        remote_path="other/path.json",
                    )

                # Exited subprocess fails immediately via ensure_alive() instead of silently bypassing.
                crashed_proc = MagicMock()
                crashed_proc.poll.return_value = 1
                crashed_proc.returncode = 1
                app._proc = crashed_proc
                with self.assertRaisesRegex(AssertionError, "spark exited unexpectedly with code 1"):
                    app.settings.configure_webdav("http://127.0.0.1:55697/dav", "alice", "s3cr3t-pw")


if __name__ == "__main__":
    unittest.main()
