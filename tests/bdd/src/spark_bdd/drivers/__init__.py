"""Object-oriented drivers for the Spark CLI, legacy launcher, and multi-window page objects."""

from .gui_launcher import GuiLauncherDriver, RecordingMetrics, cleanup_registered_launchers
from .pages import (
    ActionDrawerView,
    BasePage,
    LauncherPage,
    PreviewPaneView,
    SettingsWindowPage,
    SparkAppDriver,
    cleanup_registered_apps,
)
from .spark_cli import SparkCliDriver

__all__ = [
    "ActionDrawerView",
    "BasePage",
    "GuiLauncherDriver",
    "LauncherPage",
    "PreviewPaneView",
    "RecordingMetrics",
    "SettingsWindowPage",
    "SparkAppDriver",
    "SparkCliDriver",
    "cleanup_registered_apps",
    "cleanup_registered_launchers",
]
