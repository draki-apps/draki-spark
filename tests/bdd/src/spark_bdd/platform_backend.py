"""Unified in-process DevTools interaction backend for macOS, Linux, and Windows."""

from __future__ import annotations

import base64
import os
import shutil
import subprocess
import time
from pathlib import Path
from typing import TYPE_CHECKING

from . import config
from ._platform_base import (
    PlatformBackend,
    WindowGeometry,
    button_int_to_name,
    normalize_modifiers,
    parse_key_combo,
)

if TYPE_CHECKING:
    from .devtools_client import DevToolsClient, LiveWindow

__all__ = [
    "DevToolsBackend",
    "PlatformBackend",
    "WindowGeometry",
    "button_int_to_name",
    "create_platform_backend",
    "normalize_modifiers",
    "parse_key_combo",
]


class DevToolsBackend(PlatformBackend):
    """Unified 3-OS in-process GPUI DevTools backend (zero xdotool, SendInput, or TCC)."""

    uses_notification_log_env = True

    def __init__(self, platform_name: str | None = None) -> None:
        raw = (platform_name or config.current_platform()).lower()
        if raw == "darwin" or raw.startswith("mac"):
            self.platform_name = "macos"
        elif raw.startswith("win"):
            self.platform_name = "windows"
        else:
            self.platform_name = "linux"
        self._cursor: tuple[float, float] = (360.0, 240.0)
        self._last_client: DevToolsClient | None = None
        self._clipboard_fallback: str = ""

    @property
    def primary_modifier(self) -> str:
        return "platform" if self.platform_name == "macos" else "control"

    @property
    def select_all_combo(self) -> str:
        return f"{self.primary_modifier}+a"

    def _require_client(self, client: DevToolsClient | None) -> DevToolsClient:
        resolved = client or self._last_client
        if resolved is None:
            raise RuntimeError("DevToolsBackend requires an active DevToolsClient")
        self._last_client = resolved
        return resolved

    def find_window(
        self,
        *,
        pid: int | None = None,
        title_hint: str | None = None,
        client: DevToolsClient | None = None,
    ) -> WindowGeometry | None:
        del pid
        if client is None:
            return None
        self._last_client = client
        matched = self._find_via_windows_api(client, title_hint=title_hint)
        if matched is not None:
            return matched
        return self._find_via_nodes_fallback(client, title_hint=title_hint)

    def _find_via_windows_api(
        self,
        client: DevToolsClient,
        *,
        title_hint: str | None,
    ) -> WindowGeometry | None:
        try:
            windows = client.windows()
        except Exception:
            return None
        sizable = [
            win for win in windows if win.visible and win.viewport_width >= 200 and win.viewport_height >= 150
        ]
        if not sizable:
            return None
        selected = _select_window(sizable, title_hint=title_hint)
        if selected is None:
            return None
        return WindowGeometry(
            wid=selected.label,
            x=0,
            y=0,
            width=int(round(selected.viewport_width)),
            height=int(round(selected.viewport_height)),
            label=selected.label,
        )

    def _find_via_nodes_fallback(
        self,
        client: DevToolsClient,
        *,
        title_hint: str | None,
    ) -> WindowGeometry | None:
        try:
            res = client.nodes()
        except Exception:
            return None
        if res.frame_seq < 1 or res.viewport_width < 200 or res.viewport_height < 150:
            return None
        hint = (title_hint or "").casefold()
        if "settings" in hint:
            has_settings = any(node.window_label == "settings" and node.is_visible for node in res.nodes)
            if not has_settings:
                return None
            label = "settings"
        else:
            label = "main"
        return WindowGeometry(
            wid=label,
            x=0,
            y=0,
            width=int(round(res.viewport_width)),
            height=int(round(res.viewport_height)),
            label=label,
        )

    def focus_window(self, wid: str, *, client: DevToolsClient | None = None) -> None:
        active = client or self._last_client
        if active is None or not wid:
            return
        try:
            active.focus_window(wid, await_frame=True)
        except Exception:
            # Older pre-v0.2.3 binaries may not implement `focus_window`; ignore cleanly.
            pass

    def smooth_move(
        self,
        x: float,
        y: float,
        *,
        win: WindowGeometry,
        client: DevToolsClient | None = None,
        steps: int = 4,
        duration: float = 0.04,
        window_label: str | None = None,
    ) -> None:
        active = self._require_client(client)
        target_window = window_label or win.label or None
        sx, sy = self._cursor
        if abs(x - sx) <= 2.0 and abs(y - sy) <= 2.0 or steps <= 1:
            active.inject_input(
                {"action": "mouse_move", "x": float(x), "y": float(y)},
                window_label=target_window,
                await_frame=False,
            )
            self._cursor = (float(x), float(y))
            return
        step_sleep = duration / max(1, steps)
        for index in range(1, steps + 1):
            ratio = index / steps
            ix = sx + (x - sx) * ratio
            iy = sy + (y - sy) * ratio
            active.inject_input(
                {"action": "mouse_move", "x": float(ix), "y": float(iy)},
                window_label=target_window,
                await_frame=False,
            )
            if step_sleep > 0:
                time.sleep(step_sleep)
        self._cursor = (float(x), float(y))

    def click(
        self,
        x: float,
        y: float,
        *,
        button: int = 1,
        win: WindowGeometry,
        client: DevToolsClient | None = None,
        window_label: str | None = None,
    ) -> None:
        active = self._require_client(client)
        target_window = window_label or win.label or None
        self.smooth_move(x, y, win=win, client=active, steps=3, duration=0.03, window_label=target_window)
        btn = button_int_to_name(button)
        active.inject_input(
            {"action": "mouse_down", "x": float(x), "y": float(y), "button": btn},
            window_label=target_window,
            await_frame=False,
        )
        active.inject_input(
            {"action": "mouse_up", "x": float(x), "y": float(y), "button": btn},
            window_label=target_window,
            await_frame=True,
        )

    def drag(
        self,
        start_x: float,
        start_y: float,
        end_x: float,
        end_y: float,
        *,
        win: WindowGeometry,
        client: DevToolsClient | None = None,
        steps: int = 8,
    ) -> None:
        active = self._require_client(client)
        target_window = win.label or None
        self.smooth_move(start_x, start_y, win=win, client=active, steps=2, duration=0.02)
        active.inject_input(
            {"action": "mouse_down", "x": float(start_x), "y": float(start_y), "button": "left"},
            window_label=target_window,
            await_frame=False,
        )
        self.smooth_move(end_x, end_y, win=win, client=active, steps=steps, duration=0.08)
        active.inject_input(
            {"action": "mouse_up", "x": float(end_x), "y": float(end_y), "button": "left"},
            window_label=target_window,
            await_frame=True,
        )

    def scroll(
        self,
        x: float,
        y: float,
        *,
        clicks: int,
        win: WindowGeometry,
        client: DevToolsClient | None = None,
    ) -> None:
        active = self._require_client(client)
        target_window = win.label or None
        self.smooth_move(x, y, win=win, client=active, steps=2, duration=0.02)
        step_delta = -3.0 if clicks > 0 else 3.0
        total = max(1, abs(clicks))
        for idx in range(total):
            active.inject_input(
                {
                    "action": "scroll",
                    "x": float(x),
                    "y": float(y),
                    "delta_x": 0.0,
                    "delta_y": step_delta,
                },
                window_label=target_window,
                await_frame=(idx == total - 1),
            )

    def type_text(
        self,
        text: str,
        *,
        client: DevToolsClient | None = None,
        delay_ms: int = 20,
        window_label: str | None = None,
    ) -> None:
        del delay_ms
        if not text:
            return
        active = self._require_client(client)
        active.insert_text(text, window_label=window_label, await_frame=True)

    def press_key(
        self,
        key_combo: str,
        *,
        client: DevToolsClient | None = None,
        window_label: str | None = None,
    ) -> None:
        active = self._require_client(client)
        raw_mods, key = parse_key_combo(key_combo)
        modifiers = normalize_modifiers(raw_mods, platform_name=self.platform_name)
        active.press_key(key, modifiers=modifiers, window_label=window_label, await_frame=True)

    def clipboard_read(self) -> str:
        if self.platform_name == "macos" and shutil.which("pbpaste"):
            res = subprocess.run(["pbpaste"], capture_output=True, text=True, check=False, timeout=3.0)
            return res.stdout if res.returncode == 0 else self._clipboard_fallback
        if self.platform_name == "linux" and shutil.which("xclip"):
            res = subprocess.run(
                ["xclip", "-o", "-selection", "clipboard"],
                capture_output=True,
                text=True,
                check=False,
                timeout=3.0,
            )
            return res.stdout if res.returncode == 0 else self._clipboard_fallback
        return self._clipboard_fallback

    def clipboard_write(self, text: str) -> None:
        self._clipboard_fallback = text
        if self.platform_name == "macos" and shutil.which("pbcopy"):
            subprocess.run(
                ["pbcopy"],
                input=text.encode("utf-8"),
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=True,
                timeout=3.0,
            )
        elif self.platform_name == "linux" and shutil.which("xclip"):
            # `xclip -i` forks a persistent background X11 selection owner without closing
            # stdout/stderr; detach stdio + session so it never holds CI step pipes open.
            subprocess.run(
                ["xclip", "-i", "-selection", "clipboard"],
                input=text.encode("utf-8"),
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                start_new_session=True,
                check=True,
                timeout=3.0,
            )

    def screenshot(
        self,
        path: Path,
        *,
        region: WindowGeometry | None = None,
        client: DevToolsClient | None = None,
        window_label: str | None = None,
    ) -> Path | None:
        active = client or self._last_client
        if active is None:
            return None
        target_window = window_label or (region.label if region is not None else None)
        try:
            return active.screenshot(path, window=target_window)
        except Exception:
            pass
        try:
            trace = active.trace()
            frames = trace.get("frames") or []
            if not frames:
                return None
            png_b64 = str(frames[-1].get("png_base64", "")).strip()
            if not png_b64:
                return None
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(base64.b64decode(png_b64))
            return path
        except Exception:
            return None


def _select_window(windows: list[LiveWindow], *, title_hint: str | None) -> LiveWindow | None:
    if not title_hint:
        return next((win for win in windows if win.focused), windows[0])
    needle = title_hint.casefold()
    for win in windows:
        if win.label.casefold() == needle or win.title.casefold() == needle:
            return win
    for win in windows:
        if needle in win.title.casefold() or needle in win.label.casefold():
            return win
    if "settings" in needle:
        return next((win for win in windows if win.label == "settings"), None)
    if needle == "spark":
        return next((win for win in windows if win.label == "main"), windows[0])
    return None


def create_platform_backend(
    platform_name: str | None = None,
    *,
    legacy: bool = False,
) -> PlatformBackend:
    """Return the unified in-process `DevToolsBackend` by default across all 3 OSes."""
    use_legacy = legacy or os.environ.get("SPARK_BDD_LEGACY_BACKEND") == "1"
    if use_legacy and (platform_name or config.current_platform()).lower().startswith("linux"):
        from .legacy_x11 import LegacyX11Backend

        return LegacyX11Backend()
    return DevToolsBackend(platform_name=platform_name)
