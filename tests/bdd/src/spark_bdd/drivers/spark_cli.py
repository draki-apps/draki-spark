"""Program-oriented driver for the real `spark_bdd` engine binary."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path
from typing import Any

from spark_bdd import config
from spark_bdd.drivers._cli_assertions import SparkCliAssertionsMixin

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


class SparkCliDriver(SparkCliAssertionsMixin):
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

    def browse_fixture(self) -> dict[str, Any]:
        if self.browse_root is None:
            raise AssertionError("browse fixture was not created")
        return self.search(f"{self.browse_root}/", limit=20)

    def record_clip(self, text: str, source_app: str | None = None) -> None:
        args = ["record-clip", "--text", text]
        if source_app is not None:
            args.extend(["--source-app", source_app])
        payload = self.run(*args)
        if not isinstance(payload, dict) or "recorded" not in payload:
            raise AssertionError(f"record-clip payload {payload!r}")
        self.last_record = payload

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

    def read_hotkeys(self) -> dict[str, Any]:
        payload = self.run("hotkey-status")
        if not isinstance(payload, dict):
            raise AssertionError(f"hotkey status {payload!r}")
        self.last_hotkey = payload
        return payload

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

    def latch_last(self, query: str) -> None:
        item_id = str(self.items()[-1]["id"])
        if item_id == str(self.items()[0]["id"]):
            raise AssertionError(f"latch fixture has only one result: {item_id}")
        payload = self.run("record-activation", "--query", query, "--item-id", item_id)
        if payload.get("item_id") != item_id or int(payload.get("usage_count", 0)) < 1:
            raise AssertionError(payload)
        self.latched_id = item_id

    def inspect_fixture(self, name: str) -> None:
        try:
            document = _SPOTLIGHT_FIXTURES[name]
        except KeyError as exc:
            raise AssertionError(f"unknown spotlight fixture {name}") from exc
        payload = self.run("inspect-spotlight-plist", "--plist-json", document)
        if not isinstance(payload, dict):
            raise AssertionError(payload)
        self.last_inspect = payload
