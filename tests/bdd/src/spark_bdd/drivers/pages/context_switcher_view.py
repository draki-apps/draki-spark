"""Page object component for the v0.4 stacked Context Tool Switcher (`spark-mode-pills`)."""

from __future__ import annotations

import time
from typing import TYPE_CHECKING

from spark_bdd import config
from spark_bdd.devtools_client import LiveNode

from .base_page import BasePage

if TYPE_CHECKING:
    from .spark_app import SparkAppDriver


def _center_inside(node: LiveNode, box: LiveNode) -> bool:
    cx, cy = node.center
    return box.x - 1.0 <= cx <= box.x + box.width + 1.0 and box.y - 1.0 <= cy <= box.y + box.height + 1.0


class ContextSwitcherView(BasePage):
    """Inspects and drives the stacked context tool switcher (`Tab` / `Shift+Tab` / pills)."""

    def __init__(self, app: SparkAppDriver) -> None:
        super().__init__(app, window_label="main")

    def wait_stacked(self, *, timeout: float = config.UI_TIMEOUT) -> None:
        self.wait_for_node("spark-mode-pills", timeout=timeout)
        self.wait_for_node("spark-mode-stack", timeout=timeout)

    def pill_labels(self) -> list[str]:
        visible = self.visible_nodes()
        label_nodes = [
            node for node in visible if node.test_id == "spark-mode-pill-label" and node.text and node.text.strip()
        ]
        if label_nodes:
            label_nodes.sort(key=lambda item: (round(item.x, 1), round(item.y, 1)))
            return [node.text.strip() for node in label_nodes if node.text]
        pills = [node for node in visible if node.test_id == "spark-mode-pill"]
        pills.sort(key=lambda item: (round(item.x, 1), round(item.y, 1)))
        labels: list[str] = []
        for pill in pills:
            if pill.text and pill.text.strip():
                labels.append(pill.text.strip())
                continue
            inner = self.texts_inside(pill, visible)
            if inner:
                labels.append(inner[0])
        return labels

    def active_pill_label(self) -> str | None:
        visible = self.visible_nodes()
        stack = next((node for node in visible if node.test_id == "spark-mode-stack"), None)
        if stack is None:
            return None
        inside_labels = [
            node.text.strip()
            for node in visible
            if node.test_id == "spark-mode-pill-label"
            and node.text
            and node.text.strip()
            and _center_inside(node, stack)
        ]
        if inside_labels:
            return inside_labels[0]
        inner = self.texts_inside(stack, visible)
        return inner[0] if inner else None

    def tools_count_text(self) -> str | None:
        badge = self.find_node("spark-mode-count")
        if badge is None:
            return None
        if badge.text and badge.text.strip():
            return badge.text.strip()
        inner = self.texts_inside(badge)
        return " ".join(inner) if inner else None

    def click_pill(self, label: str) -> None:
        wanted = label.strip()
        if not wanted:
            raise ValueError("Context tool pill label must be non-empty")
        visible = self.visible_nodes()
        pills = [node for node in visible if node.test_id == "spark-mode-pill"]
        pills.sort(key=lambda item: (round(item.x, 1), round(item.y, 1)))
        exact_match: LiveNode | None = None
        substring_match: LiveNode | None = None
        for pill in pills:
            candidates = ([pill.text.strip()] if pill.text and pill.text.strip() else []) + self.texts_inside(
                pill, visible
            )
            if any(txt.casefold() == wanted.casefold() for txt in candidates):
                exact_match = pill
                break
            if substring_match is None and any(wanted.casefold() in txt.casefold() for txt in candidates):
                substring_match = pill
        target = exact_match or substring_match
        if target is None:
            raise AssertionError(f"No visible spark-mode-pill matching {label!r}; saw {self.pill_labels()!r}")
        self.click_node_center(target)

    def click_cycle_button(self) -> None:
        self.click_test_id("spark-mode-cycle-btn")

    def wait_tools(self, expected: list[str], *, timeout: float = config.UI_TIMEOUT) -> list[str]:
        wanted = [item.strip() for item in expected if item.strip()]
        self.wait_stacked(timeout=timeout)
        deadline = time.monotonic() + timeout
        last: list[str] = []
        while time.monotonic() < deadline:
            last = self.pill_labels()
            if last == wanted:
                return last
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Expected stacked context tools {wanted!r}, saw {last!r}")

    def wait_active_tool(self, expected: str, *, timeout: float = config.UI_TIMEOUT) -> str:
        wanted = expected.strip()
        self.wait_stacked(timeout=timeout)
        deadline = time.monotonic() + timeout
        last_stack: str | None = None
        last_trigger: str | None = None
        while time.monotonic() < deadline:
            last_stack = self.active_pill_label()
            last_trigger = self.app.launcher.trigger_pill_text()
            if (
                last_stack is not None
                and wanted in last_stack
                and last_trigger is not None
                and wanted in last_trigger
            ):
                return last_stack
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(
            f"Expected active stacked context tool {wanted!r}, saw stack={last_stack!r}, trigger={last_trigger!r}"
        )
