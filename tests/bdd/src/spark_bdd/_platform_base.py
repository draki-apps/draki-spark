"""Shared abstract `PlatformBackend` contract and key/button normalization helpers."""

from __future__ import annotations

import time
from abc import ABC, abstractmethod
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING

from . import config

if TYPE_CHECKING:
    from .devtools_client import DevToolsClient


@dataclass(frozen=True)
class WindowGeometry:
    """Logical viewport geometry for one target application window."""

    wid: str
    x: int
    y: int
    width: int
    height: int
    scale: float = 1.0
    label: str = "main"


def parse_key_combo(combo: str) -> tuple[list[str], str]:
    """Split a key combo like 'alt+Left', 'primary+k', or 'Escape' into (modifiers, key)."""
    parts = [part.strip() for part in combo.split("+") if part.strip()]
    if not parts:
        raise ValueError(f"Empty key combo: {combo!r}")
    if len(parts) == 1:
        return ([], parts[0])
    return ([part.lower() for part in parts[:-1]], parts[-1])


def normalize_modifiers(modifiers: list[str], *, platform_name: str | None = None) -> list[str]:
    """Normalize modifier aliases into Draki GPUI modifier tokens (`platform`/`control`/`alt`/`shift`)."""
    plat = (platform_name or config.current_platform()).lower()
    is_macos = plat == "macos" or plat == "darwin" or plat.startswith("mac")
    primary = "platform" if is_macos else "control"
    normalized: list[str] = []
    for raw in modifiers:
        token = raw.strip().lower()
        if not token:
            continue
        if token in {"primary", "cmdorctrl", "mod", "secondary"}:
            mapped = primary
        elif token in {"cmd", "command", "meta", "super", "win", "logo", "platform"}:
            mapped = "platform"
        elif token in {"ctrl", "control"}:
            mapped = "control"
        elif token in {"alt", "opt", "option"}:
            mapped = "alt"
        elif token in {"fn", "function"}:
            mapped = "function"
        else:
            mapped = token
        if mapped not in normalized:
            normalized.append(mapped)
    return normalized


def button_int_to_name(button: int) -> str:
    """Map X11-style button index (1=left, 2=middle, 3=right) to DevTools PointerButton label."""
    if button == 3:
        return "right"
    if button == 2:
        return "middle"
    if button == 1:
        return "left"
    return "other"


class PlatformBackend(ABC):
    """Abstract UI interaction, clipboard, notification, and screenshot backend."""

    platform_name: str = "unknown"
    uses_notification_log_env: bool = True
    select_all_combo: str = "primary+a"

    @abstractmethod
    def find_window(
        self,
        *,
        pid: int | None = None,
        title_hint: str | None = None,
        client: DevToolsClient | None = None,
    ) -> WindowGeometry | None: ...

    def wait_for_window(
        self,
        *,
        pid: int | None = None,
        title_hint: str | None = None,
        timeout: float = 15.0,
        client: DevToolsClient | None = None,
    ) -> WindowGeometry:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            geom = self.find_window(pid=pid, title_hint=title_hint, client=client)
            if geom is not None:
                self.focus_window(geom.wid)
                return geom
            time.sleep(0.1)
        raise AssertionError(
            f"No visible {self.platform_name} window found within {timeout:.1f}s (pid={pid}, title={title_hint!r})"
        )

    @abstractmethod
    def focus_window(self, wid: str) -> None: ...

    @abstractmethod
    def smooth_move(
        self,
        x: float,
        y: float,
        *,
        win: WindowGeometry,
        client: DevToolsClient | None = None,
        steps: int = 8,
        duration: float = 0.08,
    ) -> None: ...

    @abstractmethod
    def click(
        self,
        x: float,
        y: float,
        *,
        button: int = 1,
        win: WindowGeometry,
        client: DevToolsClient | None = None,
        window_label: str | None = None,
    ) -> None: ...

    @abstractmethod
    def drag(
        self,
        start_x: float,
        start_y: float,
        end_x: float,
        end_y: float,
        *,
        win: WindowGeometry,
        client: DevToolsClient | None = None,
        steps: int = 10,
    ) -> None: ...

    @abstractmethod
    def scroll(
        self,
        x: float,
        y: float,
        *,
        clicks: int,
        win: WindowGeometry,
        client: DevToolsClient | None = None,
    ) -> None: ...

    @abstractmethod
    def type_text(
        self,
        text: str,
        *,
        client: DevToolsClient | None = None,
        delay_ms: int = 20,
    ) -> None: ...

    @abstractmethod
    def press_key(
        self,
        key_combo: str,
        *,
        client: DevToolsClient | None = None,
        window_label: str | None = None,
    ) -> None: ...

    @abstractmethod
    def clipboard_read(self) -> str: ...

    @abstractmethod
    def clipboard_write(self, text: str) -> None: ...

    def clear_notifications(self) -> None:
        if config.NOTIFICATIONS_LOG.exists():
            config.NOTIFICATIONS_LOG.unlink()

    def notifications(self) -> list[tuple[str, str]]:
        if not config.NOTIFICATIONS_LOG.exists():
            return []
        entries: list[tuple[str, str]] = []
        for line in config.NOTIFICATIONS_LOG.read_text(encoding="utf-8", errors="replace").splitlines():
            if not line.strip():
                continue
            parts = line.split("\t", 1)
            entries.append((parts[0], parts[1] if len(parts) > 1 else ""))
        return entries

    @abstractmethod
    def screenshot(
        self,
        path: Path,
        *,
        region: WindowGeometry | None = None,
        client: DevToolsClient | None = None,
    ) -> Path | None: ...
