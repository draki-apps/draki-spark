"""Typed HTTP client for the embedded Draki v0.2.3 multi-window DevTools server."""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
from typing import Any

import requests


@dataclass(frozen=True)
class LiveNode:
    """One live rendered UI element reported by `GET /api/nodes`."""

    node_id: str
    test_id: str | None
    tag: str | None
    text: str | None
    x: float
    y: float
    width: float
    height: float
    window_label: str = "main"

    @property
    def center(self) -> tuple[float, float]:
        return (self.x + self.width / 2.0, self.y + self.height / 2.0)

    @property
    def is_visible(self) -> bool:
        return self.width > 0.5 and self.height > 0.5


@dataclass(frozen=True)
class LiveNodesResponse:
    """Atomic per-frame snapshot returned by `GET /api/nodes`."""

    frame_seq: int
    viewport_width: float
    viewport_height: float
    nodes: list[LiveNode]


@dataclass(frozen=True)
class LiveWindow:
    """Live metadata for one registered window returned by `GET /api/windows`."""

    label: str
    title: str
    route: str
    visible: bool
    focused: bool
    viewport_width: float
    viewport_height: float
    frame_seq: int
    page_state_debug: str = ""


def _parse_window_label(raw: dict[str, Any]) -> str:
    explicit = raw.get("window_label")
    if isinstance(explicit, str) and explicit.strip():
        return explicit.strip()
    if str(raw.get("node_id", "")).startswith("page:Settings#"):
        return "settings"
    return "main"


class DevToolsClient:
    """HTTP client talking to one running Draki app's DevTools server."""

    def __init__(self, base_url: str, *, timeout: float = 5.0) -> None:
        self.base_url = base_url.rstrip("/")
        self.timeout = timeout
        self._session = requests.Session()

    def __enter__(self) -> DevToolsClient:
        return self

    def __exit__(self, *_exc: object) -> None:
        self.close()

    def close(self) -> None:
        self._session.close()

    def health(self) -> dict[str, Any]:
        resp = self._session.get(f"{self.base_url}/api/health", timeout=self.timeout)
        resp.raise_for_status()
        return resp.json()

    def snapshot(self) -> dict[str, Any]:
        resp = self._session.get(f"{self.base_url}/api/snapshot", timeout=self.timeout)
        resp.raise_for_status()
        return resp.json()

    def windows(self) -> list[LiveWindow]:
        """Return every live window registered in the running Draki app."""
        resp = self._session.get(f"{self.base_url}/api/windows", timeout=self.timeout)
        resp.raise_for_status()
        data = resp.json()
        raw_windows = data.get("windows", []) if isinstance(data, dict) else data
        parsed: list[LiveWindow] = []
        for item in raw_windows:
            parsed.append(
                LiveWindow(
                    label=str(item.get("label") or "main"),
                    title=str(item.get("title") or ""),
                    route=str(item.get("route") or "/"),
                    visible=bool(item.get("visible", True)),
                    focused=bool(item.get("focused", False)),
                    viewport_width=float(item.get("viewport_width", 0.0)),
                    viewport_height=float(item.get("viewport_height", 0.0)),
                    frame_seq=int(item.get("frame_seq", 0)),
                    page_state_debug=str(item.get("page_state_debug") or ""),
                )
            )
        return parsed

    def nodes(self) -> LiveNodesResponse:
        resp = self._session.get(f"{self.base_url}/api/nodes", timeout=self.timeout)
        resp.raise_for_status()
        data = resp.json()
        parsed = [
            LiveNode(
                node_id=str(item["node_id"]),
                test_id=item.get("test_id"),
                tag=item.get("tag"),
                text=item.get("text"),
                x=float(item["x"]),
                y=float(item["y"]),
                width=float(item["width"]),
                height=float(item["height"]),
                window_label=_parse_window_label(item),
            )
            for item in data.get("nodes", [])
        ]
        return LiveNodesResponse(
            frame_seq=int(data.get("frame_seq", 0)),
            viewport_width=float(data.get("viewport_width", 0.0)),
            viewport_height=float(data.get("viewport_height", 0.0)),
            nodes=parsed,
        )

    def screenshot(self, path: Path, *, window: str | None = None) -> Path:
        """Fetch an on-demand PNG capture from `GET /api/screenshot` and save it to `path`."""
        params = {"window": window} if window else None
        resp = self._session.get(
            f"{self.base_url}/api/screenshot",
            params=params,
            timeout=max(self.timeout, 15.0),
        )
        resp.raise_for_status()
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(resp.content)
        return path

    def command(
        self,
        payload: dict[str, Any],
        *,
        await_frame: bool = False,
        timeout_ms: int = 2000,
    ) -> dict[str, Any]:
        """POST a `DevToolsCommand` payload, optionally waiting for the next painted frame."""
        params: dict[str, str] | None = None
        req_timeout = self.timeout
        if await_frame:
            params = {"await_frame": "true", "timeout_ms": str(int(timeout_ms))}
            req_timeout = max(self.timeout, timeout_ms / 1000.0 + 2.0)
        resp = self._session.post(
            f"{self.base_url}/api/command",
            params=params,
            json=payload,
            timeout=req_timeout,
        )
        resp.raise_for_status()
        return resp.json()

    def focus_window(
        self,
        label: str,
        *,
        await_frame: bool = True,
        timeout_ms: int = 2000,
    ) -> dict[str, Any]:
        return self.command(
            {"type": "focus_window", "label": label},
            await_frame=await_frame,
            timeout_ms=timeout_ms,
        )

    def close_window(
        self,
        label: str,
        *,
        await_frame: bool = True,
        timeout_ms: int = 2000,
    ) -> dict[str, Any]:
        return self.command(
            {"type": "close_window", "label": label},
            await_frame=await_frame,
            timeout_ms=timeout_ms,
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
        payload: dict[str, Any] = {
            "type": "click_node",
            "test_id": test_id,
            "button": button,
        }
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
        payload: dict[str, Any] = {
            "type": "type_into",
            "test_id": test_id,
            "text": text,
            "clear": clear,
        }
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
        """Dispatch a synthetic `key_down` + `key_up` pair via `inject_input`."""
        mods = list(modifiers or [])
        self.inject_input(
            {"action": "key_down", "key": key, "modifiers": mods},
            window_label=window_label,
            await_frame=False,
        )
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
        """Insert arbitrary UTF-8/CJK text via `inject_input` `insert_text`."""
        return self.inject_input(
            {"action": "insert_text", "text": text},
            window_label=window_label,
            await_frame=await_frame,
            timeout_ms=timeout_ms,
        )

    def trace(self) -> dict[str, Any]:
        resp = self._session.get(f"{self.base_url}/api/trace", timeout=max(self.timeout, 15.0))
        resp.raise_for_status()
        return resp.json()

    def export_recording(
        self,
        *,
        fmt: str,
        path: Path,
        draw_cursor: bool = True,
        timeout: float = 60.0,
    ) -> dict[str, Any]:
        resp = self._session.post(
            f"{self.base_url}/api/trace/export",
            json={
                "format": fmt,
                "path": str(path),
                "draw_cursor": draw_cursor,
            },
            timeout=timeout,
        )
        resp.raise_for_status()
        return resp.json()
