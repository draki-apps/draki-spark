"""Per-scenario isolation, GUI recording, and BDD_STATUS updates."""

from __future__ import annotations

import atexit
import os
import shutil
import signal
import sys
import tempfile
import time
from pathlib import Path

BDD_ROOT = Path(__file__).resolve().parents[1]
SRC = BDD_ROOT / "src"
if str(SRC) not in sys.path:
    sys.path.insert(0, str(SRC))

# `{string}` / `{int}` are cucumber expressions. The default parse matcher
# treats `{string}` as `.+?`, which collides with longer sibling steps.
from behave.cucumber_expression import use_step_matcher_for_cucumber_expressions  # noqa: E402

use_step_matcher_for_cucumber_expressions()

from spark_bdd import config  # noqa: E402
from spark_bdd.artifacts import (  # noqa: E402
    ScenarioArtifacts,
    ScenarioRecord,
    generate_review_html,
)
from spark_bdd.drivers.gui_launcher import GuiLauncherDriver, cleanup_registered_launchers  # noqa: E402
from spark_bdd.drivers.spark_cli import SparkCliDriver  # noqa: E402
from spark_bdd.status_tracker import update_status_file  # noqa: E402


class IsolatedWorkspace:
    """Scratch config and data directories that never outlive the scenario."""

    live: list[IsolatedWorkspace] = []

    def __init__(self) -> None:
        self.root = Path(tempfile.mkdtemp(prefix="spark-bdd-"))
        self.config_dir = self.root / "config"
        self.data_dir = self.root / "data"
        self.config_dir.mkdir()
        self.data_dir.mkdir()
        IsolatedWorkspace.live.append(self)

    def close(self) -> None:
        shutil.rmtree(self.root, ignore_errors=True)
        if self in IsolatedWorkspace.live:
            IsolatedWorkspace.live.remove(self)

    @classmethod
    def close_all(cls) -> None:
        for workspace in list(cls.live):
            workspace.close()


def _force_cleanup(*_args: object) -> None:
    cleanup_registered_launchers()
    IsolatedWorkspace.close_all()


def before_all(context) -> None:
    atexit.register(_force_cleanup)
    for sig in (signal.SIGTERM, signal.SIGINT):
        try:
            previous = signal.getsignal(sig)

            def _handler(signum, frame, _previous=previous):
                _force_cleanup()
                if callable(_previous) and _previous not in (signal.SIG_DFL, signal.SIG_IGN):
                    _previous(signum, frame)
                raise SystemExit(128 + int(signum))

            signal.signal(sig, _handler)
        except Exception:
            pass
    context.artifacts_root = config.ensure_private_artifacts_dir(config.resolve_artifacts_dir())
    context.executed = {}


def before_scenario(context, scenario) -> None:
    context.workspace = IsolatedWorkspace()
    context.feature_rel = _feature_rel(scenario.feature.filename)
    context.scenario_started_at = time.monotonic()
    tags = set(getattr(scenario, "effective_tags", scenario.tags))
    # Behave tags are `Tag` strings. dataclasses.asdict deep-copies them and
    # Tag.__new__ requires a source line, so persist a plain str.
    context.shard = str(next((tag for tag in sorted(tags) if str(tag).startswith("bdd_")), "bdd"))
    context.scenario_artifacts = ScenarioArtifacts(
        context.artifacts_root,
        feature=context.feature_rel,
        scenario=scenario.name,
    )
    context.cli_driver = SparkCliDriver(context.workspace.config_dir, context.workspace.data_dir)
    context.gui_driver = None
    if "bdd_gui_launcher" in tags:
        context.gui_driver = GuiLauncherDriver(
            context.workspace.config_dir,
            context.workspace.data_dir,
            log_path=context.scenario_artifacts.log_path(),
        )
        context.gui_driver.launch()


def after_scenario(context, scenario) -> None:
    passed = getattr(scenario.status, "name", str(scenario.status)) == "passed"
    started = getattr(context, "scenario_started_at", time.monotonic())
    duration_s = time.monotonic() - started
    artifacts = getattr(context, "scenario_artifacts", None)
    gui: GuiLauncherDriver | None = getattr(context, "gui_driver", None)
    error = None
    frames = clicks = events = 0
    saved_video = saved_trace = screenshot = None
    if artifacts is not None:
        artifacts.drop_previous()
    try:
        if gui is not None and artifacts is not None:
            video_path = artifacts.video_path(passed=passed)
            trace_path = artifacts.trace_path(passed=passed)
            if not passed:
                screenshot = gui.save_screenshot(artifacts.screenshot_path())
            try:
                metrics = gui.export_recording(video_path=video_path, trace_path=trace_path)
                frames = metrics.frame_count
                clicks = metrics.click_count
                events = metrics.event_count
                saved_video = metrics.video_path
                saved_trace = metrics.trace_path
            except Exception as exc:
                error = f"Recording export failed: {exc}"
                passed = False
            if passed and (saved_video is None or not saved_video.is_file()):
                passed = False
                error = "screen recording produced no MP4"
    finally:
        if gui is not None:
            gui.stop()
        workspace = getattr(context, "workspace", None)
        if workspace is not None:
            workspace.close()
    if artifacts is None:
        return
    if not passed and error is None:
        error = _scenario_error(scenario)
    log_path = artifacts.log_path()
    artifacts.record_result(
        ScenarioRecord(
            feature=str(context.feature_rel),
            scenario=str(scenario.name),
            shard=str(getattr(context, "shard", "")),
            platform=config.current_platform(),
            passed=passed,
            duration_s=duration_s,
            frame_count=frames,
            click_count=clicks,
            event_count=events,
            video_rel=_relative(saved_video, context.artifacts_root),
            trace_rel=_relative(saved_trace, context.artifacts_root),
            screenshot_rel=_relative(screenshot, context.artifacts_root),
            log_rel=_relative(log_path if log_path.is_file() else None, context.artifacts_root),
            error=error,
        )
    )
    context.executed[(str(context.feature_rel), str(scenario.name))] = passed


def after_all(context) -> None:
    _force_cleanup()
    root = getattr(context, "artifacts_root", None)
    if root is not None:
        review = generate_review_html(root)
        print(f"[spark-bdd] Video review dashboard written to {review}")
    executed = getattr(context, "executed", {})
    if not executed:
        return
    if os.environ.get("SPARK_BDD_UPDATE_STATUS") == "1":
        passed = sum(1 for ok in executed.values() if ok)
        note = f"{config.current_platform()} run ({passed}/{len(executed)} passed)"
        status_file = update_status_file(
            platform=config.current_platform(),
            executed=executed,
            summary_note=note,
        )
        print(f"[spark-bdd] Status tracker updated: {status_file}")


def _feature_rel(filename: str) -> str:
    path = Path(filename)
    try:
        return path.resolve().relative_to(BDD_ROOT.resolve()).as_posix()
    except ValueError:
        return f"features/{path.name}"


def _relative(path: Path | None, root: Path) -> str | None:
    if path is None or not path.exists():
        return None
    try:
        return path.resolve().relative_to(root.resolve()).as_posix()
    except ValueError:
        return str(path)


def _scenario_error(scenario) -> str | None:
    for step in scenario.steps:
        if getattr(step.status, "name", str(step.status)) == "failed" and step.error_message:
            return f"{step.keyword} {step.name}\n{step.error_message}"
    return None
