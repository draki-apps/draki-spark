"""Seed windows, tracked nodes, and fixture constants for `FakeDevToolsHarness`."""

from __future__ import annotations

from typing import Any

TINY_PNG = (
    b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01"
    b"\x08\x06\x00\x00\x00\x1f\x15\xc4\x89\x00\x00\x00\nIDATx\x9cc\x00\x01"
    b"\x00\x00\x05\x00\x01\r\n-\xb4\x00\x00\x00\x00IEND\xaeB`\x82"
)

FAKE_BUILD_ID = 0x0300_5041_524B_0001
FAKE_BUILD_ID_HEX = f"{FAKE_BUILD_ID:016x}"

DRAWER_NODE_IDS = frozenset(
    {"page:Home#12", "page:Home#13", "page:Home#13b", "page:Home#14", "page:Home#15", "page:Home#16"}
)


def make_node(
    node_id: str,
    test_id: str | None,
    tag: str,
    text: str | None,
    x: float,
    y: float,
    w: float,
    h: float,
    window: str | None = "main",
    *,
    uid: int = 0,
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
        "uid": uid,
    }
    if window is not None:
        raw["window_label"] = window
    return raw


def default_windows_payload() -> list[dict[str, Any]]:
    return [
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


def default_nodes_payload() -> list[dict[str, Any]]:
    return [
        make_node("page:Home#0", "spark-shell", "Container", None, 0, 0, 720, 520, window=None, uid=101),
        make_node("page:Home#1", "spark-query", "Input", "", 16, 14, 520, 34, uid=102),
        make_node("page:Home#2", "spark-trigger-pill", "Container", None, 16, 14, 72, 24),
        make_node("page:Home#3", "spark-trigger-pill-label", "Text", "Google", 24, 18, 50, 16),
        make_node("page:Home#4", "spark-result-title", "Text", "Search Google for rust", 40, 90, 240, 20),
        make_node("page:Home#5", "spark-result-title", "Text", "Dark Mode", 40, 130, 120, 20),
        make_node("page:Home#6", "spark-inline-toggle", "Container", None, 620, 130, 36, 20),
        make_node("page:Home#7", "spark-inline-choice", "Button", "High", 560, 90, 52, 20),
        make_node("page:Home#8", "spark-mark-chip-a", "Button", "'a docs", 100, 14, 60, 22),
        make_node("page:Home#9", "spark-mark-chip", "Button", "'z repo", 170, 14, 60, 22),
        make_node("page:Home#10", "spark-vim-mode", "Container", "NORMAL", 610, 14, 55, 20),
        make_node("page:Home#11", "spark-query-toggle", "Button", "Aa", 450, 14, 32, 22),
        make_node("page:Home#12", "spark-action-drawer", "Container", None, 380, 240, 320, 220),
        make_node("page:Home#13", "spark-drawer-mode", "Container", "NORMAL · j/k · 1-9", 540, 250, 120, 18),
        make_node("page:Home#13b", "spark-drawer-query", "Input", "", 392, 278, 280, 26),
        make_node("page:Home#14", "spark-drawer-row", "Button", None, 392, 310, 280, 28),
        make_node("page:Home#15", None, "Text", "1", 398, 316, 14, 16),
        make_node("page:Home#16", None, "Text", "Reveal in Finder", 420, 316, 120, 16),
        make_node("page:Home#17", "spark-preview-pane", "Container", None, 270, 60, 447, 420),
        make_node("page:Home#18", "spark-preview-body", "ScrollArea", None, 272, 110, 443, 360),
        make_node("page:Home#19", "spark-preview-leap", "Container", "T", 280, 120, 16, 16),
        make_node("page:Home#20", None, "Text", "Cargo.toml", 310, 120, 110, 16),
        make_node("page:Home#21", "spark-grep-highlight", "Container", "needle_match", 310, 160, 90, 16),
        make_node("page:Home#22", None, "Image", None, 290, 200, 200, 120),
        make_node("page:Settings#0", "spark-settings-overlay", "Container", None, 0, 0, 680, 540, window=None),
        make_node(
            "page:Settings#1", "spark-tab-permissions", "Button", "Permissions", 20, 140, 110, 28, "settings"
        ),
        make_node("page:Settings#2", None, "Text", "Accessibility", 180, 180, 120, 20, "settings"),
        make_node("page:Settings#3", None, "Text", "Granted", 540, 180, 64, 20, "settings"),
        make_node("page:Settings#4", "spark-tab-sync", "Button", "Sync", 20, 210, 110, 28, "settings"),
        make_node("page:Settings#4a", "webdav-url", "Input", "", 180, 120, 420, 30, "settings"),
        make_node("page:Settings#4b", "webdav-user", "Input", "", 180, 180, 200, 30, "settings"),
        make_node(
            "page:Settings#4c",
            "webdav-path",
            "Input",
            "spark/spark-config.json",
            180,
            240,
            420,
            30,
            "settings",
        ),
        make_node("page:Settings#5", None, "Text", "Save", 180, 420, 60, 26, "settings"),
        make_node("page:Settings#6", None, "Text", "Push Now", 260, 420, 80, 26, "settings"),
        make_node("page:Settings#7", None, "Text", "Pull & Restore", 360, 420, 96, 26, "settings"),
        make_node("page:Settings#8", "spark-tab-general", "Button", "General", 20, 80, 110, 28, "settings"),
        make_node("page:Settings#9", "spark-theme-dark", "Button", "Dark", 420, 110, 64, 26, "settings"),
        make_node("page:Settings#10", "spark-lang-zh", "Button", "简体中文", 500, 160, 72, 26, "settings"),
    ]
