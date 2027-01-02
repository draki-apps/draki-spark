"""Object-oriented Spark desktop application driver owning process & multi-window pages."""

from __future__ import annotations

import shutil
import subprocess
import threading
from pathlib import Path
from typing import Any

from spark_bdd import config
from spark_bdd.artifacts import ScenarioArtifacts
from spark_bdd.devtools_client import DevToolsClient, LiveNode, LiveWindow
from spark_bdd.drivers._process import (
    RecordingMetrics,
    X11FallbackRecorder,
    allocate_ipc_endpoint,
    build_spark_env,
    export_devtools_recording,
    spawn_spark_process,
    terminate_process,
    wait_for_devtools_health,
)
from spark_bdd.fixture_builder import FixtureWorkspace
from spark_bdd.platform_backend import PlatformBackend, WindowGeometry, create_platform_backend

from .context_switcher_view import ContextSwitcherView
from .drawer_view import ActionDrawerView
from .launcher_page import LauncherPage
from .preview_view import PreviewPaneView
from .settings_page import SettingsWindowPage

_ACTIVE_APPS: list[SparkAppDriver] = []
_ACTIVE_LOCK = threading.Lock()


def cleanup_registered_apps() -> None:
    """Stop every live `SparkAppDriver` process registered in this Python process."""
    with _ACTIVE_LOCK:
        drivers = list(_ACTIVE_APPS)
    for driver in drivers:
        try:
            driver.stop()
        except Exception:
            pass
    with _ACTIVE_LOCK:
        _ACTIVE_APPS.clear()


class SparkAppDriver:
    """Owns the `spark` process lifecycle, DevTools client, recording export, and page objects."""

    def __init__(
        self,
        config_dir: Path | None = None,
        data_dir: Path | None = None,
        *,
        workspace: FixtureWorkspace | None = None,
        fixture_path: Path | None = None,
        binary: Path | None = None,
        log_path: Path | None = None,
        extra_env: dict[str, str] | None = None,
        platform_backend: PlatformBackend | None = None,
        record: bool = True,
    ) -> None:
        if workspace is not None:
            self.workspace: FixtureWorkspace | None = workspace
            self.config_dir = config_dir or workspace.config_dir
            self.data_dir = data_dir or workspace.data_dir
            self.fixture_path = fixture_path or workspace.fixture_path
        else:
            if config_dir is None or data_dir is None:
                raise ValueError("Provide either `workspace` or both `config_dir` and `data_dir`")
            self.workspace = None
            self.config_dir = config_dir
            self.data_dir = data_dir
            self.fixture_path = fixture_path
        self.binary = binary or config.gui_binary()
        self.log_path = log_path
        self.extra_env = dict(extra_env or {})
        self.platform = platform_backend or create_platform_backend()
        self.record = record

        self.port: int = 0
        self.endpoint: str = ""
        self.client: DevToolsClient | None = None
        self.window: WindowGeometry | None = None
        self._proc: subprocess.Popen[bytes] | None = None
        self._log_handle: Any = None
        self._x11_recorder = X11FallbackRecorder()

        self.launcher = LauncherPage(self)
        self.switcher = ContextSwitcherView(self)
        self.drawer = ActionDrawerView(self)
        self.preview = PreviewPaneView(self)
        self.settings = SettingsWindowPage(self)

    @property
    def is_running(self) -> bool:
        return self._proc is not None and self._proc.poll() is None

    def __enter__(self) -> SparkAppDriver:
        return self.launch()

    def __exit__(self, *_exc: object) -> None:
        self.stop()

    def launch(self, *, timeout: float = config.UI_TIMEOUT) -> SparkAppDriver:
        if self.workspace is not None and self.fixture_path == self.workspace.fixture_path:
            self.workspace.materialize()
        self.endpoint = allocate_ipc_endpoint()
        env = build_spark_env(
            endpoint=self.endpoint,
            config_dir=self.config_dir,
            data_dir=self.data_dir,
            fixture_path=self.fixture_path,
            record=self.record,
            extra_env=self.extra_env,
        )
        self._proc, self._log_handle = spawn_spark_process(
            self.binary,
            env=env,
            log_path=self.log_path,
        )
        with _ACTIVE_LOCK:
            _ACTIVE_APPS.append(self)
        try:
            self.client = DevToolsClient(self.endpoint)
            wait_for_devtools_health(
                self.client,
                endpoint=self.endpoint,
                timeout=timeout,
                ensure_alive=self.ensure_alive,
            )
            assert self._proc is not None
            self.window = self.platform.wait_for_window(
                pid=self._proc.pid,
                title_hint="Spark",
                timeout=timeout,
                client=self.client,
            )
            self.launcher.wait_for_node("spark-shell", timeout=timeout)
            if self.record:
                self._x11_recorder.start(self._proc.pid)
            return self
        except BaseException:
            self.stop()
            raise

    def ensure_alive(self) -> None:
        if self._proc is not None and self._proc.poll() is not None:
            tail = self.log_tail()
            raise AssertionError(f"spark exited unexpectedly with code {self._proc.returncode}.\n{tail}")

    def nodes(self) -> list[LiveNode]:
        if self.client is None:
            raise AssertionError("SparkAppDriver DevTools client is not connected")
        self.ensure_alive()
        return self.client.nodes().nodes

    def windows(self) -> list[LiveWindow]:
        if self.client is None:
            raise AssertionError("SparkAppDriver DevTools client is not connected")
        self.ensure_alive()
        return self.client.windows()

    def window_geometry(self, window_label: str = "main") -> WindowGeometry:
        title_hint = "Spark Settings" if window_label == "settings" else "Spark"
        pid = self._proc.pid if self._proc is not None else None
        geom = self.platform.find_window(pid=pid, title_hint=title_hint, client=self.client)
        if geom is not None:
            if window_label == "main":
                self.window = geom
            return geom
        if self.window is not None:
            return WindowGeometry(
                wid=window_label,
                x=self.window.x,
                y=self.window.y,
                width=self.window.width,
                height=self.window.height,
                scale=self.window.scale,
                label=window_label,
            )
        return WindowGeometry(wid=window_label, x=0, y=0, width=720, height=520, label=window_label)

    def all_visible_texts(self) -> list[str]:
        """Return every visible non-empty text string across all live windows."""
        return [node.text.strip() for node in self.nodes() if node.is_visible and node.text and node.text.strip()]

    def export_recording(self, *, video_path: Path, trace_path: Path) -> RecordingMetrics:
        metrics = export_devtools_recording(
            self.client,
            is_running=self.is_running,
            video_path=video_path,
            trace_path=trace_path,
        )
        if metrics.video_path is None:
            grabbed = self._x11_recorder.finish()
            if grabbed is not None and grabbed.is_file() and grabbed.stat().st_size > 0:
                video_path.parent.mkdir(parents=True, exist_ok=True)
                if grabbed.resolve() != video_path.resolve():
                    shutil.move(str(grabbed), video_path)
                metrics.video_path = video_path
                metrics.frame_count = max(metrics.frame_count, 1)
        else:
            self._x11_recorder.finish(discard=True)
        return metrics

    def export_scenario_artifacts(
        self,
        artifacts: ScenarioArtifacts,
        *,
        passed: bool,
    ) -> tuple[RecordingMetrics, Path | None]:
        """Export video to `videos/success/` or `videos/failed/`, trace, and failure PNG."""
        artifacts.drop_previous()
        screenshot: Path | None = None
        if not passed:
            screenshot = self.save_screenshot(artifacts.screenshot_path())
        video_path = artifacts.video_path(passed=passed)
        trace_path = artifacts.trace_path(passed=passed)
        metrics = self.export_recording(video_path=video_path, trace_path=trace_path)
        return metrics, screenshot

    def save_screenshot(self, path: Path, *, window: str | None = None) -> Path | None:
        if self.client is not None:
            try:
                return self.client.screenshot(path, window=window)
            except Exception:
                pass
        try:
            return self.platform.screenshot(path, region=self.window, client=self.client)
        except Exception as exc:
            print(f"[spark-bdd] screenshot failed: {exc}")
            return None

    def read_logs(self) -> str:
        if self.log_path is None or not self.log_path.is_file():
            return ""
        return self.log_path.read_text(encoding="utf-8", errors="replace")

    def log_tail(self, chars: int = 2000) -> str:
        return self.read_logs()[-chars:]

    def stop(self) -> None:
        with _ACTIVE_LOCK:
            if self in _ACTIVE_APPS:
                _ACTIVE_APPS.remove(self)
        proc = self._proc
        self._proc = None
        log_handle = self._log_handle
        self._log_handle = None
        client = self.client
        self.client = None
        endpoint = self.endpoint
        self.endpoint = ""
        self.port = 0
        self.window = None
        try:
            self._x11_recorder.finish(discard=True)
        except Exception:
            pass
        if client is not None:
            try:
                client.close()
            except Exception:
                pass
        try:
            terminate_process(proc)
        finally:
            if log_handle is not None:
                try:
                    log_handle.close()
                except Exception:
                    pass
            if endpoint.startswith("ipc://"):
                sock_path = Path(endpoint[len("ipc://") :])
                sock_path.unlink(missing_ok=True)
