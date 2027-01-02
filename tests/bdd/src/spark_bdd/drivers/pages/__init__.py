"""Object-oriented page objects for the Spark GPUI launcher and settings windows."""

from .base_page import BasePage
from .context_switcher_view import ContextSwitcherView
from .drawer_view import ActionDrawerView
from .launcher_page import LauncherPage
from .preview_view import PreviewPaneView
from .settings_page import SettingsWindowPage
from .spark_app import SparkAppDriver, cleanup_registered_apps

__all__ = [
    "ActionDrawerView",
    "BasePage",
    "ContextSwitcherView",
    "LauncherPage",
    "PreviewPaneView",
    "SettingsWindowPage",
    "SparkAppDriver",
    "cleanup_registered_apps",
]
