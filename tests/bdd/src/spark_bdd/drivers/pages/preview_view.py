"""Page object component for the Spark split Preview Pane (`spark-preview-pane`)."""

from __future__ import annotations

from typing import TYPE_CHECKING

from spark_bdd import config
from spark_bdd.devtools_client import LiveNode

from .base_page import BasePage

if TYPE_CHECKING:
    from .spark_app import SparkAppDriver


class PreviewPaneView(BasePage):
    """Inspects and interacts with the launcher's split preview pane."""

    def __init__(self, app: SparkAppDriver) -> None:
        super().__init__(app, window_label="main")

    def wait_visible(self, *, timeout: float = config.UI_TIMEOUT) -> None:
        self.wait_for_node("spark-preview-pane", timeout=timeout)

    def wait_hidden(self, *, timeout: float = config.UI_TIMEOUT) -> None:
        self.wait_until_gone("spark-preview-pane", timeout=timeout)

    def _pane_nodes(self) -> list[LiveNode]:
        pane = self.find_node("spark-preview-pane")
        if pane is None:
            return []
        x0 = pane.x - 1.0
        y0 = pane.y - 1.0
        x1 = pane.x + pane.width + 1.0
        y1 = pane.y + pane.height + 1.0
        result: list[LiveNode] = []
        for node in self.visible_nodes():
            cx, cy = node.center
            if x0 <= cx <= x1 and y0 <= cy <= y1:
                result.append(node)
        return result

    def has_text(self, text: str) -> bool:
        return any(node.text and text in node.text for node in self._pane_nodes())

    def has_image(self) -> bool:
        for node in self._pane_nodes():
            tag = (node.tag or "").lower()
            if (tag in {"image", "img"} or node.test_id == "spark-preview-image") and (
                node.width > 1.0 and node.height > 1.0
            ):
                return True
        return False

    def highlighted_grep_lines(self) -> list[str]:
        pane_nodes = self._pane_nodes()
        highlights = [node for node in pane_nodes if node.test_id == "spark-grep-highlight"]
        highlights.sort(key=lambda item: (round(item.y, 1), round(item.x, 1)))
        lines: list[str] = []
        for node in highlights:
            if node.text and node.text.strip():
                lines.append(node.text.strip())
                continue
            inner = self.texts_inside(node, pane_nodes)
            if inner:
                lines.append("".join(inner))
        return lines

    def directory_entries(self) -> list[str]:
        body = self.find_node("spark-preview-body") or self.find_node("spark-preview-pane")
        if body is None:
            return []
        pane_nodes = self._pane_nodes()
        leap_boxes = [node for node in pane_nodes if node.test_id == "spark-preview-leap"]
        rows_by_y: dict[int, list[LiveNode]] = {}
        x0, y0 = body.x - 1.0, body.y - 1.0
        x1, y1 = body.x + body.width + 1.0, body.y + body.height + 1.0
        for node in pane_nodes:
            if not node.text or not node.text.strip():
                continue
            cx, cy = node.center
            if not (x0 <= cx <= x1 and y0 <= cy <= y1):
                continue
            if _inside_any(cx, cy, leap_boxes):
                continue
            row_bucket = int(round(node.y / 6.0))
            rows_by_y.setdefault(row_bucket, []).append(node)
        entries: list[str] = []
        for bucket in sorted(rows_by_y):
            row_nodes = sorted(rows_by_y[bucket], key=lambda item: item.x)
            if row_nodes and row_nodes[0].text:
                entries.append(row_nodes[0].text.strip())
        return entries

    def click_leap_entry(self, key: str) -> None:
        wanted = key.strip().upper()
        pane_nodes = self._pane_nodes()
        leaps = [node for node in pane_nodes if node.test_id == "spark-preview-leap"]
        for leap in leaps:
            labels = ([leap.text.strip()] if leap.text else []) + self.texts_inside(leap, pane_nodes)
            if any(lbl.upper() == wanted for lbl in labels):
                self.click_node_center(leap)
                return
        raise AssertionError(f"No visible preview leap badge matching {key!r}")


def _inside_any(cx: float, cy: float, boxes: list[LiveNode]) -> bool:
    for box in boxes:
        if box.x - 1.0 <= cx <= box.x + box.width + 1.0 and box.y - 1.0 <= cy <= box.y + box.height + 1.0:
            return True
    return False
