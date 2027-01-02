"""Page object for the main Spark launcher window (`window_label='main'`)."""

from __future__ import annotations

import time
from typing import TYPE_CHECKING

from spark_bdd import config
from spark_bdd.devtools_client import DevToolsError, LiveNode

from .base_page import BasePage

if TYPE_CHECKING:
    from .drawer_view import ActionDrawerView
    from .settings_page import SettingsWindowPage
    from .spark_app import SparkAppDriver

_RG_FLAG_KEYS = ("q", "w", "e", "r")
_KNOWN_TRIGGERS = frozenset(
    "gg ddg gpt gh cb buf rg em dev tr bm bh hist wm win menu sys dk k8s ts "
    "ssh port kill top zip crate otp qr ocr color pdf clip jwt hash case snip "
    "ql proj tab f m mk".split()
)


def _validate_slot(slot: str) -> str:
    cleaned = slot.strip().lower()
    if len(cleaned) != 1 or not ("a" <= cleaned <= "z"):
        raise ValueError(f"Mark slot must be a single ASCII letter a-z, got {slot!r}")
    return cleaned


class LauncherPage(BasePage):
    """High-level interactions and assertions for the main Spark launcher window."""

    def __init__(self, app: SparkAppDriver) -> None:
        super().__init__(app, window_label="main")

    def wait_ready(self, *, timeout: float = config.UI_TIMEOUT) -> None:
        self.wait_for_node("spark-shell", timeout=timeout)
        self.wait_for_node("spark-query", timeout=timeout)
        self.wait_for_node("spark-results", timeout=timeout)
        deadline = time.monotonic() + timeout
        settled_at: float | None = None
        while time.monotonic() < deadline:
            nodes = self.visible_nodes()
            if any(node.test_id == "spark-onboarding-dismiss-btn" for node in nodes):
                self.click_test_id("spark-onboarding-dismiss-btn")
                self.wait_until_gone("spark-onboarding-dialog", timeout=timeout)
                return
            searching = any(node.test_id == "spark-searching-pill" or node.text == "Searching…" for node in nodes)
            bootstrapped = any(
                node.test_id in {"spark-status", "spark-result-title", "spark-actions-pill"} for node in nodes
            )
            if not searching and bootstrapped:
                if settled_at is None:
                    settled_at = time.monotonic()
                elif time.monotonic() - settled_at >= 0.35:
                    return
            else:
                settled_at = None
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Launcher did not settle within {timeout:.1f}s")

    def clear_query(self) -> None:
        if self.find_node("spark-clear-trigger-btn") is not None:
            self.click_test_id("spark-clear-trigger-btn")
            self.wait_until_gone("spark-clear-trigger-btn", timeout=5.0)
        if self.find_node("spark-clear-btn") is not None:
            self.click_test_id("spark-clear-btn")
            self.wait_until_gone("spark-clear-btn", timeout=5.0)
        self.enter_insert_mode()
        try:
            self.client.type_into("spark-query", "", clear=True, window_label="main", await_frame=True)
        except DevToolsError:
            self.press_shortcut(self.platform.select_all_combo)
            self.press_key("backspace")

    def search(self, query: str, *, trigger_pill: bool | None = None) -> None:
        self.clear_query()
        if not query:
            return
        head, sep, tail = query.partition(" ")
        should_morph = bool(sep) and (
            trigger_pill is True or (trigger_pill is None and head.lower() in _KNOWN_TRIGGERS)
        )
        if should_morph:
            self.type_into_field("spark-query", head + sep, clear=False, input_id="spark-query")
            self.wait_for_node("spark-trigger-pill", timeout=3.0 if trigger_pill else 1.5)
            if tail:
                self.insert_safe_text(tail)
        else:
            self.type_into_field("spark-query", query, clear=False, input_id="spark-query")

    def select_next(self, count: int = 1) -> None:
        for _ in range(max(1, count)):
            self.press_key("down")

    def select_prev(self, count: int = 1) -> None:
        for _ in range(max(1, count)):
            self.press_key("up")

    def activate_selected(self) -> None:
        self.press_key("enter")

    def _vim_mode_label(self) -> str | None:
        badge = self.find_node("spark-vim-mode")
        if badge is None:
            return None
        if badge.text and badge.text.strip():
            return badge.text.strip().upper()
        inner = self.texts_inside(badge)
        return inner[0].upper() if inner else None

    def enter_normal_mode(self, *, timeout: float = 5.0) -> None:
        if self._vim_mode_label() == "NORMAL":
            return
        self.press_key("escape")
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if self._vim_mode_label() == "NORMAL":
                return
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Launcher did not enter NORMAL mode (saw badge={self._vim_mode_label()!r})")

    def enter_insert_mode(self, *, timeout: float = 5.0) -> None:
        if self._vim_mode_label() == "NORMAL":
            self.press_key("i")
            deadline = time.monotonic() + timeout
            while time.monotonic() < deadline:
                if self._vim_mode_label() != "NORMAL":
                    break
                time.sleep(config.POLL_INTERVAL)
            else:
                raise AssertionError("Launcher remained in NORMAL mode after entering insert mode")
        try:
            self.client.focus_input("spark-query", window_label="main", await_frame=True)
        except DevToolsError:
            if self.find_node("spark-query") is not None:
                self.click_test_id("spark-query")

    def cycle_tab(self) -> None:
        self.press_key("tab")

    def cycle_shift_tab(self) -> None:
        self.press_key("tab", modifiers=["shift"])

    def toggle_rg_flag(self, slot: int | str) -> None:
        toggles = sorted(
            [node for node in self.visible_nodes() if node.test_id == "spark-query-toggle"],
            key=lambda item: item.x,
        )
        if isinstance(slot, int):
            if 0 <= slot < len(toggles):
                self.click_node_center(toggles[slot])
                return
            if 0 <= slot < len(_RG_FLAG_KEYS):
                self.press_key(_RG_FLAG_KEYS[slot], modifiers=["alt"])
                return
            raise ValueError(f"rg flag index out of range: {slot}")
        needle = slot.strip().lower()
        if needle in _RG_FLAG_KEYS:
            idx = _RG_FLAG_KEYS.index(needle)
            if idx < len(toggles):
                self.click_node_center(toggles[idx])
                return
            self.press_key(needle, modifiers=["alt"])
            return
        all_visible = self.visible_nodes()
        for toggle in toggles:
            labels = [toggle.text or ""] + self.texts_inside(toggle, all_visible)
            if any(needle in label.lower() for label in labels):
                self.click_node_center(toggle)
                return
        raise AssertionError(f"No visible query toggle matching {slot!r}")

    def pin_mark(self, slot: str) -> None:
        letter = _validate_slot(slot)
        self.enter_normal_mode()
        self.press_key("m")
        self.press_key(letter)

    def open_marks_list(self, *, query: str = "'") -> None:
        self.search(query)

    def jump_mark(self, slot: str) -> None:
        letter = _validate_slot(slot)
        self.enter_normal_mode()
        self.press_key("'")
        self.press_key(letter)

    def _mark_chip_nodes(self) -> list[tuple[str, LiveNode]]:
        visible = self.visible_nodes()
        chips = [
            node
            for node in visible
            if node.test_id == "spark-mark-chip"
            or (node.test_id is not None and node.test_id.startswith("spark-mark-chip-"))
        ]
        chips.sort(key=lambda item: (round(item.x, 1), round(item.y, 1)))
        resolved: list[tuple[str, LiveNode]] = []
        for chip in chips:
            slot = ""
            if chip.test_id and chip.test_id.startswith("spark-mark-chip-"):
                suffix = chip.test_id.removeprefix("spark-mark-chip-").strip().lower()
                if len(suffix) == 1 and "a" <= suffix <= "z":
                    slot = suffix
            if not slot:
                texts = ([chip.text.strip()] if chip.text else []) + self.texts_inside(chip, visible)
                for text in texts:
                    cleaned = text.lstrip("'` ").strip().lower()
                    if cleaned and "a" <= cleaned[0] <= "z":
                        slot = cleaned[0]
                        break
            if slot:
                resolved.append((slot, chip))
        return resolved

    def mark_chip_slots(self) -> list[str]:
        return [slot for slot, _node in self._mark_chip_nodes()]

    def click_mark_chip(self, slot: str) -> None:
        letter = _validate_slot(slot)
        for chip_slot, chip_node in self._mark_chip_nodes():
            if chip_slot == letter:
                self.click_node_center(chip_node)
                return
        raise AssertionError(f"No visible mark chip for slot {letter!r}; saw {self.mark_chip_slots()}")

    def toggle_drawer_shortcut(self) -> None:
        self.press_shortcut("primary+k")

    def toggle_preview_shortcut(self) -> None:
        self.press_shortcut("primary+p")

    def open_drawer(self) -> ActionDrawerView:
        if self.find_node("spark-actions-pill") is not None:
            self.click_test_id("spark-actions-pill")
        else:
            self.toggle_drawer_shortcut()
        self.app.drawer.wait_open()
        return self.app.drawer

    def open_settings(self) -> SettingsWindowPage:
        if self.find_node("spark-onboarding-dismiss-btn") is not None:
            self.click_test_id("spark-onboarding-dismiss-btn")
            self.wait_until_gone("spark-onboarding-dialog")
        self.click_test_id("spark-settings-btn")
        self.app.settings.wait_open()
        return self.app.settings

    def click_inline_toggle(self, row_title: str | None = None) -> None:
        toggles = [node for node in self.visible_nodes() if node.test_id == "spark-inline-toggle"]
        if not toggles:
            raise AssertionError("No visible spark-inline-toggle control found")
        target = _pick_nearest_to_row(self.visible_nodes(), toggles, row_title)
        self.click_node_center(target)

    def click_inline_choice(self, label: str, *, row_title: str | None = None) -> None:
        visible = self.visible_nodes()
        choices = [node for node in visible if node.test_id == "spark-inline-choice"]
        matching = [
            node
            for node in choices
            if (node.text and label.casefold() in node.text.casefold())
            or any(label.casefold() in txt.casefold() for txt in self.texts_inside(node, visible))
        ]
        if not matching:
            raise AssertionError(f"No visible spark-inline-choice matching {label!r}")
        target = _pick_nearest_to_row(visible, matching, row_title)
        self.click_node_center(target)

    def trigger_pill_text(self) -> str | None:
        label = self.find_node("spark-trigger-pill-label")
        if label is not None and label.text:
            return label.text.strip()
        pill = self.find_node("spark-trigger-pill")
        if pill is None:
            return None
        if pill.text and pill.text.strip():
            return pill.text.strip()
        inner = self.texts_inside(pill)
        return " ".join(inner) if inner else None

    def result_texts(self) -> list[str]:
        rows = [
            node
            for node in self.visible_nodes()
            if node.test_id == "spark-result-title" and node.text and node.text.strip()
        ]
        rows.sort(key=lambda item: item.y)
        return [row.text.strip() for row in rows if row.text]

    def require_text(self, text: str, *, timeout: float = config.UI_TIMEOUT) -> LiveNode:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            match = next(
                (
                    node
                    for node in self.visible_nodes()
                    if node.test_id != "spark-query" and node.text and text in node.text
                ),
                None,
            )
            if match is not None:
                return match
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"[main] visible non-input text {text!r} did not appear within {timeout:.1f}s")

    def require_absent(self, text: str, *, timeout: float = 5.0) -> None:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            present = any(
                node.test_id != "spark-query" and node.text and text in node.text for node in self.visible_nodes()
            )
            if not present:
                return
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"[main] visible non-input text {text!r} stayed visible for {timeout:.1f}s")

    def require_pill(self, label: str, *, timeout: float = config.UI_TIMEOUT) -> None:
        self.wait_for_node("spark-trigger-pill", timeout=timeout)
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            pill = self.trigger_pill_text()
            if pill is not None and label in pill:
                return
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Expected trigger pill containing {label!r}, saw {self.trigger_pill_text()!r}")

    def _pill_text(self, test_id: str) -> str | None:
        pill = self.find_node(test_id)
        if pill is None:
            return None
        inner = self.texts_inside(pill)
        return " ".join(inner) if inner else (pill.text.strip() if pill.text else "")

    def path_pill_text(self) -> str | None:
        return self._pill_text("spark-path-pill")

    def buffer_pill_text(self) -> str | None:
        return self._pill_text("spark-buffer-pill")

    def toggle_buffer_selected(self) -> None:
        self.press_key("b", modifiers=["alt"])

    def has_option_digit_badges(self) -> bool:
        return any(
            node.text and node.text.strip() in {"⌥1", "⌥2", "⌥3", "⌥4", "⌥5"} for node in self.visible_nodes()
        )

    def fill_snippet_field(self, index: int, value: str) -> None:
        field_id = f"spark-snip-{index}"
        self.wait_for_node("spark-snippet-fill")
        self.type_into_field(field_id, value, clear=True, input_id=field_id)

    def snippet_preview_text(self) -> str:
        box = self.wait_for_node("spark-snippet-preview")
        return " ".join(self.texts_inside(box))

    def require_path_actions(self, *, timeout: float = config.UI_TIMEOUT) -> None:
        self.wait_for_node("spark-path-bar", timeout=timeout)
        if self.find_node("spark-reveal-btn") is not None:
            self.wait_for_text("Reveal", timeout=timeout)
            self.wait_for_text("Copy Path", timeout=timeout)
            return
        self.wait_for_node("spark-secondary-1", timeout=timeout)
        self.wait_for_node("spark-secondary-2", timeout=timeout)


def _pick_nearest_to_row(
    visible: list[LiveNode],
    candidates: list[LiveNode],
    row_title: str | None,
    *,
    max_dy: float = 36.0,
) -> LiveNode:
    if not row_title:
        candidates.sort(key=lambda item: item.y)
        return candidates[0]
    anchor = next(
        (node for node in visible if node.text and row_title in node.text),
        None,
    )
    if anchor is None:
        raise AssertionError(f"No visible row containing {row_title!r}")
    best = min(candidates, key=lambda item: abs(item.y - anchor.y))
    if abs(best.y - anchor.y) > max_dy:
        raise AssertionError(
            f"No control within ±{max_dy:.0f}px of row {row_title!r} "
            f"(row y={anchor.y:.1f}, nearest y={best.y:.1f})"
        )
    return best
