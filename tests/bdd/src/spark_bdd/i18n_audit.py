"""Audit visible UI text and external locale catalogs for raw or broken i18n keys."""

from __future__ import annotations

import json
import re
from collections.abc import Iterable, Mapping, Set
from functools import lru_cache
from pathlib import Path
from typing import Any

from spark_bdd import config

_I18N_NAMESPACES = (
    "shell",
    "triggers",
    "actionDrawer",
    "preview",
    "snippetFill",
    "cheatsheet",
    "onboarding",
    "settings",
    "permissions",
    "system",
    "errors",
    "help",
)

_FILE_EXTENSIONS = frozenset(
    {
        "json",
        "toml",
        "yaml",
        "yml",
        "md",
        "mdx",
        "rs",
        "ts",
        "tsx",
        "js",
        "py",
        "lock",
        "html",
        "css",
        "txt",
        "log",
    }
)

_DOTTED_KEY_RE = re.compile(
    r"\b(?:" + "|".join(_I18N_NAMESPACES) + r")\.[a-zA-Z][A-Za-z0-9_-]*(?:\.[A-Za-z0-9_-]+)*\b"
)
_UNRESOLVED_ICU_RE = re.compile(
    r"(?<!\{)\{(?:count|shortcut|hotkey|page|total|permission|plugin|description|detail)\}(?!\})"
)
_MISSING_MARKER_RE = re.compile(r"\[missing\b|MISSING_TRANSLATION", re.IGNORECASE)


def flatten_locale_dict(payload: Mapping[str, Any], *, prefix: str = "") -> dict[str, str]:
    """Flatten a nested `locales/*.json` catalog into dotted `key -> template` pairs."""
    flattened: dict[str, str] = {}
    for raw_key, value in payload.items():
        key = f"{prefix}.{raw_key}" if prefix else str(raw_key)
        if isinstance(value, Mapping):
            flattened.update(flatten_locale_dict(value, prefix=key))
        else:
            flattened[key] = "" if value is None else str(value)
    return flattened


@lru_cache(maxsize=4)
def _cached_catalog_keys(locales_root: str) -> frozenset[str]:
    base = Path(locales_root)
    keys: set[str] = set()
    for name in ("en.json", "zh-CN.json"):
        path = base / name
        if not path.is_file():
            continue
        loaded = json.loads(path.read_text(encoding="utf-8"))
        if isinstance(loaded, Mapping):
            keys.update(flatten_locale_dict(loaded))
    return frozenset(keys)


def load_locale_catalog_keys(locales_dir: Path | None = None) -> frozenset[str]:
    """Return the union of flattened keys from `locales/en.json` and `locales/zh-CN.json`."""
    resolved = (locales_dir or (config.REPO_ROOT / "locales")).resolve()
    return _cached_catalog_keys(str(resolved))


def catalog_parity_issues(locales_dir: Path | None = None) -> list[str]:
    """Verify `en.json` and `zh-CN.json` share identical non-empty keys with no raw self-echoes."""
    base = (locales_dir or (config.REPO_ROOT / "locales")).resolve()
    en_path = base / "en.json"
    zh_path = base / "zh-CN.json"
    issues: list[str] = []
    if not en_path.is_file():
        return [f"Missing English catalog: {en_path.name}"]
    if not zh_path.is_file():
        return [f"Missing zh-CN catalog: {zh_path.name}"]
    en_map = flatten_locale_dict(json.loads(en_path.read_text(encoding="utf-8")))
    zh_map = flatten_locale_dict(json.loads(zh_path.read_text(encoding="utf-8")))

    missing_in_zh = sorted(set(en_map) - set(zh_map))
    extra_in_zh = sorted(set(zh_map) - set(en_map))
    if missing_in_zh:
        issues.append(f"zh-CN.json missing keys: {missing_in_zh}")
    if extra_in_zh:
        issues.append(f"zh-CN.json extra keys: {extra_in_zh}")
    empty_zh = sorted(key for key, val in zh_map.items() if not val.strip() or val.strip() == key)
    if empty_zh:
        issues.append(f"zh-CN.json empty or self-echoed keys: {empty_zh}")
    return issues


def _is_raw_dotted_token(token: str, known_keys: Set[str]) -> bool:
    if token in known_keys:
        return True
    parts = token.split(".")
    if len(parts) == 2 and parts[1].lower() in _FILE_EXTENSIONS:
        return False
    return True


def find_broken_i18n_texts(
    texts: Iterable[str],
    *,
    catalog_keys: Set[str] | None = None,
) -> list[str]:
    """Return sorted visible UI strings that expose raw i18n keys or uninterpolated ICU tokens."""
    known = load_locale_catalog_keys() if catalog_keys is None else catalog_keys
    broken: set[str] = set()
    for raw in texts:
        text = raw.strip()
        if not text:
            continue
        if text in known or _UNRESOLVED_ICU_RE.search(text) or _MISSING_MARKER_RE.search(text):
            broken.add(text)
            continue
        for match in _DOTTED_KEY_RE.finditer(text):
            if _is_raw_dotted_token(match.group(0), known):
                broken.add(text)
                break
    return sorted(broken)


def assert_no_broken_i18n_texts(
    texts: Iterable[str],
    *,
    catalog_keys: Set[str] | None = None,
) -> None:
    """Fail loudly if any visible UI text contains a raw or broken i18n key."""
    broken = find_broken_i18n_texts(texts, catalog_keys=catalog_keys)
    if broken:
        raise AssertionError(f"Broken or untranslated i18n keys visible in UI: {broken!r}")
