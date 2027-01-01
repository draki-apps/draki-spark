"""Reusable thread-safe fake Draki v0.2.3 DevTools HTTP harness for unit tests."""

from __future__ import annotations

import base64
import json
import threading
from pathlib import Path
from typing import Any
from urllib.parse import parse_qs

from spark_bdd.mock_http import MockHttpServer, RecordedRequest

TINY_PNG = (
    b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01"
    b"\x08\x06\x00\x00\x00\x1f\x15\xc4\x89\x00\x00\x00\nIDATx\x9cc\x00\x01"
    b"\x00\x00\x05\x00\x01\r\n-\xb4\x00\x00\x00\x00IEND\xaeB`\x82"
)


_DRAWER_NODE_IDS = frozenset(
    {"page:Home#12", "page:Home#13", "page:Home#13b", "page:Home#14", "page:Home#15", "page:Home#16"}
)


def _node(
    node_id: str,
    test_id: str | None,
    tag: str,
    text: str | None,
    x: float,
    y: float,
    w: float,
    h: float,
    window: str | None = "main",
) -> dict[str, Any]:
    raw: dict[str, Any] = {
        "node_id": node_id,
        "test_id": test_id,
        "tag": tag,
        "text": text,
        "x": x,
        "y": y,
        "width": w,
        "height": h,
    }
    if window is not None:
        raw["window_label"] = window
    return raw


class FakeDevToolsHarness:
    """Thread-safe fake Draki v0.2.3 DevTools server built on `MockHttpServer`."""

    def __init__(self, *, enable_windows_api: bool = True, enable_screenshot_api: bool = True) -> None:
        self.server = MockHttpServer()
        self._lock = threading.Lock()
        self._commands: list[tuple[dict[str, Any], dict[str, list[str]]]] = []
        self.enable_windows_api = enable_windows_api
        self.enable_screenshot_api = enable_screenshot_api
        self._windows_payload: list[dict[str, Any]] = [
            {
                "label": "main",
                "title": "Spark",
                "route": "/",
                "visible": True,
                "focused": True,
                "viewport_width": 720.0,
                "viewport_height": 520.0,
                "frame_seq": 5,
                "page_state_debug": "LauncherPage{}",
            },
            {
                "label": "settings",
                "title": "Spark Settings",
                "route": "/settings",
                "visible": True,
                "focused": False,
                "viewport_width": 680.0,
                "viewport_height": 540.0,
                "frame_seq": 2,
                "page_state_debug": "SettingsPage{}",
            },
        ]
        self._nodes_payload: list[dict[str, Any]] = [
            _node("page:Home#0", "spark-shell", "Container", None, 0, 0, 720, 520, window=None),
            _node("page:Home#1", "spark-query", "Input", "", 16, 14, 520, 34),
            _node("page:Home#2", "spark-trigger-pill", "Container", None, 16, 14, 72, 24),
            _node("page:Home#3", "spark-trigger-pill-label", "Text", "Google", 24, 18, 50, 16),
            _node("page:Home#4", "spark-result-title", "Text", "Search Google for rust", 40, 90, 240, 20),
            _node("page:Home#5", "spark-result-title", "Text", "Dark Mode", 40, 130, 120, 20),
            _node("page:Home#6", "spark-inline-toggle", "Container", None, 620, 130, 36, 20),
            _node("page:Home#7", "spark-inline-choice", "Button", "High", 560, 90, 52, 20),
            _node("page:Home#8", "spark-mark-chip-a", "Button", "'a docs", 100, 14, 60, 22),
            _node("page:Home#9", "spark-mark-chip", "Button", "'z repo", 170, 14, 60, 22),
            _node("page:Home#10", "spark-vim-mode", "Container", "NORMAL", 610, 14, 55, 20),
            _node("page:Home#11", "spark-query-toggle", "Button", "Aa", 450, 14, 32, 22),
            _node("page:Home#12", "spark-action-drawer", "Container", None, 380, 240, 320, 220),
            _node("page:Home#13", "spark-drawer-mode", "Container", "NORMAL · j/k · 1-9", 540, 250, 120, 18),
            _node("page:Home#13b", "spark-drawer-query", "Input", "", 392, 278, 280, 26),
            _node("page:Home#14", "spark-drawer-row", "Button", None, 392, 310, 280, 28),
            _node("page:Home#15", None, "Text", "1", 398, 316, 14, 16),
            _node("page:Home#16", None, "Text", "Reveal in Finder", 420, 316, 120, 16),
            _node("page:Home#17", "spark-preview-pane", "Container", None, 270, 60, 447, 420),
            _node("page:Home#18", "spark-preview-body", "ScrollArea", None, 272, 110, 443, 360),
            _node("page:Home#19", "spark-preview-leap", "Container", "T", 280, 120, 16, 16),
            _node("page:Home#20", None, "Text", "Cargo.toml", 310, 120, 110, 16),
            _node("page:Home#21", "spark-grep-highlight", "Container", "needle_match", 310, 160, 90, 16),
            _node("page:Home#22", None, "Image", None, 290, 200, 200, 120),
            _node("page:Settings#0", "spark-settings-overlay", "Container", None, 0, 0, 680, 540, window=None),
            _node(
                "page:Settings#1", "spark-tab-permissions", "Button", "Permissions", 20, 140, 110, 28, "settings"
            ),
            _node("page:Settings#2", None, "Text", "Accessibility", 180, 180, 120, 20, "settings"),
            _node("page:Settings#3", None, "Text", "Granted", 540, 180, 64, 20, "settings"),
            _node("page:Settings#4", "spark-tab-sync", "Button", "Sync", 20, 210, 110, 28, "settings"),
            _node("page:Settings#5", None, "Text", "Save", 180, 420, 60, 26, "settings"),
            _node("page:Settings#6", None, "Text", "Push Now", 260, 420, 80, 26, "settings"),
            _node("page:Settings#7", None, "Text", "Pull & Restore", 360, 420, 96, 26, "settings"),
            _node("page:Settings#8", "spark-tab-general", "Button", "General", 20, 80, 110, 28, "settings"),
            _node("page:Settings#9", "spark-theme-dark", "Button", "Dark", 420, 110, 64, 26, "settings"),
            _node("page:Settings#10", "spark-lang-zh", "Button", "简体中文", 500, 160, 72, 26, "settings"),
        ]
        self._register_routes()

    @property
    def commands(self) -> list[tuple[dict[str, Any], dict[str, list[str]]]]:
        with self._lock:
            return list(self._commands)

    def take_commands(self) -> list[tuple[dict[str, Any], dict[str, list[str]]]]:
        with self._lock:
            captured = list(self._commands)
            self._commands.clear()
            return captured

    def set_nodes(self, nodes: list[dict[str, Any]]) -> None:
        with self._lock:
            self._nodes_payload = list(nodes)

    def _register_routes(self) -> None:
        self.server.add_json_route("/api/health", {"ok": True, "engine": "gpui", "port": 1})
        if self.enable_windows_api:
            self.server.add_route("/api/windows", self._on_windows, method="GET")
        self.server.add_route("/api/nodes", self._on_nodes, method="GET")
        if self.enable_screenshot_api:
            self.server.add_route("/api/screenshot", self._on_screenshot, method="GET")
        self.server.add_route("/api/command", self._on_command, method="POST")
        self.server.add_route("/api/trace", self._on_trace, method="GET")
        self.server.add_route("/api/trace/export", self._on_export, method="POST")

    def _on_windows(self, _req: RecordedRequest) -> tuple[int, dict[str, str], bytes]:
        with self._lock:
            windows = list(self._windows_payload)
        body = json.dumps({"focused_window": "main", "windows": windows}).encode()
        return (200, {"Content-Type": "application/json"}, body)

    def _on_nodes(self, _req: RecordedRequest) -> tuple[int, dict[str, str], bytes]:
        with self._lock:
            nodes = list(self._nodes_payload)
        body = json.dumps(
            {
                "frame_seq": 7,
                "viewport_width": 720.0,
                "viewport_height": 520.0,
                "nodes": nodes,
            }
        ).encode()
        return (200, {"Content-Type": "application/json"}, body)

    def _on_screenshot(self, req: RecordedRequest) -> tuple[int, dict[str, str], bytes]:
        win = parse_qs(req.query).get("window", [None])[0]
        if win == "missing":
            return (404, {"Content-Type": "application/json"}, b'{"error":"window not found"}')
        return (200, {"Content-Type": "image/png"}, TINY_PNG)

    def _on_command(self, req: RecordedRequest) -> tuple[int, dict[str, str], bytes]:
        payload = json.loads(req.body.decode("utf-8"))
        query = parse_qs(req.query)
        with self._lock:
            self._commands.append((payload, query))
            if payload.get("type") == "bad_command":
                return (400, {"Content-Type": "application/json"}, b'{"error":"unknown variant"}')
            if payload.get("type") == "server_boom":
                return (500, {"Content-Type": "application/json"}, b'{"error":"internal error"}')
            if payload.get("type") == "close_window" and payload.get("label") == "settings":
                self._nodes_payload = [
                    n
                    for n in self._nodes_payload
                    if n.get("window_label") != "settings"
                    and not str(n.get("node_id", "")).startswith("page:Settings#")
                ]
            if payload.get("type") == "inject_input":
                ev = payload.get("event", {})
                if ev.get("action") == "key_up":
                    self._apply_key_up_locked(str(ev.get("key", "")))
        resp = {
            "ok": True,
            "recorder": {"frame_count": 12, "click_count": 2, "event_count": 5, "duration_ms": 800},
        }
        return (200, {"Content-Type": "application/json"}, json.dumps(resp).encode())

    def _apply_key_up_locked(self, key: str) -> None:
        has_drawer = any(n.get("test_id") == "spark-action-drawer" for n in self._nodes_payload)
        has_drawer_mode = any(n.get("test_id") == "spark-drawer-mode" for n in self._nodes_payload)
        if key == "i" and has_drawer and has_drawer_mode:
            self._nodes_payload = [n for n in self._nodes_payload if n.get("test_id") != "spark-drawer-mode"]
        elif key == "escape" and has_drawer:
            if not has_drawer_mode:
                self._nodes_payload.append(
                    _node(
                        "page:Home#13", "spark-drawer-mode", "Container", "NORMAL · j/k · 1-9", 540, 250, 120, 18
                    )
                )
            else:
                self._nodes_payload = [n for n in self._nodes_payload if n.get("node_id") not in _DRAWER_NODE_IDS]
        elif key == "q" and has_drawer and has_drawer_mode:
            self._nodes_payload = [n for n in self._nodes_payload if n.get("node_id") not in _DRAWER_NODE_IDS]

    def _on_trace(self, _req: RecordedRequest) -> tuple[int, dict[str, str], bytes]:
        b64 = base64.b64encode(TINY_PNG).decode("ascii")
        body = json.dumps({"frames": [{"png_base64": b64}]}).encode()
        return (200, {"Content-Type": "application/json"}, body)

    def _on_export(self, req: RecordedRequest) -> tuple[int, dict[str, str], bytes]:
        data = json.loads(req.body.decode("utf-8"))
        target = Path(data["path"])
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(b"fake-media-bytes")
        return (200, {"Content-Type": "application/json"}, json.dumps({"ok": True}).encode())

    def __enter__(self) -> FakeDevToolsHarness:
        self.server.start()
        return self

    def __exit__(self, *_exc: object) -> None:
        self.server.stop()
