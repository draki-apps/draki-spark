"""Program-oriented driver for the real `spark_bdd` engine binary."""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path
from typing import Any

from spark_bdd import config

_DATE = re.compile(r"^\d{4}-\d{2}-\d{2}$")
_UUID = re.compile(r"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$")

_SPOTLIGHT_FIXTURES = {
    "disabled-with-input-conflict": (
        '{"64":{"enabled":false,"value":{"parameters":[65535,49,1048576]}},'
        '"60":{"enabled":true,"value":{"parameters":[32,49,1048576]}}}'
    ),
    "control-space-not-conflict": (
        '{"64":{"enabled":0,"value":{"parameters":[65535,49,1048576]}},'
        '"60":{"enabled":true,"value":{"parameters":[32,49,262144]}},'
        '"61":{"enabled":"1","value":{"parameters":["32","49","786432"]}}}'
    ),
}


class SparkCliDriver:
    """Invokes one isolated config/data directory through the compiled Spark engine."""

    def __init__(
        self,
        config_dir: Path,
        data_dir: Path,
        *,
        binary: Path | None = None,
        plugins_dir: Path | None = None,
    ) -> None:
        self.config_dir = config_dir
        self.data_dir = data_dir
        self.binary = binary or config.spark_bdd_binary()
        self.plugins_dir = plugins_dir or config.plugins_dir()
        self.last_search: dict[str, Any] | None = None
        self.last_record: dict[str, Any] | None = None
        self.last_action: dict[str, Any] | None = None
        self.last_hotkey: dict[str, Any] | None = None
        self.last_inspect: dict[str, Any] | None = None
        self.last_preview: dict[str, Any] | None = None
        self.latched_id: str | None = None
        self.browse_root: Path | None = None

    def run(self, *args: str) -> Any:
        if not self.binary.is_file():
            raise AssertionError(
                f"spark_bdd binary not found at {self.binary}. Build it with cargo build --bin spark_bdd."
            )
        command = [
            str(self.binary),
            "--config-dir",
            str(self.config_dir),
            "--data-dir",
            str(self.data_dir),
            "--plugins-dir",
            str(self.plugins_dir),
            *args,
        ]
        completed = subprocess.run(
            command,
            check=False,
            capture_output=True,
            text=True,
            timeout=config.COMMAND_TIMEOUT,
        )
        if completed.returncode != 0:
            detail = completed.stderr.strip() or completed.stdout.strip()
            raise AssertionError(f"`{' '.join(args)}` exited {completed.returncode}: {detail}")
        body = completed.stdout.strip()
        if not body:
            raise AssertionError(f"`{' '.join(args)}` wrote no JSON")
        try:
            return json.loads(body)
        except json.JSONDecodeError as exc:
            raise AssertionError(f"`{' '.join(args)}` stdout was not JSON: {body[:500]}") from exc

    def search(
        self,
        query: str,
        *,
        focused: bool = False,
        frontmost_app: str | None = None,
        limit: int = 50,
    ) -> dict[str, Any]:
        args = ["search", "--query", query, "--limit", str(limit)]
        if focused:
            args.append("--focused-text")
        if frontmost_app:
            args.extend(["--frontmost-app", frontmost_app])
        payload = self.run(*args)
        if not isinstance(payload, dict) or "items" not in payload:
            raise AssertionError(f"search payload missing items: {payload!r}")
        self.last_search = payload
        return payload

    def items(self) -> list[dict[str, Any]]:
        if self.last_search is None:
            raise AssertionError("Spark has not searched yet")
        items = self.last_search["items"]
        if not isinstance(items, list):
            raise AssertionError(f"items was not a list: {items!r}")
        return items

    def require_trigger(self, *, kind: str, keyword: str, accent: str) -> None:
        badge = None if self.last_search is None else self.last_search.get("trigger_badge")
        if not isinstance(badge, dict):
            raise AssertionError(f"expected trigger badge, got {badge!r}")
        observed = (badge.get("kind"), badge.get("keyword"), badge.get("accent_hex"))
        expected = (kind, keyword, accent)
        if observed != expected:
            raise AssertionError(f"trigger badge {observed} != {expected}")

    def require_badge_absent(self) -> None:
        badge = None if self.last_search is None else self.last_search.get("trigger_badge")
        if badge is not None:
            raise AssertionError(f"expected no trigger badge, got {badge!r}")

    def require_first_open_url(self, url: str) -> None:
        action = self.items()[0]["primary_action"]
        if action.get("type") != "open_url" or action.get("url") != url:
            raise AssertionError(f"first open url {action!r} != {url}")

    def require_first_url_contains(self, snippet: str) -> None:
        action = self.items()[0]["primary_action"]
        url = str(action.get("url", ""))
        if snippet not in url:
            raise AssertionError(f"{snippet!r} not in first url {action!r}")

    def require_calculator_contains(self, text: str) -> None:
        for item in self.items():
            if item.get("kind") == "calculator" and text in str(item.get("title", "")):
                return
        raise AssertionError(f"no calculator title contains {text!r}: {self._brief()}")

    def require_no_kind(self, kind: str) -> None:
        found = [item.get("id") for item in self.items() if item.get("kind") == kind]
        if found:
            raise AssertionError(f"unexpected kind {kind}: {found}")

    def require_no_url_containing(self, snippet: str) -> None:
        hits = []
        for item in self.items():
            for text in _action_texts(item):
                if snippet in text:
                    hits.append(item.get("id"))
                    break
        if hits:
            raise AssertionError(f"url fragment {snippet!r} still present on {hits}")

    def require_google_fallback(self, encoded: str) -> None:
        for item in self.items():
            item_id = str(item.get("id", ""))
            subtitle = str(item.get("subtitle", ""))
            if item_id.startswith("web:google:") and encoded in subtitle:
                return
        raise AssertionError(f"no Google fallback containing {encoded!r}: {self._brief()}")

    def disable_plugin(self, plugin_id: str) -> None:
        plugins = self.run("toggle-plugin", "--id", plugin_id, "--enabled", "false")
        match = next((plugin for plugin in plugins if plugin.get("id") == plugin_id), None)
        if match is None or match.get("enabled") is not False:
            raise AssertionError(f"{plugin_id} was not disabled: {match!r}")

    def create_browse_fixture(self) -> Path:
        root = self.data_dir / "browse-fixture"
        (root / "AlphaDir").mkdir(parents=True, exist_ok=True)
        (root / "AlphaDir" / "child.rs").write_text("fn child() -> u32 { 7 }\n", encoding="utf-8")
        (root / "AlphaDir" / "SubFolder").mkdir(exist_ok=True)
        (root / "betaDir").mkdir(exist_ok=True)
        (root / "notes.txt").write_text("notes", encoding="utf-8")
        (root / "sample.rs").write_text('fn main() {\n    println!("spark");\n}\n', encoding="utf-8")
        (root / ".secret").write_text("hidden", encoding="utf-8")
        self.browse_root = root
        return root

    def preview_fixture_entry(self, relative: str) -> dict[str, Any]:
        if self.browse_root is None:
            raise AssertionError("browse fixture was not created")
        target = self.browse_root / relative
        payload = self.run("preview", "--path", str(target))
        if not isinstance(payload, dict) or "kind" not in payload:
            raise AssertionError(f"invalid preview payload: {payload!r}")
        self.last_preview = payload
        return payload

    def require_preview_directory_entries(self, first: str, second: str) -> None:
        if self.last_preview is None:
            raise AssertionError("no preview recorded")
        if self.last_preview.get("kind") != "directory":
            raise AssertionError(f"expected directory preview, got {self.last_preview!r}")
        names = [str(entry.get("name")) for entry in self.last_preview.get("entries", [])]
        if names[:2] != [first, second]:
            raise AssertionError(f"directory preview entries {names} != [{first!r}, {second!r}]")

    def require_preview_highlighted_code(self, language: str, snippet: str) -> None:
        if self.last_preview is None:
            raise AssertionError("no preview recorded")
        if self.last_preview.get("kind") != "code":
            raise AssertionError(f"expected code preview, got {self.last_preview!r}")
        if self.last_preview.get("language") != language:
            raise AssertionError(f"preview language {self.last_preview.get('language')!r} != {language!r}")
        markdown = str(self.last_preview.get("markdown") or "")
        if f"```{language}" not in markdown or snippet not in markdown:
            raise AssertionError(f"highlighted markdown missing fence or snippet: {markdown!r}")

    def browse_fixture(self) -> dict[str, Any]:
        if self.browse_root is None:
            raise AssertionError("browse fixture was not created")
        return self.search(f"{self.browse_root}/", limit=20)

    def require_dirs_before_files(self) -> None:
        items = self.items()
        titles = [str(item.get("title")) for item in items]
        if ".secret" in titles:
            raise AssertionError(f"hidden file was listed: {titles}")
        if titles[:3] != ["AlphaDir", "betaDir", "notes.txt"]:
            raise AssertionError(f"browse order {titles}")
        seen_file = False
        for item in items:
            kind = item.get("kind")
            if kind == "file":
                seen_file = True
            elif kind == "directory" and seen_file:
                raise AssertionError(f"directory listed after a file: {titles}")

    def require_directory_actions(self, name: str) -> None:
        item = next((candidate for candidate in self.items() if candidate.get("title") == name), None)
        if item is None:
            raise AssertionError(f"missing directory {name}: {self._brief()}")
        autocomplete = str(item.get("autocomplete") or "")
        if not autocomplete.endswith("/"):
            raise AssertionError(f"{name} autocomplete {autocomplete!r} has no trailing slash")
        path = str(item.get("path") or "")
        if Path(path).name != name:
            raise AssertionError(f"{name} path {path!r}")
        labels = {action.get("label") for action in item.get("secondary_actions", [])}
        if "Reveal in Finder" not in labels or "Copy Path" not in labels:
            raise AssertionError(f"{name} actions {labels}")
        for action in item.get("secondary_actions", []):
            self._require_secondary_action(name, path, action)

    def _require_secondary_action(self, name: str, path: str, action: dict[str, Any]) -> None:
        action_id = str(action.get("id") or "")
        inner = action.get("action") or {}
        if not isinstance(inner, dict):
            raise AssertionError(f"{name} action {action!r} has no object payload")
        kind = str(inner.get("type") or "")
        path_action = (
            action_id in {"reveal-in-finder", "copy-absolute-path"}
            or action_id.startswith("open-in-")
            or kind in {"reveal_in_finder", "copy_path", "open_path", "open_with_app"}
        )
        text_action = action_id in {"copy-name", "copy-path"} or kind == "copy_text"
        if action_id == "copy-path" and kind == "copy_path":
            text_action = False
        if path_action and not text_action:
            if inner.get("path") != path:
                raise AssertionError(f"{name} action path {inner!r} != {path}")
            return
        if action_id == "copy-name" or (kind == "copy_text" and action_id != "copy-path"):
            if inner.get("text") != name:
                raise AssertionError(f"{name} copy-name text {inner!r} != {name!r}")
            return
        if action_id == "copy-path" or kind == "copy_text":
            copied = inner.get("text")
            if not isinstance(copied, str) or Path(copied).name != name:
                raise AssertionError(f"{name} copy-path text {inner!r}")
            return
        if inner.get("path") not in (None, path):
            raise AssertionError(f"{name} action path {inner!r} != {path}")

    def record_clip(self, text: str, source_app: str | None = None) -> None:
        args = ["record-clip", "--text", text]
        if source_app is not None:
            args.extend(["--source-app", source_app])
        payload = self.run(*args)
        if not isinstance(payload, dict) or "recorded" not in payload:
            raise AssertionError(f"record-clip payload {payload!r}")
        self.last_record = payload

    def require_recorded(self, expected: bool) -> None:
        if self.last_record is None or self.last_record.get("recorded") is not expected:
            raise AssertionError(f"recorded {self.last_record!r} != {expected}")

    def require_clipboard_prefix(self, query: str, first: str, second: str) -> None:
        self.search(query)
        titles = [str(item.get("title")) for item in self.items()]
        if titles[:2] != [first, second]:
            raise AssertionError(f"clipboard order {titles}")

    def require_clipboard_rows(self, query: str, count: int) -> None:
        self.search(query)
        found = len(self.items())
        if found != count:
            raise AssertionError(f"expected {count} clipboard rows, got {found}: {self._brief()}")

    def pin_titled(self, title: str) -> None:
        self.search(f"cb {title}")
        match = next((item for item in self.items() if item.get("title") == title), None)
        if match is None:
            raise AssertionError(f"no clipboard row titled {title!r}")
        clip_id = str(match["id"]).split(":", 1)[-1]
        payload = self.run("pin-clip", "--id", clip_id, "--pinned", "true")
        if payload.get("pinned") is not True or str(payload.get("id")) != clip_id:
            raise AssertionError(f"pin result {payload!r}")

    def require_first_pinned(self, title: str) -> None:
        item = self.items()[0]
        if item.get("title") != title or item.get("badge") != "Pinned":
            raise AssertionError(f"first clipboard row {item!r}")

    def require_first_title(self, title: str, *, badge: str | None = None) -> None:
        item = self.items()[0]
        if item.get("title") != title:
            raise AssertionError(f"first title {item.get('title')!r} != {title!r}")
        if badge is not None and item.get("badge") != badge:
            raise AssertionError(f"first badge {item.get('badge')!r} != {badge!r}")

    def require_first_title_contains(self, first: str, second: str) -> None:
        title = str(self.items()[0].get("title", ""))
        if first not in title or second not in title:
            raise AssertionError(f"first title {title!r} missing {first!r} or {second!r}")

    def execute(self, plugin_id: str, action_id: str, payload: str) -> dict[str, Any]:
        result = self.run(
            "execute",
            "--plugin",
            plugin_id,
            "--action",
            action_id,
            "--payload",
            payload,
        )
        if not isinstance(result, dict):
            raise AssertionError(f"execute payload {result!r}")
        self.last_action = result
        return result

    def require_toast(self, toast: str) -> None:
        if self.last_action is None or self.last_action.get("toast") != toast:
            raise AssertionError(f"toast {self.last_action!r} != {toast!r}")

    def require_titled_copy(self, title: str, text: str) -> None:
        for item in self.items():
            if item.get("title") == title and text in _action_texts(item):
                return
        raise AssertionError(f"no {title!r} copies {text!r}: {self._brief()}")

    def require_uuid_copy(self) -> None:
        for item in self.items():
            if not str(item.get("id", "")).startswith("devtools:"):
                continue
            action = item.get("primary_action") or {}
            if action.get("type") == "copy_text" and _UUID.fullmatch(str(action.get("text", ""))):
                return
        raise AssertionError(f"no devtools UUID copy action: {self._brief()}")

    def require_translate_fallback(self) -> None:
        for item in self.items():
            if item.get("title") != "Open in Google Translate":
                continue
            url = str((item.get("primary_action") or {}).get("url", ""))
            if "text=hello" in url and "sl=en" in url and "tl=zh-CN" in url:
                return
        raise AssertionError(f"Google Translate fallback missing: {self._brief()}")

    def require_plugin_action(self, title: str, plugin_id: str, action_id: str, payload: str) -> None:
        item = next((candidate for candidate in self.items() if candidate.get("title") == title), None)
        if item is None:
            raise AssertionError(f"missing {title!r}: {self._brief()}")
        action = item.get("primary_action") or {}
        observed = (
            action.get("type"),
            action.get("plugin_id"),
            action.get("action_id"),
            action.get("payload"),
        )
        expected = ("execute_plugin", plugin_id, action_id, payload)
        if observed != expected:
            raise AssertionError(f"action {observed} != {expected}")

    def require_dark_mode_control_on_macos(self) -> None:
        if sys.platform != "darwin":
            return
        item = next((candidate for candidate in self.items() if candidate.get("title") == "Dark Mode"), None)
        if item is None:
            raise AssertionError(f"missing 'Dark Mode' on macOS: {self._brief()}")
        action = item.get("primary_action") or {}
        if (
            action.get("type") != "execute_plugin"
            or action.get("plugin_id") != "os-system"
            or action.get("action_id") != "direct:dark-mode"
            or action.get("payload") not in {"on", "off"}
        ):
            raise AssertionError(f"unexpected Dark Mode action: {action!r}")

    def require_date_snippet(self) -> None:
        item = next((candidate for candidate in self.items() if candidate.get("title") == "Date"), None)
        if item is None:
            raise AssertionError(f"Date snippet missing: {self._brief()}")
        subtitle = str(item.get("subtitle", ""))
        if "{date}" in subtitle or _DATE.fullmatch(subtitle) is None:
            raise AssertionError(f"Date subtitle {subtitle!r} is not an expanded calendar date")

    def require_action_date(self) -> None:
        if self.last_action is None:
            raise AssertionError("no plugin action has run")
        text = str(self.last_action.get("copy_text") or "")
        if self.last_action.get("toast") != "Copied Date" or _DATE.fullmatch(text) is None:
            raise AssertionError(f"expand result {self.last_action!r}")

    def require_no_id_prefix(self, prefix: str) -> None:
        found = [str(item.get("id")) for item in self.items() if str(item.get("id", "")).startswith(prefix)]
        if found:
            raise AssertionError(f"ids still present for {prefix}: {found}")

    def require_absent(self, relative: str, *, config_dir: bool) -> None:
        root = self.config_dir if config_dir else self.data_dir
        path = root / relative
        if path.exists():
            raise AssertionError(f"{path} exists")

    def read_hotkeys(self) -> dict[str, Any]:
        payload = self.run("hotkey-status")
        if not isinstance(payload, dict):
            raise AssertionError(f"hotkey status {payload!r}")
        self.last_hotkey = payload
        return payload

    def require_default_hotkey(self) -> None:
        if self.last_hotkey is None:
            raise AssertionError("hotkey status was not read")
        active = self.last_hotkey.get("active_hotkey")
        onboarding = self.last_hotkey.get("needs_onboarding")
        if active != "Alt+Space" or onboarding is not True:
            raise AssertionError(self.last_hotkey)
        strategy = self.last_hotkey.get("strategy") or {}
        if strategy.get("mode") != "custom" or strategy.get("shortcut") != "Alt+Space":
            raise AssertionError(strategy)
        self.require_plugin_hotkey("clipboard", config.clipboard_shortcut(), enabled=True)

    def set_hotkey(self, shortcut: str) -> None:
        self.run("set-hotkey", "--shortcut", shortcut)

    def set_plugin_hotkey(self, plugin_id: str, shortcut: str, *, enabled: bool) -> None:
        flag = "true" if enabled else "false"
        self.run(
            "set-plugin-hotkey",
            "--plugin",
            plugin_id,
            "--shortcut",
            shortcut,
            "--enabled",
            flag,
        )

    def require_active_hotkey(self, shortcut: str, *, onboarding: bool) -> None:
        if self.last_hotkey is None:
            raise AssertionError("hotkey status was not read")
        if (
            self.last_hotkey.get("active_hotkey") != shortcut
            or self.last_hotkey.get("needs_onboarding") is not onboarding
        ):
            raise AssertionError(
                {
                    "active_hotkey": self.last_hotkey.get("active_hotkey"),
                    "needs_onboarding": self.last_hotkey.get("needs_onboarding"),
                }
            )

    def require_plugin_hotkey(self, plugin_id: str, shortcut: str, *, enabled: bool) -> None:
        if self.last_hotkey is None:
            raise AssertionError("hotkey status was not read")
        bindings = self.last_hotkey.get("plugin_hotkeys") or []
        match = next((binding for binding in bindings if binding.get("plugin_id") == plugin_id), None)
        if match is None:
            raise AssertionError(f"no hotkey for {plugin_id}: {bindings}")
        if match.get("shortcut") != shortcut or match.get("enabled") is not enabled:
            raise AssertionError(match)

    def require_row(self, index: int, title: str, badge: str | None = None) -> None:
        item = self.items()[index - 1]
        if item.get("title") != title:
            raise AssertionError(f"row {index} title {item.get('title')!r} != {title!r}")
        if badge is not None and item.get("badge") != badge:
            raise AssertionError(f"row {index} badge {item.get('badge')!r} != {badge!r}")

    def require_status_hint(self, hint: str) -> None:
        if self.last_search is None or self.last_search.get("status_hint") != hint:
            observed = None if self.last_search is None else self.last_search.get("status_hint")
            raise AssertionError(f"status hint {observed!r} != {hint!r}")

    def require_quick_action_hint(self) -> None:
        expected = f"{len(self.items())} quick actions"
        self.require_status_hint(expected)

    def latch_last(self, query: str) -> None:
        item_id = str(self.items()[-1]["id"])
        if item_id == str(self.items()[0]["id"]):
            raise AssertionError(f"latch fixture has only one result: {item_id}")
        payload = self.run("record-activation", "--query", query, "--item-id", item_id)
        if payload.get("item_id") != item_id or int(payload.get("usage_count", 0)) < 1:
            raise AssertionError(payload)
        self.latched_id = item_id

    def require_latched_first(self) -> None:
        if self.latched_id is None:
            raise AssertionError("nothing was latched")
        first = str(self.items()[0].get("id"))
        if first != self.latched_id:
            raise AssertionError(f"first id {first} != latched {self.latched_id}")

    def inspect_fixture(self, name: str) -> None:
        try:
            document = _SPOTLIGHT_FIXTURES[name]
        except KeyError as exc:
            raise AssertionError(f"unknown spotlight fixture {name}") from exc
        payload = self.run("inspect-spotlight-plist", "--plist-json", document)
        if not isinstance(payload, dict):
            raise AssertionError(payload)
        self.last_inspect = payload

    def require_titled_open_url_contains(self, title: str, snippet: str) -> None:
        for item in self.items():
            if item.get("title") != title:
                continue
            action = item.get("primary_action") or {}
            if action.get("type") == "open_url" and snippet in str(action.get("url", "")):
                return
        raise AssertionError(f"no open_url result titled {title!r} containing {snippet!r}: {self._brief()}")

    def require_spotlight(self, *, enabled: bool, conflict: bool) -> None:
        if self.last_inspect is None:
            raise AssertionError("spotlight plist was not inspected")
        if (
            self.last_inspect.get("macos_spotlight_enabled") is not enabled
            or self.last_inspect.get("input_source_conflict") is not conflict
            or self.last_inspect.get("active_hotkey") != "Alt+Space"
        ):
            raise AssertionError(self.last_inspect)
        guidance = str(self.last_inspect.get("guidance", ""))
        expected_phrase = (
            "macOS Spotlight is currently using Cmd+Space."
            if enabled
            else "macOS Spotlight shortcut is not enabled."
        )
        if expected_phrase not in guidance:
            raise AssertionError(guidance)
        if conflict and "Input Sources (symbolic hotkeys 60/61)" not in guidance:
            raise AssertionError(guidance)
        if not conflict and "Input Sources" in guidance:
            raise AssertionError(guidance)

    def _brief(self) -> list[tuple[Any, Any]]:
        return [(item.get("id"), item.get("title")) for item in self.items()]


def _action_texts(item: dict[str, Any]) -> list[str]:
    texts: list[str] = []
    actions = [item.get("primary_action")]
    actions.extend(action.get("action") for action in item.get("secondary_actions", []))
    for action in actions:
        if not isinstance(action, dict):
            continue
        for key in ("url", "text", "path", "payload"):
            value = action.get(key)
            if isinstance(value, str):
                texts.append(value)
    return texts
