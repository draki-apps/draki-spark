"""Reusable thread-safe fake Draki v0.3.0 JSON-RPC 2.0 DevTools harness for unit tests."""

from __future__ import annotations

import base64
import json
import shutil
import socket
import sys
import tempfile
import threading
from pathlib import Path
from typing import Any

from _fake_devtools_data import (
    DRAWER_NODE_IDS,
    FAKE_BUILD_ID,
    FAKE_BUILD_ID_HEX,
    TINY_PNG,
    default_nodes_payload,
    default_windows_payload,
    make_node,
)
from spark_bdd.devtools_client import ERR_WINDOW_NOT_FOUND
from spark_bdd.mock_http import MockHttpServer

_node = make_node

__all__ = [
    "FAKE_BUILD_ID",
    "FAKE_BUILD_ID_HEX",
    "TINY_PNG",
    "FakeDevToolsHarness",
    "_node",
]


class FakeDevToolsHarness:
    """Thread-safe fake Draki v0.3.0 NDJSON JSON-RPC 2.0 DevTools server (`ipc://` or `tcp://`)."""

    def __init__(
        self,
        *,
        transport: str = "auto",
        enable_windows_api: bool = True,
        enable_screenshot_api: bool = True,
    ) -> None:
        self.server = MockHttpServer()
        self.transport_mode = ("tcp" if sys.platform == "win32" else "ipc") if transport == "auto" else transport
        self.enable_windows_api = enable_windows_api
        self.enable_screenshot_api = enable_screenshot_api
        self.endpoint: str = ""
        self._listener: socket.socket | None = None
        self._sock_dir: Path | None = None
        self._sock_path: Path | None = None
        self._stop_event = threading.Event()
        self._threads: list[threading.Thread] = []
        self._client_socks: list[socket.socket] = []
        self._lock = threading.Lock()
        self._rpc_calls: list[dict[str, Any]] = []
        self._commands: list[tuple[dict[str, Any], dict[str, Any]]] = []
        self._windows_payload = default_windows_payload()
        self._nodes_payload = default_nodes_payload()

    @property
    def rpc_calls(self) -> list[dict[str, Any]]:
        with self._lock:
            return list(self._rpc_calls)

    def take_commands(self) -> list[tuple[dict[str, Any], dict[str, Any]]]:
        with self._lock:
            captured = list(self._commands)
            self._commands.clear()
            return captured

    def set_nodes(self, nodes: list[dict[str, Any]]) -> None:
        with self._lock:
            self._nodes_payload = list(nodes)

    def start(self) -> FakeDevToolsHarness:
        self.server.start()
        self._stop_event.clear()
        try:
            if self.transport_mode == "ipc" and hasattr(socket, "AF_UNIX"):
                self._sock_dir = Path(tempfile.mkdtemp(dir="/tmp", prefix="dt-"))
                self._sock_dir.chmod(0o700)
                self._sock_path = self._sock_dir / "dt.sock"
                listener = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
                listener.bind(str(self._sock_path))
                listener.listen(16)
                self.endpoint = f"ipc://{self._sock_path}"
            else:
                listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
                listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
                listener.bind(("127.0.0.1", 0))
                listener.listen(16)
                host, port = listener.getsockname()
                self.endpoint = f"tcp://{host}:{port}"
            listener.settimeout(0.1)
            self._listener = listener
            accept_thread = threading.Thread(target=self._accept_loop, daemon=True)
            accept_thread.start()
            self._threads.append(accept_thread)
            return self
        except BaseException:
            self.stop()
            raise

    def stop(self) -> None:
        self._stop_event.set()
        if self._listener is not None:
            try:
                self._listener.close()
            except OSError:
                pass
            self._listener = None
        with self._lock:
            clients = list(self._client_socks)
            self._client_socks.clear()
        for conn in clients:
            try:
                conn.close()
            except OSError:
                pass
        for thread in self._threads:
            thread.join(timeout=2.0)
        self._threads.clear()
        if self._sock_path is not None:
            self._sock_path.unlink(missing_ok=True)
            self._sock_path = None
        if self._sock_dir is not None:
            shutil.rmtree(self._sock_dir, ignore_errors=True)
            self._sock_dir = None
        self.server.stop()

    def _accept_loop(self) -> None:
        while not self._stop_event.is_set():
            listener = self._listener
            if listener is None:
                return
            try:
                conn, _ = listener.accept()
            except TimeoutError:
                continue
            except OSError:
                return
            with self._lock:
                self._client_socks.append(conn)
            worker = threading.Thread(target=self._serve_client, args=(conn,), daemon=True)
            worker.start()
            self._threads.append(worker)

    def _serve_client(self, conn: socket.socket) -> None:
        buf = bytearray()
        conn.settimeout(0.25)
        try:
            while not self._stop_event.is_set():
                try:
                    chunk = conn.recv(65536)
                except TimeoutError:
                    continue
                except OSError:
                    return
                if not chunk:
                    return
                buf.extend(chunk)
                while True:
                    nl = buf.find(b"\n")
                    if nl == -1:
                        break
                    raw_line = bytes(buf[:nl])
                    del buf[: nl + 1]
                    resp = self._dispatch_jsonrpc(raw_line)
                    conn.sendall(json.dumps(resp, separators=(",", ":")).encode("utf-8") + b"\n")
        finally:
            try:
                conn.close()
            except OSError:
                pass

    def _dispatch_jsonrpc(self, raw_line: bytes) -> dict[str, Any]:
        req = json.loads(raw_line.decode("utf-8"))
        req_id = req.get("id")
        method = str(req.get("method") or "")
        params = dict(req.get("params") or {})
        with self._lock:
            self._rpc_calls.append({"method": method, "params": params})
        if method == "StateApi.health":
            return self._ok(
                req_id,
                {
                    "ok": True,
                    "engine": "gpui",
                    "endpoint": self.endpoint,
                    "mode": "control",
                    "build_id": FAKE_BUILD_ID,
                    "build_id_hex": FAKE_BUILD_ID_HEX,
                    "protocol_version": "1.0.0",
                },
            )
        if method == "StateApi.snapshot":
            return self._ok(req_id, {"current_url": "/", "recorder": {"frame_count": 12}})
        if method == "StateApi.diagnostics":
            return self._ok(req_id, {"jank_frames": 0, "sample_count": 24})
        if method == "StateApi.windows":
            if not self.enable_windows_api:
                return self._err(req_id, -32601, "Method not found")
            with self._lock:
                windows = list(self._windows_payload)
            return self._ok(req_id, {"focused_window": "main", "windows": windows})
        if method == "StateApi.nodes":
            win_filter = params.get("window_label")
            with self._lock:
                nodes = [
                    n for n in self._nodes_payload if win_filter is None or n.get("window_label") == win_filter
                ]
            return self._ok(
                req_id,
                {
                    "frame_seq": 7,
                    "viewport_width": 720.0,
                    "viewport_height": 520.0,
                    "build_id": FAKE_BUILD_ID,
                    "build_id_hex": FAKE_BUILD_ID_HEX,
                    "nodes": nodes,
                },
            )
        if method == "StateApi.inspect":
            with self._lock:
                nodes = [
                    {"index": idx, "uid": int(item.get("uid", 0)), "children": [], "depth": 0, **item}
                    for idx, item in enumerate(self._nodes_payload)
                ]
            return self._ok(
                req_id,
                {
                    "engine": "gpui",
                    "build_id": FAKE_BUILD_ID,
                    "build_id_hex": FAKE_BUILD_ID_HEX,
                    "codemap_status": "none",
                    "symbolized": False,
                    "anomaly_count": 0,
                    "frame_seq": 7,
                    "viewport_width": 720.0,
                    "viewport_height": 520.0,
                    "nodes": nodes,
                },
            )
        if method == "StateApi.screenshot":
            if not self.enable_screenshot_api:
                return self._err(req_id, -32002, "screenshot unavailable")
            if params.get("window_label") == "missing":
                return self._err(req_id, ERR_WINDOW_NOT_FOUND, "window not found")
            return self._ok(req_id, {"png_base64": base64.b64encode(TINY_PNG).decode("ascii")})
        if method == "StateApi.trace":
            return self._ok(req_id, {"frames": [{"png_base64": base64.b64encode(TINY_PNG).decode("ascii")}]})
        if method == "ControlApi.record_export":
            target = Path(str(params["path"]))
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(b"fake-media-bytes")
            return self._ok(req_id, {"ok": True, "path": str(target)})
        if method.startswith("ControlApi."):
            return self._handle_control_cmd(req_id, method[len("ControlApi.") :], params)
        return self._err(req_id, -32601, f"Method not found: {method}")

    def _handle_control_cmd(self, req_id: Any, cmd_type: str, params: dict[str, Any]) -> dict[str, Any]:
        sync = dict(params.get("sync") or {})
        payload = {"type": cmd_type, **{k: v for k, v in params.items() if k != "sync"}}
        with self._lock:
            self._commands.append((payload, sync))
            if cmd_type == "bad_command":
                return self._err(req_id, -32601, "unknown command")
            if cmd_type == "server_boom":
                return self._err(req_id, -32603, "internal error")
            if cmd_type == "close_window" and params.get("label") == "settings":
                self._nodes_payload = [
                    n
                    for n in self._nodes_payload
                    if n.get("window_label") != "settings"
                    and not str(n.get("node_id", "")).startswith("page:Settings#")
                ]
            if cmd_type == "inject_input":
                ev = params.get("event", {})
                if isinstance(ev, dict) and ev.get("action") == "key_up":
                    self._apply_key_up_locked(str(ev.get("key", "")))
        return self._ok(
            req_id,
            {"ok": True, "recorder": {"frame_count": 12, "click_count": 2, "event_count": 5, "duration_ms": 800}},
        )

    def _apply_key_up_locked(self, key: str) -> None:
        has_drawer = any(n.get("test_id") == "spark-action-drawer" for n in self._nodes_payload)
        has_drawer_mode = any(n.get("test_id") == "spark-drawer-mode" for n in self._nodes_payload)
        if key == "i" and has_drawer and has_drawer_mode:
            self._nodes_payload = [n for n in self._nodes_payload if n.get("test_id") != "spark-drawer-mode"]
        elif key == "escape" and has_drawer:
            if not has_drawer_mode:
                self._nodes_payload.append(
                    make_node(
                        "page:Home#13", "spark-drawer-mode", "Container", "NORMAL · j/k · 1-9", 540, 250, 120, 18
                    )
                )
            else:
                self._nodes_payload = [n for n in self._nodes_payload if n.get("node_id") not in DRAWER_NODE_IDS]
        elif key == "q" and has_drawer and has_drawer_mode:
            self._nodes_payload = [n for n in self._nodes_payload if n.get("node_id") not in DRAWER_NODE_IDS]

    @staticmethod
    def _ok(req_id: Any, value: dict[str, Any]) -> dict[str, Any]:
        return {"jsonrpc": "2.0", "id": req_id, "result": {"return": value}}

    @staticmethod
    def _err(req_id: Any, code: int, message: str) -> dict[str, Any]:
        return {"jsonrpc": "2.0", "id": req_id, "error": {"code": code, "message": message}}

    def __enter__(self) -> FakeDevToolsHarness:
        return self.start()

    def __exit__(self, *_exc: object) -> None:
        self.stop()
