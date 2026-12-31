#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""Synchronize local workspace and standalone plugin versions in Cargo.lock.

Release Please bumps crate versions in Cargo.toml (and plugin manifests) on a
release PR branch, but it does not rewrite Cargo.lock. This tool finds every
workspace member and every standalone plugin crate, then updates source-less
``[[package]]`` entries — the path/workspace crates — so the lockfiles match.

Default mode rewrites lockfiles in place and prints each changed relative path.
``--check`` prints the same paths, changes nothing, and exits 1 when drift exists.
``--self-test`` runs the unit tests in this file.
"""

from __future__ import annotations

import argparse
import glob
import os
import re
import sys
import unittest
from pathlib import Path

try:
    import tomllib
except ModuleNotFoundError:  # pragma: no cover - Python 3.11+ ships tomllib
    tomllib = None  # type: ignore[assignment]


PACKAGE_HEADER_RE = re.compile(r"(?m)^(?=\[\[package\]\]\n)")
NAME_LINE_RE = re.compile(r'(?m)^name = "([^"]+)"\s*$')
SOURCE_LINE_RE = re.compile(r"(?m)^source = ")
VERSION_LINE_RE = re.compile(r'(?m)^version = "([^"]+)"\s*$')

SKIP_DIR_NAMES = frozenset(
    {
        ".build",
        ".git",
        ".next",
        ".venv",
        "__pycache__",
        "dist",
        "node_modules",
        "target",
    }
)


def _require_tomllib():
    if tomllib is None:
        raise RuntimeError(
            "sync_cargo_lock_versions.py requires Python 3.11+ (tomllib) "
            "or the third-party 'tomli' package"
        )
    return tomllib


def load_toml(path):
    parser = _require_tomllib()
    return parser.loads(path.read_text(encoding="utf-8"))


def iter_repo_files(repo_root, filename):
    matches = []
    for dirpath, dirnames, filenames in os.walk(repo_root):
        dirnames[:] = sorted(name for name in dirnames if name not in SKIP_DIR_NAMES)
        if filename in filenames:
            matches.append(Path(dirpath) / filename)
    matches.sort(key=lambda path: path.relative_to(repo_root).as_posix())
    return matches


def resolve_package_version(raw_version, workspace_version, manifest_path, workspace_manifest):
    """Return a concrete version string, or None when the manifest has no version."""
    if isinstance(raw_version, str):
        return raw_version
    if isinstance(raw_version, dict) and raw_version.get("workspace") is True:
        if not isinstance(workspace_version, str):
            raise TypeError(
                "%s inherits workspace version, but %s has no "
                "[workspace.package].version"
                % (manifest_path, workspace_manifest)
            )
        return workspace_version
    return None


def collect_workspace_versions(manifest_path, manifest):
    """Versions declared by one Cargo workspace, including inherited members."""
    workspace_root = manifest_path.parent
    workspace = manifest.get("workspace") or {}
    workspace_package = workspace.get("package") or {}
    workspace_version = workspace_package.get("version")
    if not isinstance(workspace_version, str):
        workspace_version = None

    candidate_paths = []
    if "package" in manifest:
        candidate_paths.append(manifest_path.resolve())

    for member in workspace.get("members") or []:
        if not isinstance(member, str):
            continue
        if member == ".":
            member_dirs = [workspace_root]
        elif glob.has_magic(member):
            member_dirs = sorted(
                path for path in workspace_root.glob(member) if path.is_dir()
            )
        else:
            member_dirs = [workspace_root / member]
        for member_dir in member_dirs:
            member_manifest = (member_dir / "Cargo.toml").resolve()
            if member_manifest.is_file() and member_manifest not in candidate_paths:
                candidate_paths.append(member_manifest)

    versions = {}
    resolved_workspace_manifest = manifest_path.resolve()
    for pkg_manifest_path in candidate_paths:
        if pkg_manifest_path == resolved_workspace_manifest:
            package = manifest.get("package") or {}
        else:
            package = load_toml(pkg_manifest_path).get("package") or {}
        name = package.get("name")
        if not isinstance(name, str) or not name:
            continue
        version = resolve_package_version(
            package.get("version"),
            workspace_version,
            pkg_manifest_path,
            manifest_path,
        )
        if version is not None:
            versions[name] = version
    return versions


def collect_local_crate_versions(repo_root):
    """Map crate name -> version for workspace members and standalone plugins.

    Workspace manifests win over a later standalone crate of the same name.
    Nested workspaces (each plugin that carries its own ``[workspace]`` table)
    contribute their own package version.
    """
    versions = {}
    standalone_manifests = []
    for manifest_path in iter_repo_files(repo_root, "Cargo.toml"):
        parsed = load_toml(manifest_path)
        if "workspace" in parsed:
            versions.update(collect_workspace_versions(manifest_path, parsed))
        else:
            standalone_manifests.append(manifest_path)

    for manifest_path in standalone_manifests:
        package = load_toml(manifest_path).get("package") or {}
        name = package.get("name")
        raw_version = package.get("version")
        if (
            isinstance(name, str)
            and name
            and isinstance(raw_version, str)
            and name not in versions
        ):
            versions[name] = raw_version
    return versions


def discover_lockfiles(repo_root):
    return [
        path.relative_to(repo_root).as_posix()
        for path in iter_repo_files(repo_root, "Cargo.lock")
    ]


def sync_cargo_lock_text(content, local_versions):
    """Rewrite local ``[[package]]`` versions. Registry/git packages stay put."""
    parts = PACKAGE_HEADER_RE.split(content)
    if len(parts) <= 1:
        return content

    updated_parts = [parts[0]]
    for block in parts[1:]:
        if SOURCE_LINE_RE.search(block):
            updated_parts.append(block)
            continue
        name_match = NAME_LINE_RE.search(block)
        if not name_match:
            updated_parts.append(block)
            continue
        expected_version = local_versions.get(name_match.group(1))
        if expected_version is None:
            updated_parts.append(block)
            continue
        updated_parts.append(
            VERSION_LINE_RE.sub(
                lambda _match, version=expected_version: 'version = "%s"' % version,
                block,
                count=1,
            )
        )
    return "".join(updated_parts)


def sync_repo_lockfiles(repo_root, write):
    """Return lockfile paths that differ from the manifests.

    When ``write`` is false, files are left untouched (``--check``).
    """
    local_versions = collect_local_crate_versions(repo_root)
    changed = []
    for rel_lock in discover_lockfiles(repo_root):
        lock_path = repo_root / rel_lock
        original = lock_path.read_text(encoding="utf-8")
        updated = sync_cargo_lock_text(original, local_versions)
        if updated != original:
            if write:
                lock_path.write_text(updated, encoding="utf-8")
            changed.append(lock_path)
    return changed


def main(argv):
    parser = argparse.ArgumentParser(
        description=(
            "Synchronize local workspace and standalone plugin crate versions "
            "in Cargo.lock files."
        )
    )
    parser.add_argument(
        "repo_root",
        nargs="?",
        type=Path,
        help="Repository root (defaults to the parent of this script).",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="Report lockfiles that would change and exit 1 without writing.",
    )
    args = parser.parse_args(argv)
    repo_root = (
        args.repo_root.resolve()
        if args.repo_root is not None
        else Path(__file__).resolve().parents[1]
    )
    if not repo_root.is_dir():
        parser.error("repository root does not exist: %s" % repo_root)

    changed = sync_repo_lockfiles(repo_root, write=not args.check)
    for lock_path in changed:
        print(lock_path.relative_to(repo_root).as_posix())
    if args.check and changed:
        return 1
    return 0


class SyncCargoLockTests(unittest.TestCase):
    def test_rewrites_only_source_less_local_packages(self):
        original = "\n".join(
            [
                "# This file is automatically @generated by Cargo.",
                "version = 4",
                "",
                "[[package]]",
                'name = "spark-core"',
                'version = "0.1.0"',
                "dependencies = [",
                ' "anyhow",',
                "]",
                "",
                "[[package]]",
                'name = "spark-core"',
                'version = "0.1.0"',
                'source = "git+https://example.invalid/spark.git"',
                "",
                "[[package]]",
                'name = "anyhow"',
                'version = "1.0.105"',
                'source = "registry+https://github.com/rust-lang/crates.io-index"',
                'checksum = "abc"',
                "",
                "[[package]]",
                'name = "unrelated-local"',
                'version = "9.9.9"',
                "",
            ]
        )
        updated = sync_cargo_lock_text(
            original, {"spark-core": "0.2.0", "missing": "1.2.3"}
        )
        self.assertIn('name = "spark-core"\nversion = "0.2.0"\ndependencies', updated)
        self.assertIn(
            'name = "spark-core"\nversion = "0.1.0"\nsource = "git+https://example.invalid/spark.git"',
            updated,
        )
        self.assertIn('name = "anyhow"\nversion = "1.0.105"', updated)
        self.assertIn('checksum = "abc"', updated)
        self.assertIn('name = "unrelated-local"\nversion = "9.9.9"', updated)
        self.assertEqual(sync_cargo_lock_text("version = 4\n", {"a": "1.0.0"}), "version = 4\n")
        self.assertEqual(sync_cargo_lock_text("", {"a": "1.0.0"}), "")

    def test_collects_workspace_inheritance_and_standalone_plugins(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Cargo.toml").write_text(
                "\n".join(
                    [
                        "[workspace]",
                        'resolver = "2"',
                        "members = [",
                        '    ".",',
                        '    "crates/*",',
                        "]",
                        "exclude = [",
                        '    "plugins/spark-plugin-ai",',
                        "]",
                        "",
                        "[workspace.package]",
                        'version = "0.3.0"',
                        "",
                        "[package]",
                        'name = "spark"',
                        "version.workspace = true",
                        "",
                    ]
                ),
                encoding="utf-8",
            )
            core = root / "crates" / "spark-core"
            core.mkdir(parents=True)
            (core / "Cargo.toml").write_text(
                "\n".join(
                    [
                        "[package]",
                        'name = "spark-core"',
                        "version.workspace = true",
                        "",
                    ]
                ),
                encoding="utf-8",
            )
            plugin = root / "plugins" / "spark-plugin-ai"
            plugin.mkdir(parents=True)
            (plugin / "Cargo.toml").write_text(
                "\n".join(
                    [
                        "[package]",
                        'name = "spark-plugin-ai"',
                        'version = "0.3.1"',
                        "",
                    ]
                ),
                encoding="utf-8",
            )
            builtin = root / "crates" / "spark-plugins-builtin"
            builtin.mkdir(parents=True)
            (builtin / "Cargo.toml").write_text(
                "\n".join(
                    [
                        "[workspace]",
                        "",
                        "[package]",
                        'name = "spark-plugins-builtin"',
                        'version = "0.3.2"',
                        "",
                    ]
                ),
                encoding="utf-8",
            )
            (root / "target" / "hidden").mkdir(parents=True)
            (root / "target" / "hidden" / "Cargo.lock").write_text(
                '[[package]]\nname = "spark-core"\nversion = "0.0.1"\n',
                encoding="utf-8",
            )
            (root / "node_modules" / "pkg").mkdir(parents=True)
            (root / "node_modules" / "pkg" / "Cargo.lock").write_text(
                '[[package]]\nname = "spark-core"\nversion = "0.0.1"\n',
                encoding="utf-8",
            )
            lock = plugin / "Cargo.lock"
            lock.write_text(
                "\n".join(
                    [
                        "version = 4",
                        "",
                        "[[package]]",
                        'name = "spark-plugin-ai"',
                        'version = "0.1.0"',
                        "dependencies = [",
                        ' "serde",',
                        "]",
                        "",
                        "[[package]]",
                        'name = "spark-core"',
                        'version = "0.1.0"',
                        "",
                        "[[package]]",
                        'name = "serde"',
                        'version = "1.0.210"',
                        'source = "registry+https://github.com/rust-lang/crates.io-index"',
                        'checksum = "fff"',
                        "",
                    ]
                ),
                encoding="utf-8",
            )
            versions = collect_local_crate_versions(root)
            self.assertEqual(
                versions,
                {
                    "spark": "0.3.0",
                    "spark-core": "0.3.0",
                    "spark-plugin-ai": "0.3.1",
                    "spark-plugins-builtin": "0.3.2",
                },
            )
            discovered = discover_lockfiles(root)
            self.assertEqual(discovered, ["plugins/spark-plugin-ai/Cargo.lock"])

            import io
            from contextlib import redirect_stdout

            check_out = io.StringIO()
            with redirect_stdout(check_out):
                code = main(["--check", str(root)])
            self.assertEqual(code, 1)
            self.assertEqual(
                check_out.getvalue().strip(),
                "plugins/spark-plugin-ai/Cargo.lock",
            )
            self.assertIn('version = "0.1.0"', lock.read_text(encoding="utf-8"))

            write_out = io.StringIO()
            with redirect_stdout(write_out):
                code = main([str(root)])
            self.assertEqual(code, 0)
            self.assertEqual(
                write_out.getvalue().strip(),
                "plugins/spark-plugin-ai/Cargo.lock",
            )
            rewritten = lock.read_text(encoding="utf-8")
            self.assertIn('name = "spark-plugin-ai"\nversion = "0.3.1"', rewritten)
            self.assertIn('name = "spark-core"\nversion = "0.3.0"', rewritten)
            self.assertIn('name = "serde"\nversion = "1.0.210"', rewritten)
            self.assertIn('checksum = "fff"', rewritten)
            self.assertEqual(main(["--check", str(root)]), 0)
            stamped = lock.stat().st_mtime_ns
            self.assertEqual(main(["--check", str(root)]), 0)
            self.assertEqual(lock.stat().st_mtime_ns, stamped)

    def test_missing_workspace_version_is_an_error(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Cargo.toml").write_text(
                "\n".join(
                    [
                        "[workspace]",
                        "members = [",
                        '    "crates/spark-core",',
                        "]",
                        "",
                    ]
                ),
                encoding="utf-8",
            )
            core = root / "crates" / "spark-core"
            core.mkdir(parents=True)
            (core / "Cargo.toml").write_text(
                "\n".join(
                    [
                        "[package]",
                        'name = "spark-core"',
                        "version.workspace = true",
                        "",
                    ]
                ),
                encoding="utf-8",
            )
            with self.assertRaises(TypeError):
                collect_local_crate_versions(root)

    def test_workspace_version_wins_over_standalone_duplicate(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Cargo.toml").write_text(
                "\n".join(
                    [
                        "[workspace]",
                        "members = [",
                        '    "crates/shared",',
                        "]",
                        "",
                        "[workspace.package]",
                        'version = "1.0.0"',
                        "",
                    ]
                ),
                encoding="utf-8",
            )
            shared = root / "crates" / "shared"
            shared.mkdir(parents=True)
            (shared / "Cargo.toml").write_text(
                "\n".join(
                    [
                        "[package]",
                        'name = "shared"',
                        "version.workspace = true",
                        "",
                    ]
                ),
                encoding="utf-8",
            )
            extra = root / "extra"
            extra.mkdir()
            (extra / "Cargo.toml").write_text(
                '[package]\nname = "shared"\nversion = "9.9.9"\n',
                encoding="utf-8",
            )
            self.assertEqual(collect_local_crate_versions(root)["shared"], "1.0.0")


def _entry(argv):
    if "--self-test" in argv:
        index = argv.index("--self-test")
        unittest.main(argv=[argv[0], *argv[index + 1 :]], module=__name__)
        return 0
    return main(argv[1:])


if __name__ == "__main__":
    raise SystemExit(_entry(sys.argv))
