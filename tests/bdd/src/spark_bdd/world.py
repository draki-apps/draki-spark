"""Per-scenario OO session coordinating workspace, MockHttpServer, and SparkAppDriver."""

from __future__ import annotations

import json
import shutil
import time
from pathlib import Path

from spark_bdd import config
from spark_bdd.artifacts import ScenarioArtifacts
from spark_bdd.drivers import (
    ActionDrawerView,
    ContextSwitcherView,
    LauncherPage,
    PreviewPaneView,
    RecordingMetrics,
    SettingsWindowPage,
    SparkAppDriver,
)
from spark_bdd.fixture_builder import FixtureWorkspace
from spark_bdd.fixture_presets import FixturePresets
from spark_bdd.i18n_audit import assert_no_broken_i18n_texts, catalog_parity_issues
from spark_bdd.mock_http import MockHttpServer


class ScenarioWorld:
    """Owns all per-scenario RAII resources and lazy Spark desktop launch."""

    def __init__(self, artifacts: ScenarioArtifacts) -> None:
        self.artifacts = artifacts
        self.workspace = FixtureWorkspace()
        self.presets = FixturePresets(self.workspace)
        self.http_server: MockHttpServer | None = None
        self.app: SparkAppDriver | None = None
        self.paths: dict[str, Path] = {}
        self.webdav_url: str = ""
        self.webdav_secret: str = ""
        self.webdav_user: str = ""
        self.webdav_prefix: str = "/dav"
        self.last_results: list[str] = []

    def ensure_http_server(self) -> MockHttpServer:
        if self.http_server is None:
            self.http_server = MockHttpServer().start()
        return self.http_server

    def start_webdav_server(self, prefix: str = "/dav", *, username: str, password: str) -> str:
        server = self.ensure_http_server()
        server.enable_webdav(prefix, username=username, password=password)
        self.webdav_prefix = prefix
        self.webdav_user = username
        self.webdav_secret = password
        self.webdav_url = server.url(prefix)
        return self.webdav_url

    def configure_webdav_in_settings(self) -> None:
        if not self.webdav_url:
            raise AssertionError("WebDAV mock server has not been started for this scenario")
        self.settings.configure_webdav(self.webdav_url, self.webdav_user, self.webdav_secret)

    def ensure_app_running(self) -> SparkAppDriver:
        if self.app is None:
            if not (self.workspace.config_dir / "hotkey.json").is_file():
                self.presets.mark_onboarding_done()
            self.app = SparkAppDriver(
                workspace=self.workspace,
                log_path=self.artifacts.log_path(),
                record=True,
            )
            self.app.launch()
            self.app.launcher.wait_ready()
        return self.app

    @property
    def launcher(self) -> LauncherPage:
        return self.ensure_app_running().launcher

    @property
    def switcher(self) -> ContextSwitcherView:
        return self.ensure_app_running().switcher

    @property
    def drawer(self) -> ActionDrawerView:
        return self.ensure_app_running().drawer

    @property
    def preview(self) -> PreviewPaneView:
        return self.ensure_app_running().preview

    @property
    def settings(self) -> SettingsWindowPage:
        return self.ensure_app_running().settings

    def browse_work_dir(self, *, timeout: float = config.UI_TIMEOUT) -> None:
        work_dir = self.workspace.work_dir.resolve()
        query = work_dir.as_posix().rstrip("/") + "/"
        self.launcher.search(query, trigger_pill=False)
        self.launcher.require_pill("Files", timeout=timeout)
        expected_entries = {entry.name for entry in work_dir.iterdir() if not entry.name.startswith(".")}
        deadline = time.monotonic() + timeout
        last_titles: list[str] = []
        last_searching = False
        while time.monotonic() < deadline:
            nodes = self.launcher.visible_nodes()
            last_searching = any(node.test_id == "spark-searching-pill" for node in nodes)
            last_titles = [
                node.text.strip()
                for node in nodes
                if node.test_id == "spark-result-title" and node.text and node.text.strip()
            ]
            settled = (
                (not last_titles)
                if not expected_entries
                else (bool(last_titles) and set(last_titles).issubset(expected_entries))
            )
            if not last_searching and settled:
                self.last_results = last_titles
                return
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(
            f"Directory listing for {query!r} did not settle "
            f"(expected subset of {sorted(expected_entries)!r}, "
            f"saw titles={last_titles!r}, searching={last_searching!r})"
        )

    def wait_first_result(self, expected: str, *, timeout: float = config.UI_TIMEOUT) -> list[str]:
        deadline = time.monotonic() + timeout
        last: list[str] = []
        while time.monotonic() < deadline:
            last = self.launcher.result_texts()
            if last and expected in last[0]:
                self.last_results = last
                return last
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Expected first result containing {expected!r}, saw {last!r}")

    def wait_result_title(self, expected: str, *, timeout: float = config.UI_TIMEOUT) -> list[str]:
        deadline = time.monotonic() + timeout
        last: list[str] = []
        while time.monotonic() < deadline:
            last = self.launcher.result_texts()
            if any(expected in row for row in last):
                self.last_results = last
                return last
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Expected a result title containing {expected!r}, saw {last!r}")

    def wait_mark_chips(self, expected_slots: list[str], *, timeout: float = config.UI_TIMEOUT) -> list[str]:
        wanted = [slot.strip().lower() for slot in expected_slots]
        deadline = time.monotonic() + timeout
        last: list[str] = []
        while time.monotonic() < deadline:
            last = self.launcher.mark_chip_slots()
            if all(slot in last for slot in wanted):
                return last
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Expected mark chips {wanted!r}, saw {last!r}")

    def wait_preview_image_in_single_window(self, *, timeout: float = config.UI_TIMEOUT) -> None:
        self.preview.wait_visible(timeout=timeout)
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if self.preview.has_image():
                self.assert_single_window()
                return
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError("Preview pane did not render an image element within timeout")

    def wait_directory_preview_entry(self, entry_name: str, *, timeout: float = config.UI_TIMEOUT) -> None:
        self.preview.wait_visible(timeout=timeout)
        deadline = time.monotonic() + timeout
        last: list[str] = []
        while time.monotonic() < deadline:
            last = self.preview.directory_entries()
            if any(entry_name in item for item in last):
                return
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Expected directory preview entry {entry_name!r}, saw {last!r}")

    def wait_path_pill(self, expected: str, *, timeout: float = config.UI_TIMEOUT) -> None:
        deadline = time.monotonic() + timeout
        last: str | None = None
        while time.monotonic() < deadline:
            last = self.launcher.path_pill_text()
            if last is not None and expected in last:
                return
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Expected path pill containing {expected!r}, saw {last!r}")

    def wait_buffer_pill(self, expected: str, *, timeout: float = config.UI_TIMEOUT) -> None:
        deadline = time.monotonic() + timeout
        last: str | None = None
        while time.monotonic() < deadline:
            last = self.launcher.buffer_pill_text()
            if last is not None and expected in last:
                return
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Expected buffer pill containing {expected!r}, saw {last!r}")

    def wait_grep_highlights(self, expected: str, *, timeout: float = config.UI_TIMEOUT) -> list[str]:
        self.launcher.wait_for_node("spark-grep-preview", timeout=timeout)
        deadline = time.monotonic() + timeout
        last: list[str] = []
        while time.monotonic() < deadline:
            last = self.preview.highlighted_grep_lines()
            if any(expected in line for line in last):
                return last
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Expected grep highlight containing {expected!r}, saw {last!r}")

    def wait_result_count(self, expected: int, *, timeout: float = config.UI_TIMEOUT) -> list[str]:
        deadline = time.monotonic() + timeout
        last: list[str] = []
        while time.monotonic() < deadline:
            last = self.launcher.result_texts()
            if len(last) == expected:
                self.last_results = last
                return last
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Expected exactly {expected} results, saw {len(last)}: {last!r}")

    def wait_result_precedes(self, first: str, second: str, *, timeout: float = config.UI_TIMEOUT) -> list[str]:
        deadline = time.monotonic() + timeout
        last: list[str] = []
        while time.monotonic() < deadline:
            last = self.launcher.result_texts()
            first_idx = next((idx for idx, row in enumerate(last) if first in row), None)
            second_idx = next((idx for idx, row in enumerate(last) if second in row), None)
            if first_idx is not None and second_idx is not None and first_idx < second_idx:
                self.last_results = last
                return last
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Expected result {first!r} before {second!r}, saw {last!r}")

    def wait_preference(self, key: str, expected: object, *, timeout: float = config.UI_TIMEOUT) -> None:
        prefs_path = self.workspace.config_dir / "preferences.json"
        deadline = time.monotonic() + timeout
        last: object = None
        while time.monotonic() < deadline:
            if prefs_path.is_file():
                try:
                    data = json.loads(prefs_path.read_text(encoding="utf-8"))
                except json.JSONDecodeError:
                    data = None
                if isinstance(data, dict):
                    last = data.get(key)
                    if last == expected:
                        return
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Expected preferences.json[{key!r}] == {expected!r}, saw {last!r}")

    def assert_normal_mode_leap_without_option_digits(self) -> None:
        self.launcher.wait_for_node("spark-leap-index")
        self.launcher.wait_for_node("spark-preview-leap")
        if self.launcher.has_option_digit_badges():
            raise AssertionError("Duplicate ⌥1-⌥5 badges must not render in Vim Normal mode")

    def wait_drawer_actions_contain(self, expected: str, *, timeout: float = config.UI_TIMEOUT) -> list[str]:
        deadline = time.monotonic() + timeout
        last: list[str] = []
        while time.monotonic() < deadline:
            last = self.drawer.visible_actions()
            if any(expected.casefold() in label.casefold() for label in last):
                return last
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Expected drawer action containing {expected!r}, saw {last!r}")

    def wait_snippet_preview(self, expected: str, *, timeout: float = config.UI_TIMEOUT) -> str:
        deadline = time.monotonic() + timeout
        last = ""
        while time.monotonic() < deadline:
            last = self.launcher.snippet_preview_text()
            if expected in last:
                return last
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Expected snippet preview containing {expected!r}, saw {last!r}")

    def wait_settings_marks(self, expected_slots: list[str], *, timeout: float = config.UI_TIMEOUT) -> list[str]:
        wanted = [slot.strip().lower() for slot in expected_slots]
        deadline = time.monotonic() + timeout
        last: list[str] = []
        while time.monotonic() < deadline:
            last = self.settings.mark_slots()
            if last == wanted:
                return last
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Expected settings mark slots {wanted!r}, saw {last!r}")

    def wait_settings_permission(
        self,
        title: str,
        expected_status: str,
        *,
        timeout: float = config.UI_TIMEOUT,
    ) -> None:
        deadline = time.monotonic() + timeout
        last: list[dict[str, str]] = []
        while time.monotonic() < deadline:
            last = self.settings.permission_rows()
            if any(title in row["title"] and row["status"] == expected_status for row in last):
                return
            time.sleep(config.POLL_INTERVAL)
        raise AssertionError(f"Expected permission {title!r}={expected_status!r}, saw {last!r}")

    def assert_single_window(self) -> None:
        windows = self.ensure_app_running().windows()
        visible = [win.label for win in windows if win.visible]
        if len(visible) != 1:
            raise AssertionError(f"Expected 1 visible window (in-window preview), saw {visible}")

    def assert_secret_never_rendered(self, secret: str) -> None:
        if not secret:
            raise AssertionError("Secret value to verify must be non-empty")
        texts = self.ensure_app_running().all_visible_texts()
        leaked = [text for text in texts if secret in text]
        if leaked:
            raise AssertionError(f"Secret value leaked into visible UI text: {leaked!r}")

    def assert_no_broken_i18n(self) -> None:
        parity = catalog_parity_issues()
        if parity:
            raise AssertionError(f"Locale catalog parity mismatch: {parity!r}")
        assert_no_broken_i18n_texts(self.ensure_app_running().all_visible_texts())

    def wait_for_webdav_put(self, *, timeout: float = 15.0) -> dict[str, object]:
        server = self.http_server
        if server is None:
            raise AssertionError("MockHttpServer is not running")
        deadline = time.monotonic() + timeout
        last_error = f"MockHttpServer did not receive a non-empty PUT under {self.webdav_prefix!r}"
        while time.monotonic() < deadline:
            puts = [req for req in server.requests(method="PUT", path_prefix=self.webdav_prefix) if req.body]
            if puts:
                raw_body = puts[-1].body.decode("utf-8", errors="replace")
                if self.webdav_secret and self.webdav_secret in raw_body:
                    raise AssertionError("WebDAV PUT payload leaked the WebDAV password")
                try:
                    payload = json.loads(raw_body)
                except json.JSONDecodeError as exc:
                    last_error = f"WebDAV PUT body was not valid JSON: {exc}"
                    time.sleep(0.1)
                    continue
                files = payload.get("files") if isinstance(payload, dict) else None
                if not isinstance(files, dict) or not files:
                    raise AssertionError(f"WebDAV PUT JSON missing non-empty `files` object: {payload!r}")
                if "webdav.json" in files:
                    raise AssertionError("WebDAV PUT payload must never upload `webdav.json` credentials")
                return payload
            time.sleep(0.1)
        raise AssertionError(last_error)

    def teardown(self, *, passed: bool) -> tuple[RecordingMetrics, Path | None, bool, str | None]:
        metrics = RecordingMetrics()
        screenshot: Path | None = None
        error: str | None = None
        final_passed = passed
        try:
            if self.app is not None:
                try:
                    metrics, screenshot = self.app.export_scenario_artifacts(self.artifacts, passed=passed)
                except Exception as exc:
                    error = f"Recording export failed: {exc}"
                    final_passed = False
                if final_passed:
                    has_mp4 = (
                        metrics.video_path is not None
                        and metrics.video_path.is_file()
                        and metrics.video_path.stat().st_size > 0
                    )
                    if not has_mp4 or metrics.frame_count <= 0:
                        final_passed = False
                        error = (
                            f"Screen recording invalid (video={metrics.video_path}, frames={metrics.frame_count})"
                        )
                if passed and not final_passed:
                    if metrics.video_path is not None and metrics.video_path.is_file():
                        metrics.video_path = self.artifacts.route_video(metrics.video_path, passed=False)
                    if metrics.trace_path is not None and metrics.trace_path.is_file():
                        failed_trace = self.artifacts.trace_path(passed=False)
                        if metrics.trace_path.resolve() != failed_trace.resolve():
                            shutil.move(str(metrics.trace_path), failed_trace)
                        metrics.trace_path = failed_trace
                    if screenshot is None and self.app.is_running:
                        screenshot = self.app.save_screenshot(self.artifacts.screenshot_path())
            elif final_passed:
                final_passed = False
                error = "Scenario never launched SparkAppDriver and produced no MP4 recording"
        finally:
            if self.app is not None:
                self.app.stop()
                self.app = None
            if self.http_server is not None:
                self.http_server.stop()
                self.http_server = None
            self.workspace.cleanup()
        return metrics, screenshot, final_passed, error
