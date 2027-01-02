"""Page object component for the Spark split Preview Pane (`spark-preview-pane`)."""

from __future__ import annotations

import time
from typing import TYPE_CHECKING

from spark_bdd import config
from spark_bdd.devtools_client import LiveNode

from .base_page import BasePage

if TYPE_CHECKING:
    from .spark_app import SparkAppDriver

_RICH_BODY_CONTAINER_IDS = frozenset(
    {
        "spark-preview-detail-code",
        "spark-preview-detail-text",
        "spark-preview-detail-markdown",
    }
)


class PreviewPaneView(BasePage):
    """Inspects and interacts with the launcher's split preview pane."""

    def __init__(self, app: SparkAppDriver) -> None:
        super().__init__(app, window_label="main")

    def wait_visible(self, *, timeout: float = config.UI_TIMEOUT) -> None:
        self.wait_for_node("spark-preview-pane", timeout=timeout)

    def wait_hidden(self, *, timeout: float = config.UI_TIMEOUT) -> None:
        self.wait_until_gone("spark-preview-pane", timeout=timeout)

    def open_via_footer(self, *, timeout: float = config.UI_TIMEOUT) -> None:
        self.click_test_id("spark-preview-btn", timeout=timeout)
        self.wait_visible(timeout=timeout)

    def close_via_header(self, *, timeout: float = config.UI_TIMEOUT) -> None:
        self.wait_visible(timeout=timeout)
        self.click_test_id("spark-preview-close-btn", timeout=timeout)
        self.wait_hidden(timeout=timeout)

    def close_via_footer(self, *, timeout: float = config.UI_TIMEOUT) -> None:
        self.wait_visible(timeout=timeout)
        self.click_test_id("spark-close-preview-btn", timeout=timeout)
        self.wait_hidden(timeout=timeout)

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

    def is_rich_detail(self) -> bool:
        return any(node.test_id == "spark-rich-text-preview" for node in self._pane_nodes())

    def detail_body_text(self) -> str:
        pane_nodes = self._pane_nodes()
        direct = [
            node.text.strip()
            for node in pane_nodes
            if node.test_id in {"spark-preview-detail-body", "spark-detail-md-preview"}
            and node.text
            and node.text.strip()
        ]
        if direct:
            return "\n".join(direct)
        containers = [
            node for node in pane_nodes if node.test_id in (_RICH_BODY_CONTAINER_IDS | {"spark-detail-md-preview"})
        ]
        chunks: list[str] = []
        for box in containers:
            chunks.extend(self.texts_inside(box, pane_nodes))
        if chunks:
            return "\n".join(chunks)
        rich = next((node for node in pane_nodes if node.test_id == "spark-rich-text-preview"), None)
        return "\n".join(self.texts_inside(rich, pane_nodes)) if rich is not None else ""

    def stats_bar_texts(self) -> list[str]:
        pane_nodes = self._pane_nodes()
        bar = next((node for node in pane_nodes if node.test_id == "spark-preview-stats-bar"), None)
        if bar is None:
            return []
        if bar.text and bar.text.strip():
            return [bar.text.strip()]
        return self.texts_inside(bar, pane_nodes)

    def meta_list_texts(self) -> list[str]:
        pane_nodes = self._pane_nodes()
        meta = next((node for node in pane_nodes if node.test_id == "spark-preview-meta-list"), None)
        if meta is None:
            return []
        if meta.text and meta.text.strip():
            return [meta.text.strip()]
        return self.texts_inside(meta, pane_nodes)

    def wait_rich_detail_text(self, expected: str, *, timeout: float = config.UI_TIMEOUT) -> str:
        self.wait_for_node("spark-rich-text-preview", timeout=timeout)
        deadline = time.monotonic() + timeout
        last = ""
        while time.monotonic() < deadline:
            last = self.detail_body_text()
            if expected in last:
                return last
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Expected rich detail preview body containing {expected!r}, saw {last!r}")

    def wait_stats_contain(self, expected: str, *, timeout: float = config.UI_TIMEOUT) -> list[str]:
        self.wait_for_node("spark-preview-stats-bar", timeout=timeout)
        deadline = time.monotonic() + timeout
        last: list[str] = []
        while time.monotonic() < deadline:
            last = self.stats_bar_texts()
            if any(expected in item for item in last):
                return last
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Expected rich preview stats containing {expected!r}, saw {last!r}")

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
