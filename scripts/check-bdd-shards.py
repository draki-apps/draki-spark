#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""Require each BDD scenario to belong to exactly one CI shard.

The shard list comes from the ``bddtest-shard`` matrix in
``.github/workflows/check-bddtest.yml``. Every scenario under
``tests/bdd/features`` must carry exactly one ``@bdd_<shard>`` tag from that
matrix, every shard must be non-empty, and every feature/scenario pair must
appear in ``tests/bdd/BDD_STATUS.md``.

``behave.parser`` is used when behave is installed. Otherwise a small Gherkin
parser covers tags, rules, scenarios, and scenario outlines.
"""

from __future__ import annotations

import re
import sys
from collections import Counter
from pathlib import Path

try:
    import yaml
except ImportError:  # pragma: no cover - runners install PyYAML
    yaml = None  # type: ignore[assignment]


_KEYWORD = re.compile(
    r"^(Feature|Rule|Background|Scenario Outline|Scenario Template|Scenario|Examples|Scenarios)\s*:\s*(.*)$"
)
_STEP = re.compile(r"^(Given|When|Then|And|But|\*)\s+")
_DOCSTRING = re.compile(r'^("""|\'\'\')')


class ScenarioRecord:
    def __init__(self, feature_rel, feature_title, name, location, tags):
        self.feature_rel = feature_rel
        self.feature_title = feature_title
        self.name = name
        self.location = location
        self.tags = set(tags)


def _tag_name(tag: object) -> str:
    text = str(tag).strip()
    text = text.removeprefix("@")
    return text


def _tags_from_line(line: str) -> list[str] | None:
    stripped = line.strip()
    if not stripped.startswith("@"):
        return None
    body = stripped.split("#", 1)[0].strip()
    parts = body.split()
    if not parts or any(not part.startswith("@") for part in parts):
        return None
    return [_tag_name(part) for part in parts]


def parse_feature_text(text: str, feature_rel: str) -> list[ScenarioRecord]:
    feature_tags: list[str] = []
    rule_tags: list[str] = []
    feature_title = ""
    pending: list[str] = []
    scenarios: list[ScenarioRecord] = []
    current: ScenarioRecord | None = None
    in_docstring = False
    saw_feature = False

    for line_number, raw in enumerate(text.splitlines(), start=1):
        stripped = raw.strip()
        if in_docstring:
            if _DOCSTRING.match(stripped):
                in_docstring = False
            continue
        if _DOCSTRING.match(stripped):
            in_docstring = True
            continue
        if not stripped or stripped.startswith("#"):
            continue
        parsed_tags = _tags_from_line(stripped)
        if parsed_tags is not None:
            pending.extend(parsed_tags)
            continue
        keyword = _KEYWORD.match(stripped)
        if keyword is None:
            if stripped.startswith("|") or _STEP.match(stripped):
                pending = []
            continue
        kind = keyword.group(1)
        title = keyword.group(2).strip()
        if kind == "Feature":
            feature_tags = list(pending)
            feature_title = title
            pending = []
            saw_feature = True
            current = None
            continue
        if kind == "Rule":
            rule_tags = list(pending)
            pending = []
            current = None
            continue
        if kind == "Background":
            pending = []
            current = None
            continue
        if kind in {"Examples", "Scenarios"}:
            if current is not None and pending:
                current.tags.update(tag for tag in pending if tag.startswith("bdd_"))
            pending = []
            continue
        if not saw_feature:
            raise ValueError(
                f"{feature_rel}:{line_number}: scenario appears before Feature"
            )
        tags = set(feature_tags + rule_tags + pending)
        current = ScenarioRecord(
            feature_rel=feature_rel,
            feature_title=feature_title,
            name=title,
            location=f"{feature_rel}:{line_number}",
            tags=tags,
        )
        scenarios.append(current)
        pending = []
    return scenarios


def _feature_parse_errors():
    """Failures that should be reported or retried with the fallback parser."""
    errors = (
        ArithmeticError,
        AssertionError,
        AttributeError,
        BufferError,
        EOFError,
        ImportError,
        LookupError,
        MemoryError,
        NameError,
        OSError,
        ReferenceError,
        RuntimeError,
        StopIteration,
        SyntaxError,
        SystemError,
        TypeError,
        ValueError,
        Warning,
    )
    try:
        from behave.parser import ParserError
    except ImportError:
        return errors
    return (*errors, ParserError)


def _load_behave_parser():
    try:
        from behave.parser import parse_file
    except ImportError:
        return None
    return parse_file


def parse_feature_file(path: Path, feature_rel: str) -> list[ScenarioRecord]:
    parse_file = _load_behave_parser()
    if parse_file is None:
        return parse_feature_text(path.read_text(encoding="utf-8"), feature_rel)
    try:
        feature = parse_file(str(path))
    except _feature_parse_errors():
        return parse_feature_text(path.read_text(encoding="utf-8"), feature_rel)
    if feature is None:
        raise ValueError(f"{feature_rel}: behave could not parse the feature")
    records: list[ScenarioRecord] = []

    def consume(scenarios, line_prefix: str) -> None:
        for scenario in scenarios or []:
            tags = {
                _tag_name(tag) for tag in getattr(scenario, "effective_tags", []) or []
            }
            name = str(getattr(scenario, "name", "") or "").strip()
            line = getattr(scenario, "line", 0) or 0
            records.append(
                ScenarioRecord(
                    feature_rel=feature_rel,
                    feature_title=str(getattr(feature, "name", "") or ""),
                    name=name,
                    location=f"{line_prefix}:{line}" if line else feature_rel,
                    tags=tags,
                )
            )

    consume(getattr(feature, "scenarios", []), feature_rel)
    for rule in getattr(feature, "rules", []) or []:
        consume(getattr(rule, "scenarios", []), feature_rel)
    return records


def shard_names_from_workflow(workflow: dict) -> list[str]:
    try:
        matrix = workflow["jobs"]["bddtest-shard"]["strategy"]["matrix"]
    except (KeyError, TypeError) as exc:
        raise SystemExit(
            "bddtest-shard matrix is missing from check-bddtest.yml"
        ) from exc
    names: list[str] = []
    include = matrix.get("include") if isinstance(matrix, dict) else None
    if isinstance(include, list) and include:
        for entry in include:
            if isinstance(entry, dict) and entry.get("shard"):
                names.append(str(entry["shard"]))
    elif isinstance(matrix, dict) and isinstance(matrix.get("shard"), list):
        names.extend(str(item) for item in matrix["shard"])
    ordered: list[str] = []
    seen: set[str] = set()
    for name in names:
        if name not in seen:
            seen.add(name)
            ordered.append(name)
    if not ordered:
        raise SystemExit("bddtest-shard matrix has no shards")
    return ordered


def pair_recorded(status: str, feature_rel: str, scenario_name: str) -> bool:
    feature_rel = feature_rel.replace("\\", "/")
    feature_name = feature_rel.rsplit("/", 1)[-1]
    repo_rel = f"tests/bdd/{feature_rel}"
    lines = status.replace("\\", "/").splitlines()
    feature_pattern = re.compile(rf"(?<![\w.-]){re.escape(feature_name)}(?![\w.-])")
    for index, _line in enumerate(lines):
        window = " ".join(lines[max(0, index - 1) : index + 2])
        if scenario_name not in window:
            continue
        if (
            feature_rel in window
            or repo_rel in window
            or feature_pattern.search(window)
        ):
            return True
    return False


def evaluate(root: Path) -> tuple[list[str], Counter]:
    workflow_path = root / ".github/workflows/check-bddtest.yml"
    if yaml is None:
        raise SystemExit(
            "PyYAML is required to read .github/workflows/check-bddtest.yml"
        )
    workflow = yaml.safe_load(workflow_path.read_text(encoding="utf-8"))
    names = shard_names_from_workflow(workflow)
    shards = {f"bdd_{name}" for name in names}
    features_dir = root / "tests/bdd/features"
    status_path = root / "tests/bdd/BDD_STATUS.md"
    errors: list[str] = []
    counts: Counter = Counter()
    if not features_dir.is_dir():
        errors.append(f"{features_dir.relative_to(root)}: directory not found")
        feature_paths: list[Path] = []
    else:
        feature_paths = sorted(features_dir.rglob("*.feature"))
        if not feature_paths:
            errors.append(f"{features_dir.relative_to(root)}: no feature files found")
    status = status_path.read_text(encoding="utf-8") if status_path.is_file() else ""
    if not status_path.is_file():
        errors.append(f"{status_path.relative_to(root)}: file not found")
    seen_pairs: set[tuple[str, str]] = set()
    for path in feature_paths:
        feature_rel = path.relative_to(root / "tests/bdd").as_posix()
        try:
            records = parse_feature_file(path, feature_rel)
        except _feature_parse_errors() as exc:
            errors.append(f"{feature_rel}: {exc}")
            continue
        if not records:
            errors.append(f"{feature_rel}: feature has no scenarios")
        for record in records:
            if not record.name:
                errors.append(f"{record.location}: scenario has no name")
                continue
            bdd_tags = {tag for tag in record.tags if tag.startswith("bdd_")}
            if len(bdd_tags) != 1 or not bdd_tags <= shards:
                errors.append(
                    f"{record.location}: expected exactly one known BDD shard tag, got {sorted(bdd_tags)}"
                )
            else:
                counts.update(bdd_tags)
            pair = (record.feature_rel, record.name)
            if pair in seen_pairs:
                continue
            seen_pairs.add(pair)
            if status and not pair_recorded(status, record.feature_rel, record.name):
                errors.append(
                    f"{status_path.relative_to(root)}: missing entry for {record.feature_rel} :: {record.name}"
                )
    for shard in sorted(shards):
        if not counts[shard]:
            errors.append(f"{shard}: empty BDD shard")
        print(f"{shard}: {counts[shard]} scenarios")
    actions_dir = root / ".github/actions"
    if actions_dir.is_dir():
        bdd_src = str(root / "tests/bdd/src")
        if bdd_src not in sys.path:
            sys.path.insert(0, bdd_src)
        from spark_bdd.ci_manifest_audit import audit_composite_actions_dir

        for issue in audit_composite_actions_dir(actions_dir):
            errors.append(f".github/actions/{issue}")
    return errors, counts


def main() -> int:
    root = Path(__file__).resolve().parent.parent
    errors, counts = evaluate(root)
    if errors:
        sys.exit("\n".join(errors))
    print(f"All {sum(counts.values())} scenarios belong to exactly one CI shard")
    return 0


if __name__ == "__main__":
    sys.exit(main())
