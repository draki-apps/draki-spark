"""Maintain tests/bdd/BDD_STATUS.md keyed by feature path plus scenario name."""

from __future__ import annotations

import datetime
import re
from pathlib import Path

from spark_bdd import config

STATUS_PATH = config.BDD_ROOT / "BDD_STATUS.md"
PLATFORMS = ("linux", "macos", "windows")
_CELL = r"(?:\[.\]|-)"
_ROW = re.compile(
    rf"^\|\s*\d+\s*\|\s*`([^`]+)`\s*\|\s*(.*?)\s*\|\s*({_CELL})\s*(?:\|\s*({_CELL})\s*\|\s*({_CELL})\s*)?\|$"
)


def parse_existing_statuses(path: Path) -> dict[tuple[str, str], dict[str, str]]:
    if not path.exists():
        return {}
    parsed: dict[tuple[str, str], dict[str, str]] = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        match = _ROW.match(line.strip())
        if not match:
            continue
        feature, scenario, first, second, third = match.groups()
        key = (feature.strip(), scenario.strip())
        if second is None:
            parsed[key] = {"status": first.strip()}
        else:
            parsed[key] = {
                "linux": first.strip(),
                "macos": second.strip(),
                "windows": third.strip(),
            }
    return parsed


def discover_scenarios(features_dir: Path) -> list[tuple[str, str, set[str]]]:
    found: list[tuple[str, str, set[str]]] = []
    for feature_file in sorted(features_dir.glob("*.feature")):
        relative = f"features/{feature_file.name}"
        feature_tags: set[str] = set()
        pending: set[str] = set()
        seen_feature = False
        for raw_line in feature_file.read_text(encoding="utf-8").splitlines():
            line = raw_line.strip()
            if not line or line.startswith("#"):
                continue
            if line.startswith("@"):
                tags = {token.lstrip("@") for token in line.split() if token.startswith("@")}
                if seen_feature:
                    pending |= tags
                else:
                    feature_tags |= tags
                continue
            if line.startswith("Feature:"):
                seen_feature = True
                continue
            if line.startswith("Scenario:") or line.startswith("Scenario Outline:"):
                name = line.split(":", 1)[1].strip()
                found.append((relative, name, feature_tags | pending))
                pending = set()
    return found


def _shard_tags(tags: set[str]) -> set[str]:
    return {tag for tag in tags if tag.startswith("bdd_")}


def _is_platform(tags: set[str]) -> bool:
    return any(platform in tags for platform in PLATFORMS)


def update_status_file(
    *,
    platform: str,
    executed: dict[tuple[str, str], bool],
    summary_note: str,
    status_path: Path = STATUS_PATH,
    features_dir: Path | None = None,
) -> Path:
    features_dir = features_dir or (config.BDD_ROOT / "features")
    existing = parse_existing_statuses(status_path)
    discovered = discover_scenarios(features_dir)
    platform_rows = [item for item in discovered if _is_platform(item[2])]
    neutral_rows = [item for item in discovered if not _is_platform(item[2])]
    today = datetime.date.today().isoformat()
    lines = [
        "# Draki Spark BDD Tracker",
        "",
        f"Last updated: {today}",
        "",
        f"Latest run: {summary_note}",
        "",
        "Stable key: **feature path + scenario name** (line numbers omitted).",
        "",
        "Legend: `[x]` passed · `[ ]` failing · `[?]` tagged, not run yet · `-` not tagged for that platform",
        "",
        "## Platform scenarios",
        "",
        "| # | Feature | Scenario | linux | macos | windows |",
        "| --- | ------- | -------- | ----- | ----- | ------- |",
    ]
    number = 1
    for feature, scenario, tags in platform_rows:
        previous = existing.get((feature, scenario), {})
        cells = []
        for name in PLATFORMS:
            tagged = name in tags and f"skip-{name}" not in tags
            if not tagged:
                cells.append("-")
                continue
            if name == platform and (feature, scenario) in executed:
                cells.append("[x]" if executed[(feature, scenario)] else "[ ]")
            else:
                prior = previous.get(name, "[?]")
                cells.append("[?]" if prior == "-" else prior)
        lines.append(f"| {number} | `{feature}` | {scenario} | {' | '.join(cells)} |")
        number += 1
    lines.extend(
        [
            "",
            "## Platform-neutral scenarios",
            "",
            "| # | Feature | Scenario | Status |",
            "| --- | ------- | -------- | ------ |",
        ]
    )
    for feature, scenario, _tags in neutral_rows:
        previous = existing.get((feature, scenario), {})
        if (feature, scenario) in executed:
            cell = "[x]" if executed[(feature, scenario)] else "[ ]"
        else:
            cell = previous.get("status", "[?]")
        lines.append(f"| {number} | `{feature}` | {scenario} | {cell} |")
        number += 1
    lines.append("")
    status_path.write_text("\n".join(lines), encoding="utf-8")
    return status_path


def assert_single_shard_tags(features_dir: Path) -> None:
    """Raise AssertionError when a scenario does not carry exactly one shard tag."""
    for feature, scenario, tags in discover_scenarios(features_dir):
        shards = _shard_tags(tags)
        if len(shards) != 1:
            raise AssertionError(f"{feature} :: {scenario} has shard tags {sorted(shards)}")
