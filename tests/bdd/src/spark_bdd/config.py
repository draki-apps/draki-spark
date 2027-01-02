"""Runtime paths for the Draki Spark BDD suite."""

from __future__ import annotations

import os
import sys
import tempfile
from pathlib import Path

BDD_ROOT = Path(__file__).resolve().parents[2]
REPO_ROOT = BDD_ROOT.parents[1]

SHARDS = (
    "core_search",
    "files_and_grep",
    "vim_marks_drawer",
    "plugins_mocked_io",
    "settings_and_sync",
)


def _env_first(*names: str, default: str = "") -> str:
    for name in names:
        value = os.environ.get(name, "").strip()
        if value:
            return value
    return default


RECORD_FPS = max(1, min(60, int(_env_first("SPARK_BDD_FPS", "DRAKI_BDD_FPS", default="15"))))
UI_TIMEOUT = float(_env_first("SPARK_BDD_TIMEOUT", "DRAKI_BDD_TIMEOUT", default="25"))
POLL_INTERVAL = float(os.environ.get("SPARK_BDD_POLL_INTERVAL", "0.08"))
COMMAND_TIMEOUT = float(os.environ.get("SPARK_BDD_COMMAND_TIMEOUT", "180"))
EXPORT_TIMEOUT = float(_env_first("SPARK_BDD_EXPORT_TIMEOUT", "DRAKI_BDD_EXPORT_TIMEOUT", default="30"))
SHARD_SUITE_TIMEOUT = float(os.environ.get("SPARK_BDD_SHARD_TIMEOUT", "600"))
FULL_SUITE_TIMEOUT = float(os.environ.get("SPARK_BDD_SUITE_TIMEOUT", "2100"))


def current_platform() -> str:
    if sys.platform.startswith("linux"):
        return "linux"
    if sys.platform == "darwin":
        return "macos"
    if sys.platform.startswith("win"):
        return "windows"
    return sys.platform


def resolve_artifacts_dir(raw: str | None = None) -> Path:
    if raw is None:
        value = _env_first("SPARK_BDD_ARTIFACTS_DIR", "DRAKI_BDD_ARTIFACTS_DIR")
    else:
        value = raw.strip()
    if not value:
        return BDD_ROOT / ".tmp"
    path = Path(value)
    return path if path.is_absolute() else (REPO_ROOT / path).resolve()


def ensure_private_artifacts_dir(path: Path) -> Path:
    path.mkdir(parents=True, exist_ok=True)
    if os.name == "posix" and not path.is_symlink():
        path.chmod(0o700)
    return path.resolve()


ARTIFACTS_DIR = resolve_artifacts_dir()
_DEFAULT_NOTIFY_LOG = (
    "/tmp/draki-notifications.log"
    if sys.platform.startswith("linux")
    else str(Path(tempfile.gettempdir()) / "draki-notifications.log")
)
NOTIFICATIONS_LOG = Path(os.environ.get("SPARK_BDD_NOTIFICATIONS_LOG", _DEFAULT_NOTIFY_LOG))


def _binary(env_name: str, stem: str) -> Path:
    override = os.environ.get(env_name, "").strip()
    if override:
        return Path(override)
    target = Path(os.environ.get("CARGO_TARGET_DIR", str(REPO_ROOT / "target")))
    name = f"{stem}.exe" if sys.platform.startswith("win") else stem
    return target / "debug" / name


def gui_binary() -> Path:
    return _binary("SPARK_BDD_GUI_BIN", "spark")


def plugins_dir() -> Path:
    override = os.environ.get("SPARK_BDD_PLUGINS_DIR", "").strip()
    return Path(override) if override else REPO_ROOT / "plugins"


def clipboard_shortcut() -> str:
    if sys.platform == "darwin":
        return "Alt+Cmd+V"
    return "Ctrl+Shift+V"
