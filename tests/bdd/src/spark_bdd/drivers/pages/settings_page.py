"""Page object for the Spark Settings secondary window (`window_label='settings'`)."""

from __future__ import annotations

import time
from typing import TYPE_CHECKING

from spark_bdd import config
from spark_bdd.devtools_client import DevToolsError, LiveNode

from .base_page import BasePage

if TYPE_CHECKING:
    from .spark_app import SparkAppDriver

_TAB_TEST_IDS: dict[str, str] = {
    "general": "spark-tab-general",
    "hotkeys": "spark-tab-hotkeys",
    "plugins": "spark-tab-plugins",
    "permissions": "spark-tab-permissions",
    "snippets": "spark-tab-snippets",
    "quicklinks": "spark-tab-quicklinks",
    "marks": "spark-tab-marks",
    "sync": "spark-tab-sync",
    "help": "spark-tab-help",
}

_THEME_TEST_IDS: dict[str, str] = {
    "light": "spark-theme-light",
    "dark": "spark-theme-dark",
    "system": "spark-theme-system",
}

_LANG_TEST_IDS: dict[str, str] = {
    "system": "spark-lang-system",
    "en": "spark-lang-en",
    "en-us": "spark-lang-en",
    "english": "spark-lang-en",
    "zh": "spark-lang-zh",
    "zh-cn": "spark-lang-zh",
    "chinese": "spark-lang-zh",
}

_STATUS_LABELS: dict[str, str] = {
    "Granted": "granted",
    "已授权": "granted",
    "Not Granted": "missing",
    "未授权": "missing",
    "System Managed": "not_applicable",
    "系统管理": "not_applicable",
}


class SettingsWindowPage(BasePage):
    """High-level interactions and assertions for the secondary Spark Settings window."""

    def __init__(self, app: SparkAppDriver) -> None:
        super().__init__(app, window_label="settings")

    def wait_open(self, *, timeout: float = config.UI_TIMEOUT) -> None:
        self.wait_for_node("spark-settings-overlay", timeout=timeout)
        try:
            self.client.focus_window("settings", await_frame=True)
        except DevToolsError:
            pass

    def wait_closed(self, *, timeout: float = config.UI_TIMEOUT) -> None:
        self.wait_until_gone("spark-settings-overlay", timeout=timeout, all_windows=True)

    def select_tab(self, tab: str) -> None:
        key = tab.strip()
        test_id = key if key.startswith("spark-tab-") else _TAB_TEST_IDS.get(key.lower(), "")
        if not test_id:
            raise ValueError(f"Unknown settings tab {tab!r}; expected one of {sorted(_TAB_TEST_IDS)}")
        self.click_test_id(test_id)
        if test_id == "spark-tab-plugins":
            self.wait_for_node("spark-plugin-name")
        elif test_id == "spark-tab-general":
            self.wait_for_node("spark-theme-dark")
        elif test_id == "spark-tab-help":
            self.wait_for_node("spark-help-viewer")

    def set_theme(self, mode: str) -> None:
        test_id = _THEME_TEST_IDS.get(mode.strip().lower())
        if test_id is None:
            raise ValueError(f"Unknown theme mode {mode!r}; expected light, dark, or system")
        if self.find_node(test_id) is None:
            self.select_tab("general")
        self.click_test_id(test_id)

    def set_language(self, lang: str) -> None:
        test_id = _LANG_TEST_IDS.get(lang.strip().lower())
        if test_id is None:
            raise ValueError(f"Unknown language {lang!r}; expected en, zh-CN, or system")
        if self.find_node(test_id) is None:
            self.select_tab("general")
        self.click_test_id(test_id)

    def toggle_vim_mode(self) -> None:
        if self.find_node("spark-theme-dark") is None:
            self.select_tab("general")
        if self.find_node("spark-vim-mode-switch") is not None:
            self.click_test_id("spark-vim-mode-switch")
            return
        anchor = next(
            (node for node in self.visible_nodes() if node.text and ("Vim / Leap" in node.text)),
            None,
        )
        if anchor is None:
            raise AssertionError("Vim / Leap Mode setting row not found")
        switches = [
            node
            for node in self.visible_nodes()
            if (node.tag or "").lower() == "switch" and abs(node.y - anchor.y) <= 36.0
        ]
        if not switches:
            raise AssertionError(f"No Switch found near Vim / Leap Mode row (y={anchor.y:.1f})")
        switches.sort(key=lambda item: abs(item.y - anchor.y))
        self.click_node_center(switches[0])

    def mark_slots(self) -> list[str]:
        slots: list[str] = []
        for node in sorted(self.visible_nodes(), key=lambda item: item.y):
            if node.test_id == "spark-settings-mark-slot" and node.text:
                cleaned = node.text.lstrip("'` ").strip().lower()
                if cleaned:
                    slots.append(cleaned[0])
        return slots

    def delete_mark(self, slot: str) -> None:
        wanted = slot.strip().lower()
        visible = self.visible_nodes()
        slot_node = next(
            (
                node
                for node in visible
                if node.test_id == "spark-settings-mark-slot"
                and node.text
                and node.text.lstrip("'` ").strip().lower().startswith(wanted)
            ),
            None,
        )
        if slot_node is None:
            raise AssertionError(f"No visible settings mark row for slot {wanted!r}; saw {self.mark_slots()}")
        buttons = [
            node
            for node in visible
            if node.test_id == "spark-mark-delete-btn" and abs(node.y - slot_node.y) <= 44.0
        ]
        if not buttons:
            raise AssertionError(f"No delete button near mark slot {wanted!r}")
        buttons.sort(key=lambda item: abs(item.y - slot_node.y))
        self.click_node_center(buttons[0])
        deadline = time.monotonic() + config.UI_TIMEOUT
        while time.monotonic() < deadline:
            if wanted not in self.mark_slots():
                return
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Mark slot {wanted!r} was not deleted within timeout")

    def visible_texts(self) -> list[str]:
        return [node.text.strip() for node in self.visible_nodes() if node.text and node.text.strip()]

    def close_via_escape(self) -> None:
        self.press_key("escape")
        self.wait_closed(timeout=config.UI_TIMEOUT)

    def toggle_plugin(self, name: str, *, expected_enabled: bool | None = None) -> None:
        if self.find_node("spark-plugin-name") is None:
            self.select_tab("plugins")
        anchor = self.wait_for_text(name)
        toggle = self._nearest_plugin_toggle(y_pos=anchor.y, min_x=anchor.x)
        currently_enabled = toggle.test_id == "spark-plugin-enabled" or toggle.text == "ON"
        if expected_enabled is not None and currently_enabled is expected_enabled:
            return
        target_state = (not currently_enabled) if expected_enabled is None else expected_enabled
        self.click_node_center(toggle)
        deadline = time.monotonic() + config.UI_TIMEOUT
        while time.monotonic() < deadline:
            refreshed_anchor = self.wait_for_text(name)
            refreshed_toggle = self._nearest_plugin_toggle(
                y_pos=refreshed_anchor.y,
                min_x=refreshed_anchor.x,
            )
            now_enabled = refreshed_toggle.test_id == "spark-plugin-enabled" or refreshed_toggle.text == "ON"
            if now_enabled is target_state:
                return
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Plugin {name!r} did not switch to enabled={target_state}")

    def permission_rows(self) -> list[dict[str, str]]:
        visible = self.visible_nodes()
        has_status = any(
            node.test_id == "spark-permission-status" or (node.text and node.text.strip() in _STATUS_LABELS)
            for node in visible
        )
        if not has_status and not any(node.test_id == "spark-permission-title" for node in visible):
            self.select_tab("permissions")
            visible = self.visible_nodes()
        explicit_badges = [
            node
            for node in visible
            if node.test_id == "spark-permission-status" and node.text and node.text.strip() in _STATUS_LABELS
        ]
        status_nodes = explicit_badges or [
            node
            for node in visible
            if not (node.test_id or "").startswith("spark-tab-")
            and node.text
            and node.text.strip() in _STATUS_LABELS
        ]
        status_nodes.sort(key=lambda item: item.y)
        explicit_titles = [
            node
            for node in visible
            if node.test_id == "spark-permission-title" and node.text and node.text.strip()
        ]
        sidebar_right = max(
            (node.x + node.width for node in visible if (node.test_id or "").startswith("spark-tab-")),
            default=0.0,
        )
        rows: list[dict[str, str]] = []
        for badge in status_nodes:
            raw_label = (badge.text or "").strip()
            badge_cy = badge.center[1]
            title_pool = explicit_titles or [
                node
                for node in visible
                if node is not badge
                and not (node.test_id or "").startswith("spark-tab-")
                and node.center[0] > sidebar_right
                and node.text
                and node.text.strip()
            ]
            candidates = [
                node for node in title_pool if node.x < badge.x and abs(node.center[1] - badge_cy) <= 24.0
            ]
            candidates.sort(key=lambda item: (abs(item.center[1] - badge_cy), item.x))
            title = candidates[0].text.strip() if candidates and candidates[0].text else ""
            if title:
                rows.append(
                    {
                        "title": title,
                        "status_label": raw_label,
                        "status": _STATUS_LABELS[raw_label],
                    }
                )
        return rows

    def configure_webdav(
        self,
        url: str,
        user: str,
        password: str,
        *,
        remote_path: str | None = None,
        save: bool = True,
    ) -> None:
        self.select_tab("sync")
        self._fill_input_by_id("webdav-url", url)
        self._fill_input_by_id("webdav-user", user)
        self._fill_input_by_id("webdav-password", password)
        if remote_path is not None:
            self._fill_input_by_id("webdav-path", remote_path)
        if save:
            self._click_button_text(("Save", "保存"))

    def push_webdav(self) -> None:
        self._click_button_text(("Push Now", "立即推送"))

    def pull_webdav(self) -> None:
        self._click_button_text(("Pull & Restore", "拉取并恢复"))

    def close(self) -> None:
        try:
            self.client.close_window("settings", await_frame=True)
        except DevToolsError:
            self.press_key("escape")
        self.wait_closed(timeout=config.UI_TIMEOUT)

    def _fill_input_by_id(self, input_id: str, value: str) -> None:
        try:
            self.client.type_into(input_id, value, clear=True, window_label="settings", await_frame=True)
            return
        except DevToolsError:
            pass
        self.client.focus_input(input_id, window_label="settings", await_frame=True)
        self.press_shortcut(self.platform.select_all_combo)
        self.press_key("backspace")
        if value:
            self.client.insert_text(value, window_label="settings", await_frame=True)

    def _click_button_text(self, labels: tuple[str, ...]) -> None:
        match = self._button_by_text(labels)
        if match is None:
            raise AssertionError(f"No visible settings button matching {labels!r}")
        scroll_area = next(
            (node for node in self.visible_nodes() if (node.tag or "") == "ScrollArea"),
            None,
        )
        if scroll_area is not None:
            top = scroll_area.y + 10.0
            bottom = scroll_area.y + scroll_area.height - 10.0
            win = self.app.window_geometry(self.window_label)
            for _ in range(80):
                if top <= match.center[1] <= bottom:
                    break
                clicks = 1 if match.center[1] > bottom else -1
                self.platform.scroll(
                    scroll_area.center[0],
                    scroll_area.center[1],
                    clicks=clicks,
                    win=win,
                    client=self.client,
                )
                refreshed = self._button_by_text(labels)
                if refreshed is None:
                    raise AssertionError(f"No visible settings button matching {labels!r}")
                match = refreshed
            else:
                raise AssertionError(f"Could not scroll settings button matching {labels!r} into view")
        self.click_node_center(match)

    def _button_by_text(self, labels: tuple[str, ...]) -> LiveNode | None:
        return next(
            (node for node in self.visible_nodes() if node.text and node.text.strip() in labels),
            None,
        )

    def _nearest_plugin_toggle(self, *, y_pos: float, min_x: float, max_dy: float = 28.0) -> LiveNode:
        matches = [
            node
            for node in self.visible_nodes()
            if node.x >= min_x - 4.0
            and abs(node.y - y_pos) <= max_dy
            and (node.test_id in {"spark-plugin-enabled", "spark-plugin-disabled"} or node.text in {"ON", "OFF"})
        ]
        if not matches:
            raise AssertionError(f"No visible plugin toggle within ±{max_dy:.0f}px of y={y_pos:.1f}")
        matches.sort(key=lambda item: abs(item.y - y_pos))
        return matches[0]
