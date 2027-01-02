"""Static validator for GitHub Actions composite action manifests (`.github/actions/*/action.yml`)."""

from __future__ import annotations

import re
from pathlib import Path

try:
    import yaml as _yaml
except ImportError:  # pragma: no cover - fallback parser covers environments without PyYAML
    _yaml = None  # type: ignore[assignment]

_FORBIDDEN_CONTEXT_RE = re.compile(r"(?<![A-Za-z0-9_.-])(?:job|secrets|strategy|matrix|needs|vars)\s*(?:\.|\[)")
_EXPR_RE = re.compile(r"\$\{\{(.*?)\}\}", flags=re.DOTALL)
_STEP_PATH_RE = re.compile(r"runs\.steps\[\d+\]")
_SINGLE_QUOTED_RE = re.compile(r"'(?:''|[^'])*'")
_DOUBLE_QUOTED_RE = re.compile(r'"(?:\\.|[^"\\])*"')


def parse_yaml_mapping(raw_yaml: str, *, prefer_pyyaml: bool = True) -> object:
    """Parse an action manifest via PyYAML when available, or a minimal YAML block/list parser."""
    if prefer_pyyaml and _yaml is not None:
        return _yaml.safe_load(raw_yaml)
    return _parse_minimal_yaml(raw_yaml)


def _unquote_scalar(raw: str) -> object:
    val = raw.strip()
    if not val:
        return ""
    if _SINGLE_QUOTED_RE.fullmatch(val):
        return val[1:-1].replace("''", "'")
    if _DOUBLE_QUOTED_RE.fullmatch(val):
        return val[1:-1].replace('\\"', '"').replace("\\\\", "\\")
    if val in {"true", "True"}:
        return True
    if val in {"false", "False"}:
        return False
    if val.isdigit():
        return int(val)
    return val


def _parse_minimal_yaml(raw_yaml: str) -> object:
    lines = raw_yaml.splitlines()
    total = len(lines)

    def next_significant(idx: int) -> tuple[int, int, str] | None:
        while idx < total:
            line = lines[idx]
            stripped = line.strip()
            if stripped and not stripped.startswith("#"):
                return idx, len(line) - len(line.lstrip(" ")), stripped
            idx += 1
        return None

    def parse_block_scalar(start_idx: int, parent_indent: int, folded: bool) -> tuple[str, int]:
        chunks: list[str] = []
        block_indent: int | None = None
        idx = start_idx
        while idx < total:
            raw = lines[idx]
            if not raw.strip():
                if block_indent is not None:
                    chunks.append("")
                idx += 1
                continue
            indent = len(raw) - len(raw.lstrip(" "))
            if indent <= parent_indent:
                break
            if block_indent is None:
                block_indent = indent
            chunks.append(raw[block_indent:])
            idx += 1
        joiner = " " if folded else "\n"
        return joiner.join(chunks).rstrip("\n"), idx

    def parse_node(idx: int, min_indent: int) -> tuple[object, int]:
        peek = next_significant(idx)
        if peek is None or peek[1] < min_indent:
            return {}, idx
        if peek[2].startswith("- ") or peek[2] == "-":
            items: list[object] = []
            list_indent = peek[1]
            cur = peek[0]
            while True:
                nxt = next_significant(cur)
                if nxt is None or nxt[1] != list_indent or not (nxt[2].startswith("- ") or nxt[2] == "-"):
                    break
                cur_idx, _, text = nxt
                rest = text[1:].strip()
                if not rest:
                    child, cur = parse_node(cur_idx + 1, list_indent + 1)
                    items.append(child)
                elif ":" in rest:
                    k, v = rest.split(":", 1)
                    entry: dict[str, object] = {}
                    cur = _assign_key_value(entry, k.strip(), v.strip(), cur_idx, list_indent + 2)
                    extra_peek = next_significant(cur)
                    if extra_peek is not None and extra_peek[1] >= list_indent + 2:
                        extra, cur = parse_node(cur, list_indent + 2)
                        if isinstance(extra, dict):
                            entry.update(extra)
                    items.append(entry)
                else:
                    items.append(_unquote_scalar(rest))
                    cur = cur_idx + 1
            return items, cur

        mapping: dict[str, object] = {}
        map_indent = peek[1]
        cur = peek[0]
        while True:
            nxt = next_significant(cur)
            if nxt is None or nxt[1] < map_indent:
                break
            cur_idx, indent, text = nxt
            if indent != map_indent or text.startswith("-") or ":" not in text:
                break
            key, val = text.split(":", 1)
            cur = _assign_key_value(mapping, key.strip(), val.strip(), cur_idx, map_indent)
        return mapping, cur

    def _assign_key_value(target: dict[str, object], key: str, val: str, line_idx: int, key_indent: int) -> int:
        if val in {"|", "|-", "|+", ">", ">-", ">+"}:
            scalar, next_idx = parse_block_scalar(line_idx + 1, key_indent, val.startswith(">"))
            target[key] = scalar
            return next_idx
        if not val:
            child, next_idx = parse_node(line_idx + 1, key_indent + 1)
            target[key] = child
            return next_idx
        target[key] = _unquote_scalar(val)
        return line_idx + 1

    if next_significant(0) is None:
        return None
    parsed, _ = parse_node(0, 0)
    return parsed


def _check_expression(expr: str, location: str, issues: list[str]) -> None:
    scrubbed = re.sub(r"'(?:''|[^'])*'", "''", expr)
    for match in _FORBIDDEN_CONTEXT_RE.finditer(scrubbed):
        token = match.group(0).strip()
        issues.append(f"{location}: disallowed context `{token}` in `{expr.strip()}`")


def _scan_expressions(node: object, path: str, issues: list[str]) -> None:
    if isinstance(node, str):
        for expr in _EXPR_RE.findall(node):
            _check_expression(expr, path, issues)
    elif isinstance(node, dict):
        for key, value in node.items():
            child_path = f"{path}.{key}" if path else str(key)
            if _STEP_PATH_RE.fullmatch(path) and key == "if" and isinstance(value, str):
                bare_if = _EXPR_RE.sub(lambda m: m.group(1), value)
                _check_expression(bare_if, child_path, issues)
            else:
                _scan_expressions(value, child_path, issues)
    elif isinstance(node, list):
        for idx, item in enumerate(node):
            _scan_expressions(item, f"{path}[{idx}]", issues)


def find_composite_action_issues(raw_yaml: str, *, prefer_pyyaml: bool = True) -> list[str]:
    """Return schema/template violations for a composite `action.yml` payload."""
    try:
        doc = parse_yaml_mapping(raw_yaml, prefer_pyyaml=prefer_pyyaml)
    except Exception as exc:  # noqa: BLE001 - surface YAML syntax errors as audit findings
        if _yaml is not None and isinstance(exc, _yaml.YAMLError):
            return [f"root: invalid YAML syntax ({exc})"]
        raise
    if not isinstance(doc, dict):
        return ["root: manifest must be a YAML mapping"]
    issues: list[str] = []
    if "env" in doc:
        issues.append("env: top-level `env` is not supported in composite actions")

    static_fields: list[tuple[str, object]] = [
        ("name", doc.get("name")),
        ("description", doc.get("description")),
        ("author", doc.get("author")),
    ]
    branding = doc.get("branding")
    if isinstance(branding, dict):
        for key in ("icon", "color"):
            static_fields.append((f"branding.{key}", branding.get(key)))
    inputs = doc.get("inputs")
    if isinstance(inputs, dict):
        for input_id, spec in inputs.items():
            if isinstance(spec, dict):
                for key in ("description", "default", "deprecationMessage"):
                    static_fields.append((f"inputs.{input_id}.{key}", spec.get(key)))
    outputs = doc.get("outputs")
    if isinstance(outputs, dict):
        for output_id, spec in outputs.items():
            if isinstance(spec, dict):
                static_fields.append((f"outputs.{output_id}.description", spec.get("description")))

    for field_path, value in static_fields:
        if isinstance(value, str) and "${{" in value:
            issues.append(f"{field_path}: metadata field contains expression")

    _scan_expressions(doc, "", issues)
    return issues


def normalize_step_if(raw_if: str) -> str:
    """Strip optional `${{ ... }}` wrappers and collapse whitespace for a step `if` condition."""
    unwrapped = _EXPR_RE.sub(lambda m: m.group(1), raw_if)
    return " ".join(unwrapped.split())


def audit_composite_actions_dir(actions_dir: Path) -> list[str]:
    """Audit every `*/action.yml` and `*/action.yaml` under `actions_dir`."""
    errors: list[str] = []
    manifests = sorted({*actions_dir.glob("*/action.yml"), *actions_dir.glob("*/action.yaml")})
    for manifest in manifests:
        rel = f"{manifest.parent.name}/{manifest.name}"
        for issue in find_composite_action_issues(manifest.read_text(encoding="utf-8")):
            errors.append(f"{rel}: {issue}")
    return errors
