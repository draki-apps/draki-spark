"""Typed HTTP client for the embedded Draki DevTools server."""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
from typing import Any

import requests


@dataclass(frozen=True)
class LiveNode:
    node_id: str
    test_id: str | None
    tag: str | None
    text: str | None
    x: float
    y: float
    width: float
    height: float
    window_label: str | None = None

    @property
    def center(self) -> tuple[float, float]:
        return (self.x + self.width / 2.0, self.y + self.height / 2.0)

    @property
    def is_visible(self) -> bool:
        return self.width > 0.5 and self.height > 0.5


@dataclass(frozen=True)
class LiveNodesResponse:
    frame_seq: int
    viewport_width: float
    viewport_height: float
    nodes: list[LiveNode]


class DevToolsClient:
    """HTTP client talking to one running Draki app's DevTools server."""

    def __init__(self, base_url: str, *, timeout: float = 5.0) -> None:
        self.base_url = base_url.rstrip("/")
        self.timeout = timeout
        self._session = requests.Session()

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
                window_label=item.get("window_label")
                or ("settings" if str(item["node_id"]).startswith("page:Settings#") else "main"),
            )
            for item in data.get("nodes", [])
        ]
        return LiveNodesResponse(
            frame_seq=int(data.get("frame_seq", 0)),
            viewport_width=float(data.get("viewport_width", 0.0)),
            viewport_height=float(data.get("viewport_height", 0.0)),
            nodes=parsed,
        )

    def command(self, payload: dict[str, Any]) -> dict[str, Any]:
        resp = self._session.post(
            f"{self.base_url}/api/command",
            json=payload,
            timeout=self.timeout,
        )
        resp.raise_for_status()
        return resp.json()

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
