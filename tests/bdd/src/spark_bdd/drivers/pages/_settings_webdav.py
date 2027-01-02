"""WebDAV configuration and scrollable form helpers for `SettingsWindowPage`."""

from __future__ import annotations

import json
import time
from typing import Callable

from spark_bdd import config
from spark_bdd.devtools_client import DevToolsError, LiveNode

from .base_page import BasePage


class SettingsWebDavMixin(BasePage):
    """WebDAV sync form and ScrollArea navigation helpers mixed into `SettingsWindowPage`."""

    def select_tab(self, tab: str) -> None:  # pragma: no cover - implemented on SettingsWindowPage
        raise NotImplementedError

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
        self._apply_webdav_fields(url, user, password, remote_path=remote_path, save=save)
        if not save:
            return
        self.app.ensure_alive()
        if not self.app.is_running:
            return
        if self._wait_webdav_saved(url, user, remote_path=remote_path, timeout=min(3.0, config.UI_TIMEOUT)):
            return
        self._apply_webdav_fields(url, user, password, remote_path=remote_path, save=True)
        self.app.ensure_alive()
        if not self._wait_webdav_saved(url, user, remote_path=remote_path, timeout=config.UI_TIMEOUT):
            webdav_file = self.app.config_dir / "webdav.json"
            persisted = webdav_file.read_text(encoding="utf-8") if webdav_file.is_file() else "<missing>"
            raise AssertionError(
                f"WebDAV settings did not persist expected url={url!r}, user={user!r}; webdav.json={persisted}"
            )

    def _apply_webdav_fields(
        self,
        url: str,
        user: str,
        password: str,
        *,
        remote_path: str | None,
        save: bool,
    ) -> None:
        self._fill_input_by_id("webdav-url", url, wait_test_id="webdav-url")
        self._fill_input_by_id("webdav-user", user, wait_test_id="webdav-user")
        self._fill_input_by_id("webdav-password", password)
        if remote_path is not None:
            self._fill_input_by_id("webdav-path", remote_path, wait_test_id="webdav-path")
        if save:
            self._click_button_text(("Save", "保存"))

    def _wait_webdav_saved(
        self,
        url: str,
        user: str,
        *,
        remote_path: str | None,
        timeout: float,
    ) -> bool:
        webdav_file = self.app.config_dir / "webdav.json"
        expected_url = url.strip().rstrip("/")
        expected_user = user.strip()
        expected_remote = remote_path.strip() if remote_path is not None else None
        deadline = time.monotonic() + timeout
        while True:
            self.app.ensure_alive()
            if webdav_file.is_file():
                try:
                    data = json.loads(webdav_file.read_text(encoding="utf-8"))
                except (OSError, json.JSONDecodeError):
                    data = None
                if isinstance(data, dict):
                    saved_url = str(data.get("server_url", "")).strip().rstrip("/")
                    saved_user = str(data.get("username", "")).strip()
                    saved_remote = str(data.get("remote_path", "")).strip()
                    remote_ok = expected_remote is None or saved_remote == expected_remote
                    if (
                        bool(data.get("enabled"))
                        and saved_url == expected_url
                        and saved_user == expected_user
                        and remote_ok
                    ):
                        return True
            if time.monotonic() >= deadline:
                return False
            time.sleep(config.POLL_INTERVAL)

    def push_webdav(self) -> None:
        self._click_button_text(("Push Now", "立即推送"))

    def pull_webdav(self) -> None:
        self._click_button_text(("Pull & Restore", "拉取并恢复"))

    def _fill_input_by_id(self, input_id: str, value: str, *, wait_test_id: str | None = None) -> None:
        if wait_test_id:
            self.wait_for_node(wait_test_id)
            self._scroll_into_view(lambda: self.find_node(wait_test_id), f"input {wait_test_id!r}")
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
        match = self._scroll_into_view(
            lambda: self._button_by_text(labels),
            f"button matching {labels!r}",
        )
        self.click_node_center(match)

    def _scroll_into_view(
        self,
        resolve_target: Callable[[], LiveNode | None],
        description: str,
    ) -> LiveNode:
        match = resolve_target()
        if match is None:
            raise AssertionError(f"No visible settings {description}")
        scroll_area = next(
            (node for node in self.visible_nodes() if (node.tag or "") == "ScrollArea"),
            None,
        )
        if scroll_area is None:
            return match
        top = scroll_area.y + 10.0
        bottom = scroll_area.y + scroll_area.height - 10.0
        win = self.app.window_geometry(self.window_label)
        for _ in range(80):
            if top <= match.center[1] <= bottom:
                return match
            overshoot = (match.center[1] - bottom) if match.center[1] > bottom else (top - match.center[1])
            burst = max(1, min(12, int(overshoot // 3.0) + 1))
            clicks = burst if match.center[1] > bottom else -burst
            self.platform.scroll(
                scroll_area.center[0],
                scroll_area.center[1],
                clicks=clicks,
                win=win,
                client=self.client,
            )
            match = resolve_target()
            if match is None:
                raise AssertionError(f"No visible settings {description}")
        raise AssertionError(f"Could not scroll settings {description} into view")

    def _button_by_text(self, labels: tuple[str, ...]) -> LiveNode | None:
        return next(
            (node for node in self.visible_nodes() if node.text and node.text.strip() in labels),
            None,
        )
