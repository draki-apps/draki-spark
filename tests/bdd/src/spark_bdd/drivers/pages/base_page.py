"""Shared base page object encapsulating multi-window node queries and DevTools input."""

from __future__ import annotations

import time
from typing import TYPE_CHECKING

import requests

from spark_bdd import config
from spark_bdd.devtools_client import DevToolsClient, LiveNode
from spark_bdd.platform_backend import PlatformBackend, normalize_modifiers

if TYPE_CHECKING:
    from .spark_app import SparkAppDriver

_GPUI_NAMED_KEYS = frozenset(
    {
        "tab",
        "left",
        "right",
        "up",
        "down",
        "enter",
        "return",
        "escape",
        "esc",
        "backspace",
        "delete",
        "home",
        "end",
        "space",
        "pageup",
        "pagedown",
    }
)


def _safe_text_chunks(text: str) -> list[str]:
    """Split strings whose trimmed form matches a GPUI named key (e.g. `tab `, `left`)."""
    if len(text) > 1 and text.strip().lower() in _GPUI_NAMED_KEYS:
        return [text[:1], text[1:]]
    return [text]


class BasePage:
    """Window-scoped base class for Spark GPUI page objects and view components."""

    def __init__(self, app: SparkAppDriver, *, window_label: str = "main") -> None:
        self.app = app
        self.window_label = window_label

    @property
    def client(self) -> DevToolsClient:
        if self.app.client is None:
            raise AssertionError("SparkAppDriver DevTools client is not connected")
        return self.app.client

    @property
    def platform(self) -> PlatformBackend:
        return self.app.platform

    def nodes(self, *, all_windows: bool = False) -> list[LiveNode]:
        raw = self.app.nodes()
        if all_windows:
            return raw
        return [node for node in raw if node.window_label == self.window_label]

    def visible_nodes(self, *, all_windows: bool = False) -> list[LiveNode]:
        return [node for node in self.nodes(all_windows=all_windows) if node.is_visible]

    def find_node(self, test_id: str, *, all_windows: bool = False) -> LiveNode | None:
        return next(
            (node for node in self.visible_nodes(all_windows=all_windows) if node.test_id == test_id),
            None,
        )

    def wait_for_node(
        self,
        test_id: str,
        *,
        timeout: float = config.UI_TIMEOUT,
        all_windows: bool = False,
    ) -> LiveNode:
        deadline = time.monotonic() + timeout
        seen: list[str] = []
        while time.monotonic() < deadline:
            current = self.visible_nodes(all_windows=all_windows)
            match = next((node for node in current if node.test_id == test_id), None)
            if match is not None:
                return match
            seen = sorted({node.test_id for node in current if node.test_id})
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(
            f"[{self.window_label}] data-testid={test_id!r} not visible within {timeout:.1f}s. Saw {seen}"
        )

    def wait_until_gone(
        self,
        test_id: str,
        *,
        timeout: float = config.UI_TIMEOUT,
        all_windows: bool = False,
    ) -> None:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if self.find_node(test_id, all_windows=all_windows) is None:
                return
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"[{self.window_label}] data-testid={test_id!r} stayed visible for {timeout:.1f}s")

    def wait_for_text(
        self,
        text: str,
        *,
        timeout: float = config.UI_TIMEOUT,
        all_windows: bool = False,
    ) -> LiveNode:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            match = next(
                (node for node in self.visible_nodes(all_windows=all_windows) if node.text and text in node.text),
                None,
            )
            if match is not None:
                return match
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"[{self.window_label}] visible text {text!r} did not appear within {timeout:.1f}s")

    def wait_until_text_gone(
        self,
        text: str,
        *,
        timeout: float = 5.0,
        all_windows: bool = False,
    ) -> None:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            present = any(node.text and text in node.text for node in self.visible_nodes(all_windows=all_windows))
            if not present:
                return
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"[{self.window_label}] visible text {text!r} stayed visible for {timeout:.1f}s")

    def click_test_id(
        self,
        test_id: str,
        *,
        button: str = "left",
        timeout: float = config.UI_TIMEOUT,
    ) -> LiveNode:
        node = self.wait_for_node(test_id, timeout=timeout)
        try:
            self.client.click_node(
                test_id,
                button=button,
                window_label=self.window_label,
                await_frame=True,
            )
        except requests.HTTPError:
            btn_idx = {"left": 1, "middle": 2, "right": 3}.get(button, 1)
            self.click_node_center(node, button=btn_idx)
        return node

    def click_node_center(self, node: LiveNode, *, button: int = 1) -> None:
        win = self.app.window_geometry(node.window_label or self.window_label)
        x_pos, y_pos = node.center
        self.platform.click(
            x_pos,
            y_pos,
            button=button,
            win=win,
            client=self.client,
            window_label=node.window_label or self.window_label,
        )

    def insert_safe_text(self, text: str) -> None:
        for chunk in _safe_text_chunks(text):
            self.client.insert_text(chunk, window_label=self.window_label, await_frame=True)

    def type_into_field(
        self,
        test_id: str,
        text: str,
        *,
        clear: bool = True,
        input_id: str | None = None,
    ) -> None:
        chunks = _safe_text_chunks(text) if text else [""]
        try:
            self.client.type_into(
                test_id,
                chunks[0],
                clear=clear,
                window_label=self.window_label,
                await_frame=True,
            )
            for rest in chunks[1:]:
                self.client.insert_text(rest, window_label=self.window_label, await_frame=True)
            return
        except requests.HTTPError:
            pass
        if input_id:
            try:
                self.client.focus_input(input_id, window_label=self.window_label, await_frame=True)
            except requests.HTTPError:
                self.click_test_id(test_id)
        else:
            self.click_test_id(test_id)
        if clear:
            self.press_shortcut(self.platform.select_all_combo)
            self.press_key("backspace")
        if text:
            self.insert_safe_text(text)

    def press_key(self, key: str, *, modifiers: list[str] | None = None) -> None:
        mods = normalize_modifiers(list(modifiers or []), platform_name=self.platform.platform_name)
        self.client.press_key(key, modifiers=mods, window_label=self.window_label, await_frame=True)

    def press_shortcut(self, combo: str) -> None:
        self.platform.press_key(combo, client=self.client, window_label=self.window_label)

    def texts_inside(
        self,
        bounds_node: LiveNode,
        candidates: list[LiveNode] | None = None,
    ) -> list[str]:
        """Collect visible non-empty text labels whose center lies within `bounds_node`."""
        pool = candidates if candidates is not None else self.visible_nodes()
        x0 = bounds_node.x - 1.0
        y0 = bounds_node.y - 1.0
        x1 = bounds_node.x + bounds_node.width + 1.0
        y1 = bounds_node.y + bounds_node.height + 1.0
        hits: list[LiveNode] = []
        for node in pool:
            if not node.text or not node.text.strip():
                continue
            cx, cy = node.center
            if x0 <= cx <= x1 and y0 <= cy <= y1:
                hits.append(node)
        hits.sort(key=lambda item: (round(item.y, 1), round(item.x, 1)))
        return [item.text.strip() for item in hits if item.text]
