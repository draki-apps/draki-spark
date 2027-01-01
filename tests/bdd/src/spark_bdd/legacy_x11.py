"""Optional legacy Linux X11 backend retained only for pre-v0.2.3 fallback."""

from __future__ import annotations

import os
import re
import subprocess
import time
from pathlib import Path
from typing import TYPE_CHECKING

from .platform_backend import PlatformBackend, WindowGeometry

if TYPE_CHECKING:
    from .devtools_client import DevToolsClient


class LegacyX11Backend(PlatformBackend):
    """Legacy X11 pointer/keyboard driver used only when explicitly opted in."""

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
        wids: list[str] = []
        if pid is not None:
            res = self._run(["xdotool", "search", "--onlyvisible", "--pid", str(pid)], check=False)
            if res.returncode == 0:
                wids.extend(line.strip() for line in res.stdout.splitlines() if line.strip())
        if not wids and title_hint:
            res = self._run(["xdotool", "search", "--onlyvisible", "--name", title_hint], check=False)
            if res.returncode == 0:
                wids.extend(line.strip() for line in res.stdout.splitlines() if line.strip())
        for wid in reversed(wids):
            geom = self._window_geometry(wid)
            if geom is not None and geom.width >= 200 and geom.height >= 150:
                return geom
        return None

    def _window_geometry(self, wid: str) -> WindowGeometry | None:
        res = self._run(["xwininfo", "-id", wid], check=False)
        if res.returncode != 0:
            return None
        abs_x = _extract_int(res.stdout, r"Absolute upper-left X:\s*(-?\d+)")
        abs_y = _extract_int(res.stdout, r"Absolute upper-left Y:\s*(-?\d+)")
        width = _extract_int(res.stdout, r"Width:\s*(\d+)")
        height = _extract_int(res.stdout, r"Height:\s*(\d+)")
        if None in (abs_x, abs_y, width, height):
            return None
        assert abs_x is not None and abs_y is not None and width is not None and height is not None
        return WindowGeometry(wid=wid, x=abs_x, y=abs_y, width=width, height=height)

    def focus_window(self, wid: str) -> None:
        self._run(["wmctrl", "-i", "-a", wid], check=False)
        self._run(["xdotool", "windowraise", wid], check=False)
        self._run(["xdotool", "windowactivate", "--sync", wid], check=False)
        time.sleep(0.08)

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
        del client, steps, duration
        self._run(["xdotool", "mousemove", str(int(round(win.x + x))), str(int(round(win.y + y)))], check=False)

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
        self.smooth_move(x, y, win=win)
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
        del client, steps
        self.smooth_move(start_x, start_y, win=win)
        self._run(["xdotool", "mousedown", "1"], check=True)
        self.smooth_move(end_x, end_y, win=win)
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
        self.smooth_move(x, y, win=win)
        button = "5" if clicks > 0 else "4"
        self._run(["xdotool", "click", "--repeat", str(abs(clicks)), "--delay", "30", button], check=True)

    def type_text(
        self,
        text: str,
        *,
        client: DevToolsClient | None = None,
        delay_ms: int = 20,
    ) -> None:
        del client
        self._run(["xdotool", "type", "--clearmodifiers", "--delay", str(delay_ms), "--", text], check=True)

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
        subprocess.run(
            ["xclip", "-i", "-selection", "clipboard"],
            env=self._env(),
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
        del client
        path.parent.mkdir(parents=True, exist_ok=True)
        size = f"{max(2, region.width)}x{max(2, region.height)}" if region else "1360x900"
        origin = f"{region.x},{region.y}" if region else "0,0"
        cmd = ["ffmpeg", "-y", "-loglevel", "error", "-f", "x11grab", "-video_size", size]
        cmd += ["-i", f"{self.display}+{origin}", "-frames:v", "1", str(path)]
        self._run(cmd, check=True, timeout=15.0)
        return path


def _extract_int(text: str, pattern: str) -> int | None:
    match = re.search(pattern, text)
    return int(match.group(1)) if match is not None else None
