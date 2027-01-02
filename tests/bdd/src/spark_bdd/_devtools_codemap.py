"""`StateApi.inspect` parsing and offline sidecar `.draki-codemap.json` symbolization."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

from ._devtools_types import (
    ERR_CODEMAP_ERROR,
    ERR_CODEMAP_MISMATCH,
    DevToolsCodeMapError,
    DevToolsCodeMapMismatchError,
    InspectNode,
    InspectResponse,
    LayoutAnomaly,
    SourceLocation,
    parse_window_label,
)


def _parse_source_location(raw: Any) -> SourceLocation | None:
    if not isinstance(raw, dict) or not raw.get("file") or raw.get("line") is None:
        return None
    col = raw.get("col")
    return SourceLocation(
        file=str(raw["file"]),
        line=int(raw["line"]),
        col=int(col) if col is not None else None,
    )


def _parse_anomaly(raw: Any) -> LayoutAnomaly:
    if not isinstance(raw, dict):
        return LayoutAnomaly()
    return LayoutAnomaly(
        clipped=bool(raw.get("clipped", False)),
        overflow_x=float(raw.get("overflow_x", 0.0)),
        overflow_y=float(raw.get("overflow_y", 0.0)),
        zero_size=bool(raw.get("zero_size", False)),
    )


def parse_inspect_response(data: dict[str, Any]) -> InspectResponse:
    nodes: list[InspectNode] = []
    for item in data.get("nodes", []):
        props_raw = item.get("props")
        nodes.append(
            InspectNode(
                index=int(item.get("index", len(nodes))),
                uid=int(item.get("uid", 0)),
                loop_key=item.get("loop_key"),
                parent_idx=int(item["parent_idx"]) if item.get("parent_idx") is not None else None,
                children=[int(c) for c in item.get("children", [])],
                depth=int(item.get("depth", 0)),
                node_id=str(item.get("node_id", "")),
                test_id=item.get("test_id"),
                scope=item.get("scope"),
                tag=item.get("tag"),
                text=item.get("text"),
                window_label=parse_window_label(item),
                x=float(item.get("x", 0.0)),
                y=float(item.get("y", 0.0)),
                width=float(item.get("width", 0.0)),
                height=float(item.get("height", 0.0)),
                clip_children=bool(item.get("clip_children", False)),
                source=_parse_source_location(item.get("source")),
                component_stack=tuple(str(s) for s in item.get("component_stack", [])),
                class_name=item.get("class_name"),
                props={str(k): str(v) for k, v in props_raw.items()} if isinstance(props_raw, dict) else None,
                anomalies=_parse_anomaly(item.get("anomalies")),
            )
        )
    build_id = int(data.get("build_id", 0))
    build_id_hex = str(data.get("build_id_hex") or f"{build_id:016x}")
    anomaly_count = int(data.get("anomaly_count", sum(1 for n in nodes if n.anomalies.has_any)))
    return InspectResponse(
        engine=str(data.get("engine") or ""),
        build_id=build_id,
        build_id_hex=build_id_hex,
        codemap_status=str(data.get("codemap_status") or "none"),
        codemap_error=data.get("codemap_error"),
        symbolized=bool(data.get("symbolized", False)),
        anomaly_count=anomaly_count,
        frame_seq=int(data.get("frame_seq", 0)),
        viewport_width=float(data.get("viewport_width", 0.0)),
        viewport_height=float(data.get("viewport_height", 0.0)),
        nodes=nodes,
    )


def _normalize_build_id_hex(raw: Any) -> str:
    if isinstance(raw, int):
        return f"{raw:016x}"
    text = str(raw or "").strip().lower()
    if text.startswith("0x"):
        text = text[2:]
    return text.zfill(16) if text else ""


def symbolize_inspect_response(
    inspect: InspectResponse,
    codemap: dict[str, Any] | Path | str,
    *,
    strict: bool = False,
) -> InspectResponse:
    """Offline-symbolize a `StateApi.inspect` snapshot using a sidecar `.draki-codemap.json`."""
    cm_data = (
        json.loads(Path(codemap).read_text(encoding="utf-8")) if isinstance(codemap, (str, Path)) else codemap
    )
    if not isinstance(cm_data, dict):
        msg = "CodeMap JSON root must be an object"
        if strict:
            raise DevToolsCodeMapError(msg, code=ERR_CODEMAP_ERROR)
        return _unsymbolized(inspect, status="error", error=msg)
    cm_hex = _normalize_build_id_hex(cm_data.get("buildId"))
    expected_hex = _normalize_build_id_hex(inspect.build_id_hex)
    if expected_hex and inspect.build_id != 0 and cm_hex != expected_hex:
        msg = f"CodeMap build_id mismatch: binary expects 0x{expected_hex}, sidecar has 0x{cm_hex or 'missing'}"
        if strict:
            raise DevToolsCodeMapMismatchError(msg, code=ERR_CODEMAP_MISMATCH)
        return _unsymbolized(inspect, status="build_id_mismatch", error=msg)
    by_uid = {
        int(entry["uid"]): entry
        for entry in cm_data.get("nodes", [])
        if isinstance(entry, dict) and entry.get("uid") is not None
    }
    enriched = [_merge_node(node, by_uid.get(node.uid)) for node in inspect.nodes]
    return InspectResponse(
        engine=inspect.engine or str(cm_data.get("engine") or ""),
        build_id=inspect.build_id,
        build_id_hex=inspect.build_id_hex,
        codemap_status="loaded",
        codemap_error=None,
        symbolized=True,
        anomaly_count=inspect.anomaly_count,
        frame_seq=inspect.frame_seq,
        viewport_width=inspect.viewport_width,
        viewport_height=inspect.viewport_height,
        nodes=enriched,
    )


def _unsymbolized(inspect: InspectResponse, *, status: str, error: str) -> InspectResponse:
    return InspectResponse(
        engine=inspect.engine,
        build_id=inspect.build_id,
        build_id_hex=inspect.build_id_hex,
        codemap_status=status,
        codemap_error=error,
        symbolized=False,
        anomaly_count=inspect.anomaly_count,
        frame_seq=inspect.frame_seq,
        viewport_width=inspect.viewport_width,
        viewport_height=inspect.viewport_height,
        nodes=list(inspect.nodes),
    )


def _merge_node(node: InspectNode, meta: dict[str, Any] | None) -> InspectNode:
    if meta is None:
        return node
    base_id = str(meta.get("id") or "")
    loop_key = (node.loop_key or "").strip()
    resolved_id = (f"{base_id}[{loop_key}]" if loop_key else base_id) if base_id else node.node_id
    stack = (
        tuple(str(s) for s in meta["componentStack"])
        if isinstance(meta.get("componentStack"), list)
        else node.component_stack
    )
    meta_props = meta.get("props")
    return InspectNode(
        index=node.index,
        uid=node.uid,
        loop_key=node.loop_key,
        parent_idx=node.parent_idx,
        children=list(node.children),
        depth=node.depth,
        node_id=resolved_id,
        test_id=node.test_id if node.test_id is not None else meta.get("testId"),
        scope=str(meta["scope"]) if meta.get("scope") else node.scope,
        tag=str(meta["tag"]) if meta.get("tag") is not None else node.tag,
        text=node.text,
        window_label=node.window_label,
        x=node.x,
        y=node.y,
        width=node.width,
        height=node.height,
        clip_children=bool(node.clip_children or meta.get("clipChildren", False)),
        source=_parse_source_location(meta.get("source")) or node.source,
        component_stack=stack,
        class_name=meta.get("className") if meta.get("className") is not None else node.class_name,
        props={str(k): str(v) for k, v in meta_props.items()} if isinstance(meta_props, dict) else node.props,
        anomalies=node.anomalies,
    )
