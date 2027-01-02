"""Object-oriented desktop application driver and multi-window page objects for Spark."""

from ._process import RecordingMetrics
from .pages import (
    ActionDrawerView,
    BasePage,
    ContextSwitcherView,
    LauncherPage,
    PreviewPaneView,
    SettingsWindowPage,
    SparkAppDriver,
    cleanup_registered_apps,
)

__all__ = [
    "ActionDrawerView",
    "BasePage",
    "ContextSwitcherView",
    "LauncherPage",
    "PreviewPaneView",
    "RecordingMetrics",
    "SettingsWindowPage",
    "SparkAppDriver",
    "cleanup_registered_apps",
]
