"""Page object component for the Spark Action Drawer (`spark-action-drawer`)."""

from __future__ import annotations

from typing import TYPE_CHECKING

from spark_bdd import config

from .base_page import BasePage

if TYPE_CHECKING:
    from .spark_app import SparkAppDriver


class ActionDrawerView(BasePage):
    """Drives the launcher's contextual Action Drawer overlay."""

    def __init__(self, app: SparkAppDriver) -> None:
        super().__init__(app, window_label="main")

    def wait_open(self, *, timeout: float = config.UI_TIMEOUT) -> None:
        self.wait_for_node("spark-action-drawer", timeout=timeout)

    def wait_closed(self, *, timeout: float = config.UI_TIMEOUT) -> None:
        self.wait_until_gone("spark-action-drawer", timeout=timeout)

    def is_normal_mode(self) -> bool:
        return self.find_node("spark-drawer-mode") is not None

    def filter(self, text: str) -> None:
        self.wait_open()
        if self.is_normal_mode():
            self.press_key("i")
            self.wait_until_gone("spark-drawer-mode", timeout=5.0)
        self.type_into_field("spark-drawer-query", text, clear=True, input_id="spark-drawer-query")

    def enter_normal_mode(self) -> None:
        self.wait_open()
        if self.is_normal_mode():
            return
        self.press_key("escape")
        self.wait_for_node("spark-drawer-mode", timeout=5.0)

    def move_down(self, count: int = 1) -> None:
        key = "j" if self.is_normal_mode() else "down"
        for _ in range(max(1, count)):
            self.press_key(key)

    def move_up(self, count: int = 1) -> None:
        key = "k" if self.is_normal_mode() else "up"
        for _ in range(max(1, count)):
            self.press_key(key)

    def activate(self) -> None:
        self.press_key("enter")

    def require_min_actions(self, minimum: int) -> list[str]:
        actions = self.visible_actions()
        if len(actions) < minimum:
            raise AssertionError(f"Expected at least {minimum} drawer actions, saw {actions!r}")
        return actions

    def close(self) -> None:
        if self.find_node("spark-action-drawer") is None:
            return
        if self.is_normal_mode():
            self.press_key("q")
        else:
            self.press_key("escape")
            if self.find_node("spark-action-drawer") is not None:
                self.press_key("escape")
        self.wait_closed(timeout=5.0)

    def visible_actions(self) -> list[str]:
        visible = self.visible_nodes()
        rows = [node for node in visible if node.test_id == "spark-drawer-row"]
        rows.sort(key=lambda item: item.y)
        labels: list[str] = []
        for row in rows:
            if row.text and row.text.strip():
                labels.append(row.text.strip())
                continue
            inner = self.texts_inside(row, visible)
            # Filter out single-digit leap hint prefixes (`1`..`9`) when a label follows.
            non_hint = [txt for txt in inner if not (len(txt) == 1 and txt.isdigit())]
            chosen = non_hint[0] if non_hint else (inner[0] if inner else "")
            if chosen:
                labels.append(chosen)
        return labels
