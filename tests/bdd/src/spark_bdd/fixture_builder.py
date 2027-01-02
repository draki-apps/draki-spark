"""Fluent isolated workspace & fixture builder matching `spark-core/src/bdd_fixture/schema.rs`."""

from __future__ import annotations

import json
import re
import shutil
import tempfile
import threading
from pathlib import Path
from typing import Any

_VALID_MARK_KINDS = frozenset({"dir", "file", "app", "url"})
_HOST_OS_MAP = {
    "macos": "macos",
    "darwin": "macos",
    "mac": "macos",
    "linux": "linux",
    "windows": "windows",
    "win32": "windows",
}


def _slug(text: str) -> str:
    cleaned = re.sub(r"[^a-zA-Z0-9]+", "-", text.strip().lower()).strip("-")
    return cleaned or "item"


def _write_json(path: Path, payload: Any) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    text = json.dumps(payload, indent=2, ensure_ascii=False, sort_keys=False) + "\n"
    path.write_text(text, encoding="utf-8")
    return path


def _write_scoped_file(base_dir: Path, label: str, rel_path: str | Path, content: str | bytes) -> Path:
    resolved_base = base_dir.resolve()
    target = (resolved_base / rel_path).resolve()
    try:
        target.relative_to(resolved_base)
    except ValueError as exc:
        raise ValueError(f"Path {rel_path!r} escapes {label} {resolved_base}") from exc
    target.parent.mkdir(parents=True, exist_ok=True)
    if isinstance(content, bytes):
        target.write_bytes(content)
    else:
        target.write_text(content, encoding="utf-8")
    return target


class FixtureWorkspace:
    """Isolated per-scenario workspace owning `config_dir`, `data_dir`, `work_dir`, and `fixture.json`."""

    _live: list[FixtureWorkspace] = []
    _live_lock = threading.Lock()

    def __init__(self, *, prefix: str = "spark-bdd-") -> None:
        self.root = Path(tempfile.mkdtemp(prefix=prefix)).resolve()
        self.config_dir = self.root / "config"
        self.data_dir = self.root / "data"
        self.work_dir = self.root / "work"
        self.fixture_path = self.root / "fixture.json"
        self.config_dir.mkdir(parents=True, exist_ok=True)
        self.data_dir.mkdir(parents=True, exist_ok=True)
        self.work_dir.mkdir(parents=True, exist_ok=True)

        self._host_os: str | None = None
        self._home_dir: str | None = None
        self._apps: list[dict[str, Any]] | None = None
        self._active_context: dict[str, Any] | None = None
        self._browser_tabs: list[dict[str, Any]] | None = None
        self._exec_stubs: list[dict[str, Any]] = []
        self._os_permissions: dict[str, str] | None = None
        self._ax_windows: list[dict[str, Any]] | None = None
        self._ax_menus: list[dict[str, Any]] | None = None
        self._secrets: dict[str, str] | None = None
        self._ocr_text: str | None = None
        self._picked_color: str | None = None
        self._clipboard_seed: list[str] = []
        self._marks_seed: list[dict[str, Any]] = []

        self._plugin_overrides: dict[str, bool] = {}
        self._preferences: dict[str, Any] = {}
        self._cleaned = False
        with FixtureWorkspace._live_lock:
            FixtureWorkspace._live.append(self)

    def __enter__(self) -> FixtureWorkspace:
        return self

    def __exit__(self, *_exc: object) -> None:
        self.cleanup()

    def cleanup(self) -> None:
        if not self._cleaned:
            shutil.rmtree(self.root, ignore_errors=True)
            self._cleaned = True
        with FixtureWorkspace._live_lock:
            if self in FixtureWorkspace._live:
                FixtureWorkspace._live.remove(self)

    @classmethod
    def cleanup_all(cls) -> None:
        with cls._live_lock:
            workspaces = list(cls._live)
        for workspace in workspaces:
            workspace.cleanup()

    def with_host_os(self, os_name: str) -> FixtureWorkspace:
        normalized = _HOST_OS_MAP.get(os_name.strip().lower())
        if normalized is None:
            raise ValueError(f"Unsupported host_os {os_name!r}; expected macos, linux, or windows")
        self._host_os = normalized
        return self

    def with_home_dir(self, path: str | Path) -> FixtureWorkspace:
        self._home_dir = str(path)
        return self

    def isolate_host_discovery(self) -> FixtureWorkspace:
        """Seal `home_dir` and `apps` unless already set so host state never leaks."""
        if self._home_dir is None:
            home_root = (self.root / "home").resolve()
            home_root.mkdir(parents=True, exist_ok=True)
            self._home_dir = str(home_root)
        if self._apps is None:
            self.with_apps([])
        return self

    def write_home_file(self, rel_path: str | Path, content: str | bytes) -> Path:
        """Create a real file inside an isolated `root/home` and wire `home_dir`."""
        home_root = (self.root / "home").resolve()
        home_root.mkdir(parents=True, exist_ok=True)
        self._home_dir = str(home_root)
        return _write_scoped_file(home_root, "home_dir", rel_path, content)

    def with_apps(self, apps: list[dict[str, Any]]) -> FixtureWorkspace:
        normalized: list[dict[str, Any]] = []
        for entry in apps:
            item: dict[str, Any] = {
                "name": str(entry["name"]),
                "path": str(entry["path"]),
                "bundle_id": entry.get("bundle_id"),
                "is_setting": bool(entry.get("is_setting", False)),
                "keywords": [str(kw) for kw in entry.get("keywords", [])],
            }
            normalized.append(item)
        self._apps = normalized
        return self

    def with_active_context(
        self,
        context: dict[str, Any] | None = None,
        *,
        frontmost_pid: int | None = None,
        frontmost_app: str | None = None,
        frontmost_bundle_id: str | None = None,
        active_dir: str | Path | None = None,
        selected_files: list[str | Path] | None = None,
        text_field_focused: bool | None = None,
        active_browser_tab: dict[str, Any] | None = None,
    ) -> FixtureWorkspace:
        merged: dict[str, Any] = dict(self._active_context or {})
        if context is not None:
            merged.update(context)
        if frontmost_pid is not None:
            merged["frontmost_pid"] = int(frontmost_pid)
        if frontmost_app is not None:
            merged["frontmost_app"] = str(frontmost_app)
        if frontmost_bundle_id is not None:
            merged["frontmost_bundle_id"] = str(frontmost_bundle_id)
        if active_dir is not None:
            merged["active_dir"] = str(active_dir)
        if selected_files is not None:
            merged["selected_files"] = [str(item) for item in selected_files]
        if text_field_focused is not None:
            merged["text_field_focused"] = bool(text_field_focused)
        if active_browser_tab is not None:
            merged["active_browser_tab"] = _normalize_browser_tab(active_browser_tab)
        merged.setdefault("selected_files", [])
        merged.setdefault("text_field_focused", False)
        if merged.get("active_browser_tab") is not None:
            merged["active_browser_tab"] = _normalize_browser_tab(merged["active_browser_tab"])
        self._active_context = merged
        return self

    def with_browser_tabs(self, tabs: list[dict[str, Any]]) -> FixtureWorkspace:
        self._browser_tabs = [_normalize_browser_tab(tab) for tab in tabs]
        return self

    def with_exec_stub(
        self,
        program: str | dict[str, Any],
        *,
        args_contains: list[str] | None = None,
        args_exact: list[str] | None = None,
        exit_code: int = 0,
        stdout: str = "",
        stderr: str = "",
        stateful_key: str | None = None,
    ) -> FixtureWorkspace:
        if isinstance(program, dict):
            stub = {
                "program": str(program["program"]),
                "args_contains": [str(arg) for arg in program.get("args_contains", [])],
                "args_exact": (
                    [str(arg) for arg in program["args_exact"]] if program.get("args_exact") is not None else None
                ),
                "exit_code": int(program.get("exit_code", 0)),
                "stdout": str(program.get("stdout", "")),
                "stderr": str(program.get("stderr", "")),
                "stateful_key": program.get("stateful_key"),
            }
        else:
            stub = {
                "program": str(program),
                "args_contains": [str(arg) for arg in (args_contains or [])],
                "args_exact": [str(arg) for arg in args_exact] if args_exact is not None else None,
                "exit_code": int(exit_code),
                "stdout": str(stdout),
                "stderr": str(stderr),
                "stateful_key": stateful_key,
            }
        self._exec_stubs.append(stub)
        return self

    def with_os_permissions(self, permissions: dict[str, str]) -> FixtureWorkspace:
        self._os_permissions = {str(k): str(v) for k, v in permissions.items()}
        return self

    def with_ax_windows(self, windows: list[dict[str, Any]]) -> FixtureWorkspace:
        normalized: list[dict[str, Any]] = []
        for win in windows:
            normalized.append(
                {
                    "window_id": int(win["window_id"]),
                    "pid": int(win["pid"]),
                    "app_name": str(win["app_name"]),
                    "bundle_id": str(win.get("bundle_id", "")),
                    "title": str(win["title"]),
                    "minimized": bool(win.get("minimized", False)),
                    "focused": bool(win.get("focused", False)),
                }
            )
        self._ax_windows = normalized
        return self

    def with_ax_menus(self, menus: list[dict[str, Any]]) -> FixtureWorkspace:
        normalized: list[dict[str, Any]] = []
        for item in menus:
            normalized.append(
                {
                    "path": [str(seg) for seg in item["path"]],
                    "shortcut": item.get("shortcut"),
                    "enabled": bool(item.get("enabled", True)),
                }
            )
        self._ax_menus = normalized
        return self

    def with_secrets(self, secrets: dict[str, str]) -> FixtureWorkspace:
        self._secrets = {str(k): str(v) for k, v in secrets.items()}
        return self

    def with_ocr_text(self, text: str) -> FixtureWorkspace:
        self._ocr_text = str(text)
        return self

    def with_picked_color(self, hex_color: str) -> FixtureWorkspace:
        self._picked_color = str(hex_color)
        return self

    def with_clipboard_seed(self, entries: list[str]) -> FixtureWorkspace:
        self._clipboard_seed = [str(entry) for entry in entries]
        return self

    def with_marks_seed(self, marks: list[dict[str, Any]]) -> FixtureWorkspace:
        normalized: list[dict[str, Any]] = []
        for entry in marks:
            slot = str(entry["slot"]).strip().lower()
            if len(slot) != 1 or not ("a" <= slot <= "z"):
                raise ValueError(f"Mark slot must be a single ASCII letter a-z, got {entry['slot']!r}")
            kind = str(entry["kind"]).strip().lower()
            if kind not in _VALID_MARK_KINDS:
                raise ValueError(f"Mark kind must be one of {sorted(_VALID_MARK_KINDS)}, got {kind!r}")
            normalized.append(
                {
                    "slot": slot,
                    "label": str(entry["label"]),
                    "kind": kind,
                    "target": str(entry["target"]),
                    "icon_key": str(entry.get("icon_key", "")),
                    "pinned_at_ms": int(entry.get("pinned_at_ms", 0)),
                }
            )
        self._marks_seed = normalized
        return self

    def with_plugin_overrides(self, overrides: dict[str, bool]) -> FixtureWorkspace:
        for plugin_id, enabled in overrides.items():
            self._plugin_overrides[str(plugin_id)] = bool(enabled)
        payload: dict[str, Any] = dict(self._plugin_overrides)
        payload["overrides"] = dict(self._plugin_overrides)
        _write_json(self.config_dir / "plugins_state.json", payload)
        return self

    def with_preferences(self, prefs: dict[str, Any]) -> FixtureWorkspace:
        self._preferences.update(prefs)
        disk_prefs = dict(self._preferences)
        if "language" in disk_prefs and "locale" not in disk_prefs:
            disk_prefs["locale"] = disk_prefs["language"]
        _write_json(self.config_dir / "preferences.json", disk_prefs)
        if "onboarding_completed" in prefs:
            needs_onboarding = not bool(prefs["onboarding_completed"])
            hotkey_path = self.config_dir / "hotkey.json"
            hotkey_state = {
                "active_hotkey": "Alt+Space",
                "strategy": {"mode": "custom", "shortcut": "Alt+Space"},
                "needs_onboarding": needs_onboarding,
                "spotlight_disabled_by_spark": False,
            }
            if hotkey_path.is_file():
                try:
                    loaded = json.loads(hotkey_path.read_text(encoding="utf-8"))
                    if isinstance(loaded, dict):
                        hotkey_state.update(loaded)
                        hotkey_state["needs_onboarding"] = needs_onboarding
                except json.JSONDecodeError:
                    pass
            _write_json(hotkey_path, hotkey_state)
        return self

    def with_snippets(self, snippets: list[dict[str, Any]]) -> FixtureWorkspace:
        entries = [
            {
                "id": str(item.get("id") or _slug(str(item["name"]))),
                "name": str(item["name"]),
                "keywords": [str(kw) for kw in item.get("keywords", [])],
                "body": str(item["body"]),
            }
            for item in snippets
        ]
        _write_json(self.config_dir / "snippets.json", {"snippets": entries})
        return self

    def with_quicklinks(self, quicklinks: list[dict[str, Any]]) -> FixtureWorkspace:
        entries = [
            {
                "id": str(item.get("id") or _slug(str(item["name"]))),
                "name": str(item["name"]),
                "keyword": str(item.get("keyword", "")).lower(),
                "url_template": str(item["url_template"]),
            }
            for item in quicklinks
        ]
        _write_json(self.config_dir / "quicklinks.json", {"quicklinks": entries})
        return self

    def write_file(self, rel_path: str | Path, content: str | bytes) -> Path:
        """Create a real file (and parent dirs) inside `work_dir`, rejecting path traversal."""
        return _write_scoped_file(self.work_dir, "work_dir", rel_path, content)

    def to_fixture_dict(self) -> dict[str, Any]:
        """Build the exact JSON document deserialized by `spark_core::bdd_fixture::BddFixture`."""
        doc: dict[str, Any] = {
            "host_os": self._host_os,
            "home_dir": self._home_dir,
            "apps": self._apps,
            "active_context": self._active_context,
            "browser_tabs": self._browser_tabs,
            "exec_stubs": list(self._exec_stubs),
            "os_permissions": self._os_permissions,
            "ax_windows": self._ax_windows,
            "ax_menus": self._ax_menus,
            "secrets": self._secrets,
            "ocr_text": self._ocr_text,
            "picked_color": self._picked_color,
            "clipboard_seed": list(self._clipboard_seed),
            "marks_seed": list(self._marks_seed),
            "recorded_actions": [],
        }
        return doc

    def materialize(self) -> Path:
        """Write `fixture.json` for `SPARK_BDD_FIXTURE` and return its absolute path."""
        return _write_json(self.fixture_path, self.to_fixture_dict())


def _normalize_browser_tab(raw: dict[str, Any]) -> dict[str, Any]:
    return {
        "browser": str(raw["browser"]),
        "window_id": int(raw.get("window_id", raw.get("window_index", 1))),
        "tab_index": int(raw.get("tab_index", 1)),
        "title": str(raw["title"]),
        "url": str(raw["url"]),
        "active": bool(raw.get("active", raw.get("is_active", False))),
        "html": raw.get("html"),
    }
