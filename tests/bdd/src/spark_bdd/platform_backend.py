"""Cross-platform OS interaction backends for Draki BDD suites (Linux X11, macOS, Windows)."""

from __future__ import annotations

import base64
import ctypes
import os
import re
import subprocess
import sys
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
    wid: str
    x: int
    y: int
    width: int
    height: int
    scale: float = 1.0


def parse_key_combo(combo: str) -> tuple[list[str], str]:
    """Split a key combo like 'alt+Left', 'cmd+a', or 'BackSpace' into (modifiers, key)."""
    parts = [part.strip() for part in combo.split("+") if part.strip()]
    if not parts:
        raise ValueError(f"Empty key combo: {combo!r}")
    if len(parts) == 1:
        return ([], parts[0])
    return ([p.lower() for p in parts[:-1]], parts[-1])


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
    """Abstract OS display, input, clipboard, notification, and failure-screenshot backend."""

    platform_name: str = "unknown"
    uses_notification_log_env: bool = False
    select_all_combo: str = "ctrl+a"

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


def _window_title_rank(title: str, hint: str) -> int | None:
    folded = title.casefold()
    needle = hint.casefold()
    if not folded or not needle:
        return None
    if folded == needle:
        return 0
    if needle in folded:
        return 1
    return None


class LinuxX11Backend(PlatformBackend):
    """Drives real X11 pointer/keyboard input and inspects Xvfb window geometry."""

    platform_name = "linux"
    uses_notification_log_env = False
    select_all_combo = "ctrl+a"

    def __init__(self, display: str | None = None) -> None:
        self.display = display or os.environ.get("DISPLAY", ":99")

    def _env(self) -> dict[str, str]:
        env = dict(os.environ)
        env["DISPLAY"] = self.display
        return env

    def _run(
        self,
        args: list[str],
        *,
        check: bool = True,
        timeout: float = 10.0,
    ) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            args,
            env=self._env(),
            capture_output=True,
            text=True,
            check=check,
            timeout=timeout,
        )

    def find_window(
        self,
        *,
        pid: int | None = None,
        title_hint: str | None = None,
        client: DevToolsClient | None = None,
    ) -> WindowGeometry | None:
        del client
        pid_windows: list[str] = []
        if pid is not None:
            res = self._run(
                ["xdotool", "search", "--onlyvisible", "--pid", str(pid)],
                check=False,
            )
            if res.returncode == 0:
                pid_windows.extend(line.strip() for line in res.stdout.splitlines() if line.strip())
        if pid is not None and title_hint and pid_windows:
            matched = self._windows_matching_title(pid_windows, title_hint)
            found = self._first_sizable(matched)
            if found is not None:
                return found
            if title_hint.casefold() != "spark":
                return None
            return self._first_sizable(pid_windows)
        if pid_windows:
            return self._first_sizable(pid_windows)
        if not title_hint:
            return None
        res = self._run(
            ["xdotool", "search", "--onlyvisible", "--name", title_hint],
            check=False,
        )
        named: list[str] = []
        if res.returncode == 0:
            named.extend(line.strip() for line in res.stdout.splitlines() if line.strip())
        return self._first_sizable(named)

    def _window_title(self, wid: str) -> str:
        res = self._run(["xdotool", "getwindowname", wid], check=False)
        if res.returncode != 0:
            return ""
        return res.stdout.strip()

    def _windows_matching_title(self, wids: list[str], title_hint: str) -> list[str]:
        exact: list[str] = []
        partial: list[str] = []
        needle = title_hint.casefold()
        for wid in wids:
            title = self._window_title(wid).casefold()
            if not title:
                continue
            if title == needle:
                exact.append(wid)
            elif needle in title:
                partial.append(wid)
        return exact or partial

    def _first_sizable(self, wids: list[str]) -> WindowGeometry | None:
        for wid in reversed(wids):
            geom = self.window_geometry(wid)
            if geom is not None and geom.width >= 200 and geom.height >= 150:
                return geom
        return None

    def window_geometry(self, wid: str) -> WindowGeometry | None:
        res = self._run(["xwininfo", "-id", wid], check=False)
        if res.returncode != 0:
            return None
        out = res.stdout
        abs_x = _extract_int(out, r"Absolute upper-left X:\s*(-?\d+)")
        abs_y = _extract_int(out, r"Absolute upper-left Y:\s*(-?\d+)")
        width = _extract_int(out, r"Width:\s*(\d+)")
        height = _extract_int(out, r"Height:\s*(\d+)")
        if None in (abs_x, abs_y, width, height):
            return None
        return WindowGeometry(wid=wid, x=abs_x, y=abs_y, width=width, height=height)

    def focus_window(self, wid: str) -> None:
        self._run(["wmctrl", "-i", "-a", wid], check=False)
        self._run(["xdotool", "windowraise", wid], check=False)
        self._run(["xdotool", "windowactivate", "--sync", wid], check=False)
        time.sleep(0.08)

    def mouse_location(self) -> tuple[int, int]:
        res = self._run(["xdotool", "getmouselocation", "--shell"], check=False)
        if res.returncode != 0:
            return (0, 0)
        x = _extract_int(res.stdout, r"X=(\d+)") or 0
        y = _extract_int(res.stdout, r"Y=(\d+)") or 0
        return (x, y)

    def _smooth_move_screen(
        self,
        target_x: float,
        target_y: float,
        *,
        steps: int = 8,
        duration: float = 0.08,
    ) -> None:
        sx, sy = self.mouse_location()
        tx, ty = int(round(target_x)), int(round(target_y))
        if abs(tx - sx) <= 2 and abs(ty - sy) <= 2:
            self._run(["xdotool", "mousemove", str(tx), str(ty)], check=False)
            return
        step_sleep = duration / max(1, steps)
        for i in range(1, steps + 1):
            t = i / steps
            ix = int(round(sx + (tx - sx) * t))
            iy = int(round(sy + (ty - sy) * t))
            self._run(["xdotool", "mousemove", str(ix), str(iy)], check=False)
            time.sleep(step_sleep)
        self._run(["xdotool", "mousemove", str(tx), str(ty)], check=False)

    def smooth_move(
        self,
        x: float,
        y: float,
        *,
        win: WindowGeometry,
        client: DevToolsClient | None = None,
        steps: int = 8,
        duration: float = 0.08,
    ) -> None:
        del client
        self._smooth_move_screen(win.x + x, win.y + y, steps=steps, duration=duration)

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
        del client, window_label
        self._smooth_move_screen(win.x + x, win.y + y)
        time.sleep(0.03)
        self._run(["xdotool", "click", str(button)], check=True)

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
    ) -> None:
        del client
        self._smooth_move_screen(win.x + start_x, win.y + start_y)
        time.sleep(0.04)
        self._run(["xdotool", "mousedown", "1"], check=True)
        time.sleep(0.04)
        self._smooth_move_screen(win.x + end_x, win.y + end_y, steps=steps, duration=0.14)
        time.sleep(0.04)
        self._run(["xdotool", "mouseup", "1"], check=True)

    def scroll(
        self,
        x: float,
        y: float,
        *,
        clicks: int,
        win: WindowGeometry,
        client: DevToolsClient | None = None,
    ) -> None:
        del client
        self._smooth_move_screen(win.x + x, win.y + y)
        time.sleep(0.03)
        # X11 button 4 = scroll up, button 5 = scroll down.
        button = "5" if clicks > 0 else "4"
        repeat = str(abs(clicks))
        self._run(["xdotool", "click", "--repeat", repeat, "--delay", "30", button], check=True)

    def type_text(
        self,
        text: str,
        *,
        client: DevToolsClient | None = None,
        delay_ms: int = 20,
    ) -> None:
        del client
        for ch in text:
            self._run(
                ["xdotool", "type", "--clearmodifiers", "--delay", str(delay_ms), "--", ch],
                check=True,
            )
            time.sleep(0.01)

    def press_key(
        self,
        key_combo: str,
        *,
        client: DevToolsClient | None = None,
        window_label: str | None = None,
    ) -> None:
        del client, window_label
        self._run(["xdotool", "key", "--clearmodifiers", key_combo], check=True)

    def clipboard_read(self) -> str:
        res = self._run(["xclip", "-o", "-selection", "clipboard"], check=False, timeout=3.0)
        return res.stdout if res.returncode == 0 else ""

    def clipboard_write(self, text: str) -> None:
        proc = subprocess.Popen(
            ["xclip", "-i", "-selection", "clipboard"],
            env=self._env(),
            stdin=subprocess.PIPE,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        assert proc.stdin is not None
        proc.stdin.write(text.encode("utf-8"))
        proc.stdin.close()
        proc.wait(timeout=3.0)

    def screenshot(
        self,
        path: Path,
        *,
        region: WindowGeometry | None = None,
        client: DevToolsClient | None = None,
    ) -> Path | None:
        del client
        path.parent.mkdir(parents=True, exist_ok=True)
        cmd = ["ffmpeg", "-y", "-loglevel", "error", "-f", "x11grab"]
        if region is not None:
            w = max(2, region.width)
            h = max(2, region.height)
            cmd += ["-video_size", f"{w}x{h}", "-i", f"{self.display}+{region.x},{region.y}"]
        else:
            cmd += ["-video_size", "1360x900", "-i", f"{self.display}+0,0"]
        cmd += ["-frames:v", "1", str(path)]
        self._run(cmd, check=True, timeout=15.0)
        return path


class MacOSBackend(PlatformBackend):
    """Zero-TCC macOS backend using sanctioned own-window AppKit dispatch via DevTools + pbcopy."""

    platform_name = "macos"
    uses_notification_log_env = True
    select_all_combo = "cmd+a"

    def __init__(self) -> None:
        self._cursor: tuple[float, float] = (640.0, 410.0)

    def _inject(
        self,
        client: DevToolsClient | None,
        event: dict[str, object],
        *,
        window_label: str | None = None,
    ) -> None:
        if client is None:
            raise RuntimeError("MacOSBackend requires an active DevToolsClient for input dispatch")
        payload: dict[str, object] = {"type": "inject_input", "event": event}
        if window_label:
            payload["window_label"] = window_label
        client.command(payload)

    def find_window(
        self,
        *,
        pid: int | None = None,
        title_hint: str | None = None,
        client: DevToolsClient | None = None,
    ) -> WindowGeometry | None:
        del title_hint
        if client is None:
            return None
        try:
            res = client.nodes()
        except Exception:
            return None
        if res.frame_seq < 1 or res.viewport_width < 200 or res.viewport_height < 150:
            return None
        return WindowGeometry(
            wid=f"macos-pid:{pid or 0}",
            x=0,
            y=0,
            width=int(round(res.viewport_width)),
            height=int(round(res.viewport_height)),
        )

    def focus_window(self, wid: str) -> None:
        del wid
        # Own-window AppKit dispatch delivers directly to our NSView without requiring activation.

    def smooth_move(
        self,
        x: float,
        y: float,
        *,
        win: WindowGeometry,
        client: DevToolsClient | None = None,
        steps: int = 8,
        duration: float = 0.08,
        window_label: str | None = None,
    ) -> None:
        del win
        sx, sy = self._cursor
        if abs(x - sx) <= 2.0 and abs(y - sy) <= 2.0:
            self._inject(
                client,
                {"action": "mouse_move", "x": float(x), "y": float(y)},
                window_label=window_label,
            )
            self._cursor = (float(x), float(y))
            time.sleep(0.03)
            return
        step_sleep = duration / max(1, steps)
        for i in range(1, steps + 1):
            t = i / steps
            ix = sx + (x - sx) * t
            iy = sy + (y - sy) * t
            self._inject(
                client,
                {"action": "mouse_move", "x": float(ix), "y": float(iy)},
                window_label=window_label,
            )
            time.sleep(step_sleep)
        self._cursor = (float(x), float(y))
        time.sleep(0.03)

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
        self.smooth_move(
            x,
            y,
            win=win,
            client=client,
            steps=6,
            duration=0.06,
            window_label=window_label,
        )
        btn = button_int_to_name(button)
        self._inject(
            client,
            {"action": "mouse_down", "x": float(x), "y": float(y), "button": btn},
            window_label=window_label,
        )
        time.sleep(0.04)
        self._inject(
            client,
            {"action": "mouse_up", "x": float(x), "y": float(y), "button": btn},
            window_label=window_label,
        )
        time.sleep(0.05)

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
    ) -> None:
        self.smooth_move(start_x, start_y, win=win, client=client, steps=5, duration=0.05)
        self._inject(
            client,
            {"action": "mouse_down", "x": float(start_x), "y": float(start_y), "button": "left"},
        )
        time.sleep(0.05)
        self.smooth_move(end_x, end_y, win=win, client=client, steps=steps, duration=0.14)
        time.sleep(0.05)
        self._inject(
            client,
            {"action": "mouse_up", "x": float(end_x), "y": float(end_y), "button": "left"},
        )
        time.sleep(0.05)

    def scroll(
        self,
        x: float,
        y: float,
        *,
        clicks: int,
        win: WindowGeometry,
        client: DevToolsClient | None = None,
    ) -> None:
        self.smooth_move(x, y, win=win, client=client, steps=4, duration=0.04)
        # macOS NSEvent scrollingDeltaY < 0 scrolls content downward (revealing items below).
        step_delta = -3.0 if clicks > 0 else 3.0
        for _ in range(abs(clicks)):
            self._inject(
                client,
                {
                    "action": "scroll",
                    "x": float(x),
                    "y": float(y),
                    "delta_x": 0.0,
                    "delta_y": step_delta,
                },
            )
            time.sleep(0.04)

    def type_text(
        self,
        text: str,
        *,
        client: DevToolsClient | None = None,
        delay_ms: int = 20,
    ) -> None:
        # Send short chunks so the keypress HUD and live state stay responsive.
        chunk_delay = max(0.02, delay_ms / 1000.0)
        for ch in text:
            self._inject(client, {"action": "insert_text", "text": ch})
            time.sleep(chunk_delay)

    def press_key(
        self,
        key_combo: str,
        *,
        client: DevToolsClient | None = None,
        window_label: str | None = None,
    ) -> None:
        modifiers, key = parse_key_combo(key_combo)
        self._inject(
            client,
            {"action": "key_down", "key": key, "modifiers": modifiers},
            window_label=window_label,
        )
        time.sleep(0.03)
        self._inject(
            client,
            {"action": "key_up", "key": key, "modifiers": modifiers},
            window_label=window_label,
        )
        time.sleep(0.04)

    def clipboard_read(self) -> str:
        res = subprocess.run(
            ["pbpaste"],
            capture_output=True,
            text=True,
            check=False,
            timeout=3.0,
        )
        return res.stdout if res.returncode == 0 else ""

    def clipboard_write(self, text: str) -> None:
        subprocess.run(
            ["pbcopy"],
            input=text.encode("utf-8"),
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=True,
            timeout=3.0,
        )

    def screenshot(
        self,
        path: Path,
        *,
        region: WindowGeometry | None = None,
        client: DevToolsClient | None = None,
    ) -> Path | None:
        del region
        if client is None:
            return None
        trace = client.trace()
        frames = trace.get("frames") or []
        if not frames:
            return None
        png_b64 = str(frames[-1].get("png_base64", "")).strip()
        if not png_b64:
            return None
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(base64.b64decode(png_b64))
        return path


# Win32 virtual-key table kept at module level for unit testability on all OSes.
WIN32_VK_MAP: dict[str, int] = {
    "backspace": 0x08,
    "tab": 0x09,
    "return": 0x0D,
    "enter": 0x0D,
    "shift": 0x10,
    "ctrl": 0x11,
    "control": 0x11,
    "alt": 0x12,
    "escape": 0x1B,
    "esc": 0x1B,
    "space": 0x20,
    "pageup": 0x21,
    "pagedown": 0x22,
    "end": 0x23,
    "home": 0x24,
    "left": 0x25,
    "arrowleft": 0x25,
    "up": 0x26,
    "arrowup": 0x26,
    "right": 0x27,
    "arrowright": 0x27,
    "down": 0x28,
    "arrowdown": 0x28,
    "delete": 0x2E,
    "cmd": 0x5B,
    "win": 0x5B,
    "super": 0x5B,
}


def resolve_win32_vk(key: str) -> int | None:
    """Resolve a key name or single alphanumeric ASCII char into a Win32 virtual key code."""
    low = key.strip().lower()
    if low in WIN32_VK_MAP:
        return WIN32_VK_MAP[low]
    if len(low) == 1:
        code = ord(low)
        if ord("a") <= code <= ord("z"):
            return ord(low.upper())
        if ord("0") <= code <= ord("9"):
            return code
    return None


class WindowsBackend(PlatformBackend):
    """Native Win32 SendInput + EnumWindows + Win32 Clipboard backend (zero extra packages)."""

    platform_name = "windows"
    uses_notification_log_env = True
    select_all_combo = "ctrl+a"

    def __init__(self) -> None:
        self._user32 = ctypes.windll.user32  # type: ignore[attr-defined]
        self._kernel32 = ctypes.windll.kernel32  # type: ignore[attr-defined]
        self._init_dpi_awareness()
        self._init_prototypes()
        self._cursor_screen: tuple[int, int] = (640, 410)

    def _init_dpi_awareness(self) -> None:
        try:
            # DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = (DPI_AWARENESS_CONTEXT)-4
            self._user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
        except Exception:
            try:
                self._user32.SetProcessDPIAware()
            except Exception:
                pass

    def _init_prototypes(self) -> None:
        self._kernel32.GlobalAlloc.argtypes = [ctypes.c_uint, ctypes.c_size_t]
        self._kernel32.GlobalAlloc.restype = ctypes.c_void_p
        self._kernel32.GlobalLock.argtypes = [ctypes.c_void_p]
        self._kernel32.GlobalLock.restype = ctypes.c_void_p
        self._kernel32.GlobalUnlock.argtypes = [ctypes.c_void_p]
        self._kernel32.GlobalUnlock.restype = ctypes.c_int
        self._kernel32.GlobalFree.argtypes = [ctypes.c_void_p]
        self._kernel32.GlobalFree.restype = ctypes.c_void_p
        self._user32.GetClipboardData.argtypes = [ctypes.c_uint]
        self._user32.GetClipboardData.restype = ctypes.c_void_p
        self._user32.SetClipboardData.argtypes = [ctypes.c_uint, ctypes.c_void_p]
        self._user32.SetClipboardData.restype = ctypes.c_void_p
        self._user32.VkKeyScanW.argtypes = [ctypes.c_wchar]
        self._user32.VkKeyScanW.restype = ctypes.c_short

    def _window_geometry(self, hwnd: int) -> WindowGeometry | None:
        class RECT(ctypes.Structure):
            _fields_ = [
                ("left", ctypes.c_int32),
                ("top", ctypes.c_int32),
                ("right", ctypes.c_int32),
                ("bottom", ctypes.c_int32),
            ]

        class POINT(ctypes.Structure):
            _fields_ = [("x", ctypes.c_int32), ("y", ctypes.c_int32)]

        rect = RECT()
        if not self._user32.GetClientRect(ctypes.c_void_p(hwnd), ctypes.byref(rect)):
            return None
        width = int(rect.right - rect.left)
        height = int(rect.bottom - rect.top)
        if width < 200 or height < 150:
            return None
        pt = POINT(0, 0)
        if not self._user32.ClientToScreen(ctypes.c_void_p(hwnd), ctypes.byref(pt)):
            return None
        try:
            dpi = int(self._user32.GetDpiForWindow(ctypes.c_void_p(hwnd)))
            scale = dpi / 96.0 if dpi > 0 else 1.0
        except Exception:
            scale = 1.0
        return WindowGeometry(
            wid=str(hwnd),
            x=int(pt.x),
            y=int(pt.y),
            width=width,
            height=height,
            scale=scale,
        )

    def find_window(
        self,
        *,
        pid: int | None = None,
        title_hint: str | None = None,
        client: DevToolsClient | None = None,
    ) -> WindowGeometry | None:
        del client
        matches: list[tuple[int, WindowGeometry]] = []
        enum_proc = ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)  # type: ignore[attr-defined]

        def _cb(hwnd_val: int, _lparam: int) -> bool:
            if not self._user32.IsWindowVisible(ctypes.c_void_p(hwnd_val)):
                return True
            win_pid = ctypes.c_ulong(0)
            self._user32.GetWindowThreadProcessId(ctypes.c_void_p(hwnd_val), ctypes.byref(win_pid))
            owned = pid is not None and int(win_pid.value) == pid
            title = ""
            if title_hint or pid is None:
                length = self._user32.GetWindowTextLengthW(ctypes.c_void_p(hwnd_val))
                if length > 0:
                    buf = ctypes.create_unicode_buffer(length + 1)
                    self._user32.GetWindowTextW(ctypes.c_void_p(hwnd_val), buf, length + 1)
                    title = buf.value
            title_rank = _window_title_rank(title, title_hint) if title_hint else None
            geom = self._window_geometry(hwnd_val)
            if geom is None:
                return True
            if pid is not None and title_hint:
                if owned and title_rank is not None:
                    matches.append((title_rank, geom))
                elif owned:
                    matches.append((2, geom))
            elif owned or title_rank is not None:
                matches.append((0 if owned else 1, geom))
            return True

        cb_ref = enum_proc(_cb)
        self._user32.EnumWindows(cb_ref, 0)
        if not matches:
            return None
        if pid is not None and title_hint:
            titled = [item for item in matches if item[0] < 2]
            pool = titled or matches
            pool.sort(key=lambda item: item[0])
            return pool[0][1]
        matches.sort(key=lambda item: item[0])
        return matches[0][1]

    def focus_window(self, wid: str) -> None:
        hwnd = ctypes.c_void_p(int(wid))
        self._user32.ShowWindow(hwnd, 9)  # SW_RESTORE
        # Keep the window inside the primary virtual display if Windows cascaded it past the edge.
        geom = self._window_geometry(int(wid))
        if geom is not None:
            screen_w = max(1, int(self._user32.GetSystemMetrics(0)))
            screen_h = max(1, int(self._user32.GetSystemMetrics(1)))
            if geom.x < 0 or geom.y < 0 or geom.x + geom.width > screen_w or geom.y + geom.height > screen_h:
                # SWP_NOSIZE (0x0001) | SWP_NOZORDER (0x0004) | SWP_NOACTIVATE (0x0010)
                self._user32.SetWindowPos(hwnd, None, 0, 0, 0, 0, 0x0015)
        self._user32.BringWindowToTop(hwnd)
        self._user32.SetForegroundWindow(hwnd)
        time.sleep(0.05)

    def _to_screen(self, x: float, y: float, win: WindowGeometry) -> tuple[int, int]:
        return (
            int(round(win.x + x * win.scale)),
            int(round(win.y + y * win.scale)),
        )

    def _send_mouse_input(self, flags: int, dx: int = 0, dy: int = 0, mouse_data: int = 0) -> None:
        inp = _win32_make_mouse_input(flags=flags, dx=dx, dy=dy, mouse_data=mouse_data)
        self._user32.SendInput(1, ctypes.byref(inp), ctypes.sizeof(inp))

    def _send_key_input(self, *, vk: int = 0, scan: int = 0, flags: int = 0) -> None:
        inp = _win32_make_key_input(vk=vk, scan=scan, flags=flags)
        self._user32.SendInput(1, ctypes.byref(inp), ctypes.sizeof(inp))

    def _move_cursor_abs(self, sx: int, sy: int) -> None:
        screen_w = max(1, int(self._user32.GetSystemMetrics(0)))
        screen_h = max(1, int(self._user32.GetSystemMetrics(1)))
        self._user32.SetCursorPos(sx, sy)
        abs_x = int(round(sx * 65535.0 / max(1, screen_w - 1)))
        abs_y = int(round(sy * 65535.0 / max(1, screen_h - 1)))
        # MOUSEEVENTF_MOVE (0x0001) | MOUSEEVENTF_ABSOLUTE (0x8000)
        self._send_mouse_input(0x8001, dx=abs_x, dy=abs_y)
        self._cursor_screen = (sx, sy)

    def smooth_move(
        self,
        x: float,
        y: float,
        *,
        win: WindowGeometry,
        client: DevToolsClient | None = None,
        steps: int = 8,
        duration: float = 0.08,
    ) -> None:
        del client
        tx, ty = self._to_screen(x, y, win)
        sx, sy = self._cursor_screen
        if abs(tx - sx) <= 2 and abs(ty - sy) <= 2:
            self._move_cursor_abs(tx, ty)
            return
        step_sleep = duration / max(1, steps)
        for i in range(1, steps + 1):
            t = i / steps
            ix = int(round(sx + (tx - sx) * t))
            iy = int(round(sy + (ty - sy) * t))
            self._move_cursor_abs(ix, iy)
            time.sleep(step_sleep)
        self._move_cursor_abs(tx, ty)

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
        del window_label
        self.smooth_move(x, y, win=win, client=client)
        time.sleep(0.03)
        down_flag, up_flag = _win32_mouse_button_flags(button)
        self._send_mouse_input(down_flag)
        time.sleep(0.03)
        self._send_mouse_input(up_flag)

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
    ) -> None:
        self.smooth_move(start_x, start_y, win=win, client=client)
        time.sleep(0.04)
        self._send_mouse_input(0x0002)  # MOUSEEVENTF_LEFTDOWN
        time.sleep(0.04)
        self.smooth_move(end_x, end_y, win=win, client=client, steps=steps, duration=0.14)
        time.sleep(0.04)
        self._send_mouse_input(0x0004)  # MOUSEEVENTF_LEFTUP

    def scroll(
        self,
        x: float,
        y: float,
        *,
        clicks: int,
        win: WindowGeometry,
        client: DevToolsClient | None = None,
    ) -> None:
        self.smooth_move(x, y, win=win, client=client)
        time.sleep(0.03)
        # Positive `clicks` means scroll down -> negative WHEEL_DELTA (-120 per tick).
        delta = -120 if clicks > 0 else 120
        for _ in range(abs(clicks)):
            self._send_mouse_input(0x0800, mouse_data=delta)  # MOUSEEVENTF_WHEEL
            time.sleep(0.03)

    def type_text(
        self,
        text: str,
        *,
        client: DevToolsClient | None = None,
        delay_ms: int = 20,
    ) -> None:
        del client
        delay_s = max(0.01, delay_ms / 1000.0)
        for ch in text:
            vk_scan = int(self._user32.VkKeyScanW(ch))
            if vk_scan != -1 and (vk_scan >> 8) in (0, 1):
                vk = vk_scan & 0xFF
                need_shift = bool((vk_scan >> 8) & 1)
                if need_shift:
                    self._send_key_input(vk=0x10, flags=0)
                self._send_key_input(vk=vk, flags=0)
                self._send_key_input(vk=vk, flags=0x0002)  # KEYEVENTF_KEYUP
                if need_shift:
                    self._send_key_input(vk=0x10, flags=0x0002)
            else:
                # KEYEVENTF_UNICODE (0x0004) fallback for non-ASCII / layout-independent chars.
                code = ord(ch)
                self._send_key_input(scan=code, flags=0x0004)
                self._send_key_input(scan=code, flags=0x0004 | 0x0002)
            time.sleep(delay_s)

    def press_key(
        self,
        key_combo: str,
        *,
        client: DevToolsClient | None = None,
        window_label: str | None = None,
    ) -> None:
        del client, window_label
        modifiers, key = parse_key_combo(key_combo)
        mod_vks: list[int] = []
        for mod in modifiers:
            vk = resolve_win32_vk(mod)
            if vk is None:
                raise ValueError(f"Unsupported Win32 modifier: {mod!r}")
            mod_vks.append(vk)
        key_vk = resolve_win32_vk(key)
        if key_vk is None:
            raise ValueError(f"Unsupported Win32 key: {key!r}")

        for vk in mod_vks:
            self._send_key_input(vk=vk, flags=0)
        self._send_key_input(vk=key_vk, flags=0)
        time.sleep(0.02)
        self._send_key_input(vk=key_vk, flags=0x0002)
        for vk in reversed(mod_vks):
            self._send_key_input(vk=vk, flags=0x0002)

    def _open_clipboard_retry(self, retries: int = 10) -> bool:
        for _ in range(retries):
            if self._user32.OpenClipboard(None):
                return True
            time.sleep(0.02)
        return False

    def clipboard_read(self) -> str:
        if not self._open_clipboard_retry():
            return ""
        try:
            handle = self._user32.GetClipboardData(13)  # CF_UNICODETEXT
            if not handle:
                return ""
            ptr = self._kernel32.GlobalLock(handle)
            if not ptr:
                return ""
            try:
                return ctypes.wstring_at(ptr)
            finally:
                self._kernel32.GlobalUnlock(handle)
        finally:
            self._user32.CloseClipboard()

    def clipboard_write(self, text: str) -> None:
        if not self._open_clipboard_retry():
            raise RuntimeError("Failed to open Win32 clipboard")
        try:
            self._user32.EmptyClipboard()
            data = (text + "\0").encode("utf-16-le")
            hmem = self._kernel32.GlobalAlloc(0x0002, len(data))  # GMEM_MOVEABLE
            if not hmem:
                raise MemoryError("GlobalAlloc failed for Win32 clipboard")
            ptr = self._kernel32.GlobalLock(hmem)
            if not ptr:
                self._kernel32.GlobalFree(hmem)
                raise MemoryError("GlobalLock failed for Win32 clipboard")
            try:
                ctypes.memmove(ptr, data, len(data))
            finally:
                self._kernel32.GlobalUnlock(hmem)
            if not self._user32.SetClipboardData(13, hmem):  # CF_UNICODETEXT
                self._kernel32.GlobalFree(hmem)
                raise RuntimeError("SetClipboardData failed")
        finally:
            self._user32.CloseClipboard()

    def screenshot(
        self,
        path: Path,
        *,
        region: WindowGeometry | None = None,
        client: DevToolsClient | None = None,
    ) -> Path | None:
        del client
        from PIL import ImageGrab

        path.parent.mkdir(parents=True, exist_ok=True)
        bbox = None
        if region is not None:
            bbox = (region.x, region.y, region.x + region.width, region.y + region.height)
        img = ImageGrab.grab(bbox=bbox)
        img.save(path)
        return path


def _win32_mouse_button_flags(button: int) -> tuple[int, int]:
    if button == 3:
        return (0x0008, 0x0010)  # RIGHTDOWN, RIGHTUP
    if button == 2:
        return (0x0020, 0x0040)  # MIDDLEDOWN, MIDDLEUP
    return (0x0002, 0x0004)  # LEFTDOWN, LEFTUP


class _Win32MouseInput(ctypes.Structure):
    _fields_ = [
        ("dx", ctypes.c_int32),
        ("dy", ctypes.c_int32),
        ("mouseData", ctypes.c_uint32),
        ("dwFlags", ctypes.c_uint32),
        ("time", ctypes.c_uint32),
        ("dwExtraInfo", ctypes.c_size_t),
    ]


class _Win32KeybdInput(ctypes.Structure):
    _fields_ = [
        ("wVk", ctypes.c_uint16),
        ("wScan", ctypes.c_uint16),
        ("dwFlags", ctypes.c_uint32),
        ("time", ctypes.c_uint32),
        ("dwExtraInfo", ctypes.c_size_t),
    ]


class _Win32HardwareInput(ctypes.Structure):
    _fields_ = [
        ("uMsg", ctypes.c_uint32),
        ("wParamL", ctypes.c_uint16),
        ("wParamH", ctypes.c_uint16),
    ]


class _Win32InputUnion(ctypes.Union):
    _fields_ = [
        ("mi", _Win32MouseInput),
        ("ki", _Win32KeybdInput),
        ("hi", _Win32HardwareInput),
    ]


class _Win32Input(ctypes.Structure):
    _fields_ = [
        ("type", ctypes.c_uint32),
        ("u", _Win32InputUnion),
    ]


def _win32_make_mouse_input(*, flags: int, dx: int = 0, dy: int = 0, mouse_data: int = 0) -> _Win32Input:
    inp = _Win32Input()
    inp.type = 0  # INPUT_MOUSE
    inp.u.mi.dx = dx
    inp.u.mi.dy = dy
    inp.u.mi.mouseData = mouse_data & 0xFFFFFFFF
    inp.u.mi.dwFlags = flags
    inp.u.mi.time = 0
    inp.u.mi.dwExtraInfo = 0
    return inp


def _win32_make_key_input(*, vk: int = 0, scan: int = 0, flags: int = 0) -> _Win32Input:
    inp = _Win32Input()
    inp.type = 1  # INPUT_KEYBOARD
    inp.u.ki.wVk = vk
    inp.u.ki.wScan = scan
    inp.u.ki.dwFlags = flags
    inp.u.ki.time = 0
    inp.u.ki.dwExtraInfo = 0
    return inp


def create_platform_backend(platform_name: str | None = None) -> PlatformBackend:
    """Instantiate the appropriate OS backend for the current host platform."""
    plat = (platform_name or sys.platform).lower()
    if plat == "darwin" or plat.startswith("mac"):
        return MacOSBackend()
    if plat.startswith("win"):
        return WindowsBackend()
    return LinuxX11Backend()


def _extract_int(text: str, pattern: str) -> int | None:
    match = re.search(pattern, text)
    if match is None:
        return None
    return int(match.group(1))
