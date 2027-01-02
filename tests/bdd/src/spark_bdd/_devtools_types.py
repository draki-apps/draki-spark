"""Typed wire DTOs and JSON-RPC error types for Draki v0.3.0 DevTools."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any

ERR_WINDOW_NOT_FOUND = -32001
ERR_SCREENSHOT_UNAVAILABLE = -32002
ERR_EXPORT_FAILED = -32003
ERR_CODEMAP_ERROR = -32004
ERR_CODEMAP_MISMATCH = -32005


class DevToolsError(RuntimeError):
    """Base error raised when a DevTools transport or JSON-RPC method fails."""

    def __init__(self, message: str, *, code: int | None = None) -> None:
        super().__init__(message)
        self.code = code


class DevToolsWindowNotFoundError(DevToolsError):
    """Raised when a requested window label does not exist (JSON-RPC -32001)."""


class DevToolsExportError(DevToolsError):
    """Raised when file export is blocked or fails confinement checks (JSON-RPC -32003)."""


class DevToolsCodeMapError(DevToolsError):
    """Raised when strict CodeMap loading or validation fails (JSON-RPC -32004)."""


class DevToolsCodeMapMismatchError(DevToolsCodeMapError):
    """Raised when a CodeMap build_id does not match the running binary (JSON-RPC -32005)."""


@dataclass(frozen=True)
class LiveNode:
    """One live rendered UI element reported by `StateApi.nodes`."""

    node_id: str
    test_id: str | None
    tag: str | None
    text: str | None
    x: float
    y: float
    width: float
    height: float
    window_label: str = "main"
    uid: int = 0
    loop_key: str | None = None
    parent_idx: int | None = None
    clip_children: bool = False

    @property
    def center(self) -> tuple[float, float]:
        return (self.x + self.width / 2.0, self.y + self.height / 2.0)

    @property
    def is_visible(self) -> bool:
        return self.width > 0.5 and self.height > 0.5


@dataclass(frozen=True)
class LiveNodesResponse:
    """Atomic per-frame snapshot returned by `StateApi.nodes`."""

    frame_seq: int
    viewport_width: float
    viewport_height: float
    nodes: list[LiveNode]
    build_id: int = 0
    build_id_hex: str = "0000000000000000"


@dataclass(frozen=True)
class LiveWindow:
    """Live metadata for one registered window returned by `StateApi.windows`."""

    label: str
    title: str
    route: str
    visible: bool
    focused: bool
    viewport_width: float
    viewport_height: float
    frame_seq: int
    page_state_debug: str = ""


@dataclass(frozen=True)
class SourceLocation:
    file: str
    line: int
    col: int | None = None


@dataclass(frozen=True)
class LayoutAnomaly:
    clipped: bool = False
    overflow_x: float = 0.0
    overflow_y: float = 0.0
    zero_size: bool = False

    @property
    def has_any(self) -> bool:
        return self.clipped or self.zero_size or self.overflow_x > 0.0 or self.overflow_y > 0.0


@dataclass(frozen=True)
class InspectNode:
    index: int
    uid: int
    loop_key: str | None
    parent_idx: int | None
    children: list[int]
    depth: int
    node_id: str
    test_id: str | None
    scope: str | None
    tag: str | None
    text: str | None
    window_label: str
    x: float
    y: float
    width: float
    height: float
    clip_children: bool = False
    source: SourceLocation | None = None
    component_stack: tuple[str, ...] = ()
    class_name: str | None = None
    props: dict[str, str] | None = None
    anomalies: LayoutAnomaly = LayoutAnomaly()


@dataclass(frozen=True)
class InspectResponse:
    engine: str
    build_id: int
    build_id_hex: str
    codemap_status: str
    codemap_error: str | None
    symbolized: bool
    anomaly_count: int
    frame_seq: int
    viewport_width: float
    viewport_height: float
    nodes: list[InspectNode]

    def anomalous_nodes(self) -> list[InspectNode]:
        return [node for node in self.nodes if node.anomalies.has_any]


def parse_window_label(raw: dict[str, Any]) -> str:
    explicit = raw.get("window_label")
    if isinstance(explicit, str) and explicit.strip():
        return explicit.strip()
    if str(raw.get("node_id", "")).startswith("page:Settings#"):
        return "settings"
    return "main"


def parse_live_nodes_response(data: dict[str, Any]) -> LiveNodesResponse:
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
            window_label=parse_window_label(item),
            uid=int(item.get("uid", 0)),
            loop_key=item.get("loop_key"),
            parent_idx=int(item["parent_idx"]) if item.get("parent_idx") is not None else None,
            clip_children=bool(item.get("clip_children", False)),
        )
        for item in data.get("nodes", [])
    ]
    build_id = int(data.get("build_id", 0))
    build_id_hex = str(data.get("build_id_hex") or f"{build_id:016x}")
    return LiveNodesResponse(
        frame_seq=int(data.get("frame_seq", 0)),
        viewport_width=float(data.get("viewport_width", 0.0)),
        viewport_height=float(data.get("viewport_height", 0.0)),
        nodes=parsed,
        build_id=build_id,
        build_id_hex=build_id_hex,
    )


def parse_live_windows(data: Any) -> list[LiveWindow]:
    raw_windows = data.get("windows", []) if isinstance(data, dict) else data
    return [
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
        for item in raw_windows
    ]
