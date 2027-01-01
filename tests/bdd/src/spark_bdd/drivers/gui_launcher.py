"""Drives the compiled Draki Spark GPUI window through DevTools and OS input."""

from __future__ import annotations

import os
import shutil
import signal
import socket
import subprocess
import sys
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from spark_bdd import config
from spark_bdd.devtools_client import DevToolsClient, LiveNode
from spark_bdd.platform_backend import PlatformBackend, WindowGeometry, create_platform_backend

_ACTIVE: list[GuiLauncherDriver] = []


def cleanup_registered_launchers() -> None:
    for driver in list(_ACTIVE):
        try:
            driver.stop()
        except Exception:
            pass
    _ACTIVE.clear()


def _free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return int(sock.getsockname()[1])


@dataclass
class RecordingMetrics:
    frame_count: int = 0
    click_count: int = 0
    event_count: int = 0
    duration_ms: int = 0
    video_path: Path | None = None
    trace_path: Path | None = None


class GuiLauncherDriver:
    """Launches `spark` with DevTools recording inside an isolated config/data dir."""

    def __init__(
        self,
        config_dir: Path,
        data_dir: Path,
        *,
        binary: Path | None = None,
        log_path: Path | None = None,
        platform_backend: PlatformBackend | None = None,
    ) -> None:
        self.config_dir = config_dir
        self.data_dir = data_dir
        self.binary = binary or config.gui_binary()
        self.log_path = log_path
        self.platform = platform_backend or create_platform_backend()
        self.port = 0
        self.client: DevToolsClient | None = None
        self.window: WindowGeometry | None = None
        self._proc: subprocess.Popen[bytes] | None = None
        self._log_handle: Any = None
        self._ffmpeg: subprocess.Popen[bytes] | None = None
        self._ffmpeg_path: Path | None = None

    @property
    def is_running(self) -> bool:
        return self._proc is not None and self._proc.poll() is None

    def launch(self, *, timeout: float = config.UI_TIMEOUT) -> None:
        if not self.binary.is_file():
            raise FileNotFoundError(f"spark binary not found at {self.binary}. Compile it before GUI scenarios.")
        self.port = _free_port()
        export_dir = config.ensure_private_artifacts_dir(config.ARTIFACTS_DIR)
        env = dict(os.environ)
        env.update(
            {
                "DRAKI_DEVTOOLS": "1",
                "DRAKI_DEVTOOLS_PORT": str(self.port),
                "DRAKI_DEVTOOLS_RECORD": "1",
                "DRAKI_DEVTOOLS_RECORD_FPS": str(config.RECORD_FPS),
                "DRAKI_DEVTOOLS_OVERLAY": "1",
                "DRAKI_DEVTOOLS_EXPORT_DIR": str(export_dir),
                "SPARK_CONFIG_DIR": str(self.config_dir),
                "SPARK_DATA_DIR": str(self.data_dir),
            }
        )
        if self.log_path is not None:
            self.log_path.parent.mkdir(parents=True, exist_ok=True)
            self._log_handle = self.log_path.open("wb")
            output: Any = self._log_handle
        else:
            output = subprocess.DEVNULL
        popen_kwargs: dict[str, Any] = {
            "env": env,
            "stdout": output,
            "stderr": subprocess.STDOUT,
        }
        if sys.platform == "win32":
            popen_kwargs["creationflags"] = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
        else:
            popen_kwargs["start_new_session"] = True
        self._proc = subprocess.Popen([str(self.binary)], **popen_kwargs)
        _ACTIVE.append(self)
        self.client = DevToolsClient(f"http://127.0.0.1:{self.port}")
        self._wait_for_health(timeout=timeout)
        assert self._proc is not None
        self.window = self.platform.wait_for_window(
            pid=self._proc.pid,
            title_hint="Spark",
            timeout=timeout,
            client=self.client,
        )
        self.wait_for_node("spark-shell", timeout=timeout)
        self._start_ffmpeg()

    def wait_until_ready(self) -> None:
        self.wait_for_node("spark-shell")
        self.wait_for_node("spark-query")
        self.wait_for_node("spark-results")
        deadline = time.monotonic() + config.UI_TIMEOUT
        settled_at: float | None = None
        while time.monotonic() < deadline:
            nodes = self.nodes()
            if any(node.test_id == "spark-onboarding-dismiss-btn" and node.is_visible for node in nodes):
                self.click("spark-onboarding-dismiss-btn")
                self.wait_until_gone("spark-onboarding-dialog")
                return
            searching = any(
                (node.test_id == "spark-searching-pill" or node.text == "Searching…") and node.is_visible
                for node in nodes
            )
            bootstrapped = any(node.test_id == "spark-status" and node.is_visible for node in nodes)
            if not searching and bootstrapped:
                if settled_at is None:
                    settled_at = time.monotonic()
                elif time.monotonic() - settled_at >= 0.45:
                    return
            time.sleep(config.POLL_INTERVAL)

    def type_query(self, text: str) -> None:
        if any(node.test_id == "spark-clear-trigger-btn" and node.is_visible for node in self.nodes()):
            self.click("spark-clear-trigger-btn")
            self.wait_until_gone("spark-clear-trigger-btn", timeout=5.0)
        if any(node.test_id == "spark-clear-btn" and node.is_visible for node in self.nodes()):
            self.click("spark-clear-btn")
            self.wait_until_gone("spark-clear-btn", timeout=5.0)
        self.click("spark-query")
        self.platform.press_key(self.platform.select_all_combo, client=self.client)
        time.sleep(0.05)
        self.platform.press_key("BackSpace", client=self.client)
        time.sleep(0.05)
        if text:
            head, sep, tail = text.partition(" ")
            if sep and head.isalpha() and len(head) <= 5:
                self.platform.type_text(head + sep, client=self.client, delay_ms=30)
                self.wait_for_node("spark-trigger-pill", timeout=5.0)
                time.sleep(0.1)
                if tail:
                    self.platform.type_text(tail, client=self.client, delay_ms=30)
            else:
                self.platform.type_text(text, client=self.client, delay_ms=30)
        time.sleep(0.2)

    def click(self, test_id: str) -> LiveNode:
        node = self.wait_for_node(test_id)
        window_label = node.window_label
        window = self._refresh_window(window_label)
        self.platform.focus_window(window.wid)
        x_pos, y_pos = node.center
        self.platform.click(
            x_pos,
            y_pos,
            win=window,
            client=self.client,
            window_label=window_label,
        )
        time.sleep(0.15)
        return node

    def press_escape(self) -> None:
        overlay = next(
            (node for node in self.nodes() if node.test_id == "spark-settings-overlay" and node.is_visible),
            None,
        )
        window_label = "settings" if overlay is not None else None
        window = self._refresh_window(window_label)
        self.platform.focus_window(window.wid)
        self.platform.press_key("Escape", client=self.client, window_label=window_label)
        time.sleep(0.2)

    def open_settings(self) -> None:
        if any(node.test_id == "spark-onboarding-dismiss-btn" and node.is_visible for node in self.nodes()):
            self.click("spark-onboarding-dismiss-btn")
            self.wait_until_gone("spark-onboarding-dialog")
        self.click("spark-settings-btn")
        self.wait_for_node("spark-settings-overlay")
        assert self._proc is not None
        self.platform.wait_for_window(
            pid=self._proc.pid,
            title_hint="Spark Settings",
            timeout=config.UI_TIMEOUT,
            client=self.client,
        )

    def choose_themes(self) -> None:
        self.click("spark-theme-light")
        self.click("spark-theme-dark")
        self.wait_for_node("spark-theme-dark")

    def open_settings_tab(self, test_id: str) -> None:
        self.click(test_id)
        if test_id == "spark-tab-plugins":
            self.wait_for_node("spark-plugin-name")
        elif test_id == "spark-tab-general":
            self.wait_for_node("spark-theme-dark")
        else:
            self.wait_for_node(test_id)

    def toggle_plugin_off_and_on(self, name: str) -> None:
        self.open_settings_tab("spark-tab-plugins")
        self._flip_plugin(name, current="ON", expected="OFF")
        self._flip_plugin(name, current="OFF", expected="ON")

    def require_pill(self, label: str) -> None:
        self.wait_for_node("spark-trigger-pill")
        self.wait_for_text(label)

    def require_text(self, text: str) -> None:
        self.wait_for_text(text)

    def require_path_actions(self) -> None:
        self.wait_for_node("spark-path-bar")
        if any(node.test_id == "spark-reveal-btn" and node.is_visible for node in self.nodes()):
            self.wait_for_node("spark-reveal-btn")
            self.wait_for_text("Reveal")
            self.wait_for_text("Copy Path")
            return
        self.wait_for_node("spark-secondary-1")
        self.wait_for_node("spark-secondary-2")

    def require_settings_closed(self) -> None:
        self.wait_until_gone("spark-settings-overlay")
        self.wait_for_node("spark-query")

    def nodes(self) -> list[LiveNode]:
        if self.client is None:
            raise AssertionError("launcher DevTools client is not connected")
        self._ensure_alive()
        return self.client.nodes().nodes

    def wait_for_node(self, test_id: str, *, timeout: float = config.UI_TIMEOUT) -> LiveNode:
        deadline = time.monotonic() + timeout
        seen: list[str] = []
        while time.monotonic() < deadline:
            current = self.nodes()
            match = next((node for node in current if node.test_id == test_id and node.is_visible), None)
            if match is not None:
                return match
            seen = sorted({node.test_id for node in current if node.test_id})
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"data-testid={test_id!r} not visible within {timeout:.1f}s. Saw {seen}")

    def wait_for_text(self, text: str, *, timeout: float = config.UI_TIMEOUT) -> LiveNode:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            match = next(
                (node for node in self.nodes() if node.text and text in node.text and node.is_visible),
                None,
            )
            if match is not None:
                return match
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"visible text {text!r} did not appear within {timeout:.1f}s")

    def wait_until_gone(self, test_id: str, *, timeout: float = config.UI_TIMEOUT) -> None:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if not any(node.test_id == test_id and node.is_visible for node in self.nodes()):
                return
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"data-testid={test_id!r} stayed visible for {timeout:.1f}s")

    def export_recording(self, *, video_path: Path, trace_path: Path) -> RecordingMetrics:
        metrics = RecordingMetrics()
        if self.client is not None and self.is_running:
            time.sleep(0.35)
            try:
                snapshot = self.client.command({"type": "record_stop"})
                recorder = snapshot.get("recorder", {})
                metrics.frame_count = int(recorder.get("frame_count", 0))
                metrics.click_count = int(recorder.get("click_count", 0))
                metrics.event_count = int(recorder.get("event_count", 0))
                metrics.duration_ms = int(recorder.get("duration_ms", 0))
            except Exception as exc:
                print(f"[spark-bdd] record_stop warning: {exc}")
            trace_path.parent.mkdir(parents=True, exist_ok=True)
            try:
                self.client.export_recording(fmt="trace", path=trace_path, draw_cursor=True)
                if trace_path.is_file() and trace_path.stat().st_size > 0:
                    metrics.trace_path = trace_path
            except Exception as exc:
                print(f"[spark-bdd] trace export warning: {exc}")
            if metrics.frame_count > 0:
                video_path.parent.mkdir(parents=True, exist_ok=True)
                try:
                    self.client.export_recording(fmt="mp4", path=video_path, draw_cursor=True)
                    if video_path.is_file() and video_path.stat().st_size > 0:
                        metrics.video_path = video_path
                except Exception as exc:
                    print(f"[spark-bdd] mp4 export warning: {exc}")
        if metrics.video_path is None:
            grabbed = self._finish_ffmpeg()
            if grabbed is not None and grabbed.is_file() and grabbed.stat().st_size > 0:
                video_path.parent.mkdir(parents=True, exist_ok=True)
                if grabbed.resolve() != video_path.resolve():
                    shutil.move(str(grabbed), video_path)
                metrics.video_path = video_path
        else:
            self._finish_ffmpeg(discard=True)
        return metrics

    def save_screenshot(self, path: Path) -> Path | None:
        try:
            return self.platform.screenshot(path, region=self.window, client=self.client)
        except Exception as exc:
            print(f"[spark-bdd] screenshot failed: {exc}")
            return None

    def read_logs(self) -> str:
        if self.log_path is None or not self.log_path.is_file():
            return ""
        return self.log_path.read_text(encoding="utf-8", errors="replace")

    def stop(self) -> None:
        if self in _ACTIVE:
            _ACTIVE.remove(self)
        self._finish_ffmpeg(discard=True)
        if self.client is not None:
            try:
                self.client.close()
            except Exception:
                pass
            self.client = None
        if self._proc is not None and self._proc.poll() is None:
            if sys.platform == "win32":
                self._proc.terminate()
            else:
                os.killpg(self._proc.pid, signal.SIGTERM)
            try:
                self._proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                if sys.platform == "win32":
                    self._proc.kill()
                else:
                    os.killpg(self._proc.pid, signal.SIGKILL)
                self._proc.wait(timeout=3)
        self._proc = None
        if self._log_handle is not None:
            self._log_handle.close()
            self._log_handle = None

    def _flip_plugin(self, name: str, *, current: str, expected: str) -> None:
        anchor = self.wait_for_text(name)
        button = self._nearest_plugin_toggle(current, y_pos=anchor.y, min_x=anchor.x)
        window_label = button.window_label or anchor.window_label
        window = self._refresh_window(window_label)
        self.platform.focus_window(window.wid)
        x_pos, y_pos = button.center
        self.platform.click(
            x_pos,
            y_pos,
            win=window,
            client=self.client,
            window_label=window_label,
        )
        deadline = time.monotonic() + config.UI_TIMEOUT
        while time.monotonic() < deadline:
            refreshed_anchor = self.wait_for_text(name)
            try:
                self._nearest_plugin_toggle(
                    expected,
                    y_pos=refreshed_anchor.y,
                    min_x=refreshed_anchor.x,
                )
                return
            except AssertionError:
                time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"{name} did not switch from {current} to {expected}")

    def _nearest_plugin_toggle(
        self,
        state: str,
        *,
        y_pos: float,
        min_x: float,
        max_dy: float = 28.0,
    ) -> LiveNode:
        test_id = {"ON": "spark-plugin-enabled", "OFF": "spark-plugin-disabled"}.get(state)
        matches = [
            node
            for node in self.nodes()
            if node.is_visible
            and node.x >= min_x - 4
            and abs(node.y - y_pos) <= max_dy
            and ((test_id is not None and node.test_id == test_id) or node.text == state)
        ]
        if not matches:
            raise AssertionError(f"no visible {state!r} plugin toggle within ±{max_dy:.0f}px of y={y_pos:.0f}")
        matches.sort(key=lambda node: abs(node.y - y_pos))
        return matches[0]

    def _nearest_text(
        self,
        text: str,
        *,
        y_pos: float,
        min_x: float,
        max_dy: float = 28.0,
    ) -> LiveNode:
        matches = [
            node
            for node in self.nodes()
            if node.text == text and node.is_visible and node.x >= min_x - 4 and abs(node.y - y_pos) <= max_dy
        ]
        if not matches:
            raise AssertionError(f"no visible {text!r} control within ±{max_dy:.0f}px of y={y_pos:.0f}")
        matches.sort(key=lambda node: abs(node.y - y_pos))
        return matches[0]

    def _refresh_window(self, window_label: str | None = None) -> WindowGeometry:
        if self._proc is None:
            raise AssertionError("launcher is not running")
        title_hint = "Spark Settings" if window_label == "settings" else "Spark"
        geometry = self.platform.find_window(
            pid=self._proc.pid,
            title_hint=title_hint,
            client=self.client,
        )
        if geometry is not None:
            self.window = geometry
        if self.window is None:
            raise AssertionError("launcher window is not mapped")
        return self.window

    def _ensure_alive(self) -> None:
        if self._proc is not None and self._proc.poll() is not None:
            tail = self.read_logs()[-2000:]
            raise AssertionError(f"spark exited with code {self._proc.returncode}.\n{tail}")

    def _wait_for_health(self, *, timeout: float) -> None:
        if self.client is None:
            raise AssertionError("DevTools client was not created")
        deadline = time.monotonic() + timeout
        last_error: Exception | None = None
        while time.monotonic() < deadline:
            self._ensure_alive()
            try:
                payload = self.client.health()
                if payload.get("ok") is True:
                    return
            except Exception as exc:
                last_error = exc
            time.sleep(0.1)
        raise AssertionError(f"DevTools health on port {self.port} was not ready: {last_error}")

    def _start_ffmpeg(self) -> None:
        if not sys.platform.startswith("linux") or not os.environ.get("DISPLAY"):
            return
        if shutil.which("ffmpeg") is None:
            return
        path = config.ARTIFACTS_DIR / "videos" / f"x11grab-{self.port}.mp4"
        path.parent.mkdir(parents=True, exist_ok=True)
        display = os.environ.get("DISPLAY", ":99")
        command = [
            "ffmpeg",
            "-y",
            "-loglevel",
            "error",
            "-f",
            "x11grab",
            "-framerate",
            str(config.RECORD_FPS),
            "-video_size",
            "1360x900",
            "-i",
            display,
            "-pix_fmt",
            "yuv420p",
            str(path),
        ]
        self._ffmpeg = subprocess.Popen(
            command,
            stdin=subprocess.PIPE,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        self._ffmpeg_path = path

    def _finish_ffmpeg(self, *, discard: bool = False) -> Path | None:
        proc = self._ffmpeg
        path = self._ffmpeg_path
        self._ffmpeg = None
        self._ffmpeg_path = None
        if proc is not None and proc.poll() is None:
            if proc.stdin is not None:
                try:
                    proc.stdin.write(b"q")
                    proc.stdin.close()
                except Exception:
                    proc.send_signal(signal.SIGINT)
            try:
                proc.wait(timeout=8)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=3)
        if discard and path is not None and path.exists():
            path.unlink()
            return None
        return path
