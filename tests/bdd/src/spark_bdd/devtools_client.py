"""Typed JSON-RPC 2.0 (IPC / TCP) client for the embedded Draki v0.3.0 DevTools server."""

from __future__ import annotations

import base64
from pathlib import Path
from typing import Any

from ._devtools_codemap import parse_inspect_response, symbolize_inspect_response
from ._devtools_transport import JsonRpcTransport, normalize_windows_pipe_name
from ._devtools_types import (
    ERR_CODEMAP_ERROR,
    ERR_CODEMAP_MISMATCH,
    ERR_EXPORT_FAILED,
    ERR_SCREENSHOT_UNAVAILABLE,
    ERR_WINDOW_NOT_FOUND,
    DevToolsCodeMapError,
    DevToolsCodeMapMismatchError,
    DevToolsError,
    DevToolsExportError,
    DevToolsWindowNotFoundError,
    InspectNode,
    InspectResponse,
    LayoutAnomaly,
    LiveNode,
    LiveNodesResponse,
    LiveWindow,
    SourceLocation,
    parse_live_nodes_response,
    parse_live_windows,
)

__all__ = [
    "ERR_CODEMAP_ERROR",
    "ERR_CODEMAP_MISMATCH",
    "ERR_EXPORT_FAILED",
    "ERR_SCREENSHOT_UNAVAILABLE",
    "ERR_WINDOW_NOT_FOUND",
    "DevToolsClient",
    "DevToolsCodeMapError",
    "DevToolsCodeMapMismatchError",
    "DevToolsError",
    "DevToolsExportError",
    "DevToolsWindowNotFoundError",
    "InspectNode",
    "InspectResponse",
    "LayoutAnomaly",
    "LiveNode",
    "LiveNodesResponse",
    "LiveWindow",
    "SourceLocation",
    "normalize_windows_pipe_name",
    "symbolize_inspect_response",
]


class DevToolsClient:
    """High-level `StateApi.*` and `ControlApi.*` client over local IPC (`ipc://`) or TCP (`tcp://`)."""

    def __init__(self, endpoint: str, *, timeout: float = 5.0) -> None:
        self._transport = JsonRpcTransport(endpoint, timeout=timeout)

    @property
    def endpoint(self) -> str:
        return self._transport.endpoint

    @property
    def timeout(self) -> float:
        return self._transport.timeout

    def __enter__(self) -> DevToolsClient:
        return self

    def __exit__(self, *_exc: object) -> None:
        self.close()

    def close(self) -> None:
        self._transport.close()

    def rpc(
        self,
        method: str,
        params: dict[str, Any] | None = None,
        *,
        timeout: float | None = None,
    ) -> Any:
        return self._transport.call(method, params, timeout=timeout)

    def health(self) -> dict[str, Any]:
        return dict(self.rpc("StateApi.health"))

    def snapshot(self) -> dict[str, Any]:
        return dict(self.rpc("StateApi.snapshot"))

    def diagnostics(self) -> dict[str, Any]:
        return dict(self.rpc("StateApi.diagnostics"))

    def windows(self) -> list[LiveWindow]:
        return parse_live_windows(self.rpc("StateApi.windows"))

    def nodes(self, *, window_label: str | None = None) -> LiveNodesResponse:
        params: dict[str, Any] = {"window_label": window_label} if window_label is not None else {}
        return parse_live_nodes_response(self.rpc("StateApi.nodes", params))

    def inspect(self, *, window_label: str | None = None, strict: bool = False) -> InspectResponse:
        params: dict[str, Any] = {}
        if window_label is not None:
            params["window_label"] = window_label
        if strict:
            params["strict"] = True
        return parse_inspect_response(self.rpc("StateApi.inspect", params))

    def screenshot(self, path: Path, *, window: str | None = None) -> Path:
        """Fetch an inline PNG capture via `StateApi.screenshot` and write it to `path`."""
        params: dict[str, Any] = {"inline_base64": True}
        if window:
            params["window_label"] = window
        res = self.rpc("StateApi.screenshot", params, timeout=max(self.timeout, 15.0))
        if not isinstance(res, dict):
            raise DevToolsError(f"Unexpected screenshot RPC result: {res!r}")
        if res.get("png_base64"):
            png_bytes = base64.b64decode(res["png_base64"])
        elif res.get("path"):
            png_bytes = Path(str(res["path"])).read_bytes()
        else:
            raise DevToolsError(f"Screenshot RPC returned neither png_base64 nor path: {res!r}")
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(png_bytes)
        return path

    def command(
        self,
        payload: dict[str, Any],
        *,
        await_frame: bool = False,
        timeout_ms: int = 2000,
    ) -> dict[str, Any]:
        """Invoke `ControlApi.<type>`, optionally waiting for the next painted frame."""
        cmd_type = payload.get("type")
        if not isinstance(cmd_type, str) or not cmd_type:
            raise DevToolsError(f"Missing command type in payload: {payload!r}")
        params = {k: v for k, v in payload.items() if k not in ("type", "await_frame", "timeout_ms")}
        eff_await = bool(await_frame or payload.get("await_frame", False))
        if eff_await:
            params["sync"] = {"await_frame": True, "timeout_ms": int(timeout_ms)}
        req_timeout = max(self.timeout, int(timeout_ms) / 1000.0 + 3.0) if eff_await else self.timeout
        return dict(self.rpc(f"ControlApi.{cmd_type}", params, timeout=req_timeout))

    def focus_window(self, label: str, *, await_frame: bool = True, timeout_ms: int = 2000) -> dict[str, Any]:
        return self.command(
            {"type": "focus_window", "label": label}, await_frame=await_frame, timeout_ms=timeout_ms
        )

    def close_window(self, label: str, *, await_frame: bool = True, timeout_ms: int = 2000) -> dict[str, Any]:
        return self.command(
            {"type": "close_window", "label": label}, await_frame=await_frame, timeout_ms=timeout_ms
        )

    def focus_input(
        self,
        input_id: str,
        *,
        window_label: str | None = None,
        await_frame: bool = True,
        timeout_ms: int = 2000,
    ) -> dict[str, Any]:
        payload: dict[str, Any] = {"type": "focus_input", "id": input_id}
        if window_label:
            payload["window_label"] = window_label
        return self.command(payload, await_frame=await_frame, timeout_ms=timeout_ms)

    def click_node(
        self,
        test_id: str,
        *,
        button: str = "left",
        window_label: str | None = None,
        await_frame: bool = True,
        timeout_ms: int = 2000,
    ) -> dict[str, Any]:
        payload: dict[str, Any] = {"type": "click_node", "test_id": test_id, "button": button}
        if window_label:
            payload["window_label"] = window_label
        return self.command(payload, await_frame=await_frame, timeout_ms=timeout_ms)

    def type_into(
        self,
        test_id: str,
        text: str,
        *,
        clear: bool = True,
        window_label: str | None = None,
        await_frame: bool = True,
        timeout_ms: int = 2000,
    ) -> dict[str, Any]:
        payload: dict[str, Any] = {"type": "type_into", "test_id": test_id, "text": text, "clear": clear}
        if window_label:
            payload["window_label"] = window_label
        return self.command(payload, await_frame=await_frame, timeout_ms=timeout_ms)

    def inject_input(
        self,
        event: dict[str, Any],
        *,
        window_label: str | None = None,
        test_id: str | None = None,
        await_frame: bool = False,
        timeout_ms: int = 2000,
    ) -> dict[str, Any]:
        payload: dict[str, Any] = {"type": "inject_input", "event": event}
        if window_label:
            payload["window_label"] = window_label
        if test_id:
            payload["test_id"] = test_id
        return self.command(payload, await_frame=await_frame, timeout_ms=timeout_ms)

    def press_key(
        self,
        key: str,
        *,
        modifiers: list[str] | None = None,
        window_label: str | None = None,
        await_frame: bool = True,
        timeout_ms: int = 2000,
    ) -> dict[str, Any]:
        mods = list(modifiers or [])
        self.inject_input({"action": "key_down", "key": key, "modifiers": mods}, window_label=window_label)
        return self.inject_input(
            {"action": "key_up", "key": key, "modifiers": mods},
            window_label=window_label,
            await_frame=await_frame,
            timeout_ms=timeout_ms,
        )

    def insert_text(
        self,
        text: str,
        *,
        window_label: str | None = None,
        await_frame: bool = True,
        timeout_ms: int = 2000,
    ) -> dict[str, Any]:
        return self.inject_input(
            {"action": "insert_text", "text": text},
            window_label=window_label,
            await_frame=await_frame,
            timeout_ms=timeout_ms,
        )

    def trace(self) -> dict[str, Any]:
        return dict(self.rpc("StateApi.trace", timeout=max(self.timeout, 15.0)))

    def export_recording(
        self,
        *,
        fmt: str,
        path: Path,
        draw_cursor: bool = True,
        timeout: float = 60.0,
    ) -> dict[str, Any]:
        return dict(
            self.rpc(
                "ControlApi.record_export",
                {"format": fmt, "path": str(path), "draw_cursor": draw_cursor},
                timeout=timeout,
            )
        )
