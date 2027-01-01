#!/usr/bin/env python3
"""Build spark_bdd and run one Behave shard, or the full suite, on the host."""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
from pathlib import Path

BDD_ROOT = Path(__file__).resolve().parents[1]
REPO_ROOT = BDD_ROOT.parents[1]
SRC = BDD_ROOT / "src"
if str(SRC) not in sys.path:
    sys.path.insert(0, str(SRC))

from spark_bdd import config  # noqa: E402


def _missing_wasm_plugins() -> list[str]:
    release_dir = REPO_ROOT / "plugins" / "target" / "wasm32-wasip2" / "release"
    missing: list[str] = []
    for manifest in sorted((REPO_ROOT / "plugins").glob("spark-plugin-*/spark-plugin.toml")):
        crate_name = manifest.parent.name
        artifact = f"{crate_name.replace('-', '_')}.wasm"
        if not (release_dir / artifact).is_file():
            missing.append(crate_name)
    return missing


def ensure_wasm_plugins() -> None:
    missing = _missing_wasm_plugins()
    if not missing:
        return
    command = [
        "cargo",
        "build",
        "--manifest-path",
        str(REPO_ROOT / "plugins" / "Cargo.toml"),
        "--workspace",
        "--exclude",
        "spark-plugin-guest",
        "--target",
        "wasm32-wasip2",
        "--release",
    ]
    print(f"[spark-bdd] Building {len(missing)} missing WASM plugins", flush=True)
    subprocess.run(command, cwd=REPO_ROOT, check=True)


def cargo_build(binary: str, features: str | None = None) -> None:
    cmd = ["cargo", "build"]
    if features:
        cmd.extend(["--features", features])
    cmd.extend(["--bin", binary])
    print(f"[spark-bdd] {' '.join(cmd)}", flush=True)
    subprocess.run(cmd, cwd=REPO_ROOT, check=True)


def codegen(devtools: bool = False) -> None:
    cmd = ["draki", "build", "--codegen-only"]
    if devtools:
        cmd.append("--devtools")
    print(f"[spark-bdd] {' '.join(cmd)}", flush=True)
    subprocess.run(cmd, cwd=REPO_ROOT, check=True)


def needs_xvfb(shard: str | None) -> bool:
    if sys.platform != "linux" or os.environ.get("DISPLAY"):
        return False
    return shard in (None, "gui_launcher")


def behave_command(shard: str | None, extra: list[str]) -> list[str]:
    command = [sys.executable, "-m", "behave"]
    if shard:
        command.extend(["--tags", f"@bdd_{shard}"])
    command.extend(extra)
    return command


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Run the Draki Spark Behave suite")
    parser.add_argument("--shard", choices=config.SHARDS)
    parser.add_argument("--native", action="store_true", help="Run on the host instead of a container")
    parser.add_argument("--skip-codegen", action="store_true")
    parser.add_argument("--skip-build", action="store_true")
    parser.add_argument("--artifacts-dir")
    args, extra = parser.parse_known_args(argv)
    del args.native

    if not args.skip_build:
        ensure_wasm_plugins()
        cargo_build("spark_bdd")
        if args.shard in (None, "gui_launcher"):
            if not args.skip_codegen:
                codegen(devtools=True)
            cargo_build("spark", features="devtools")

    env = dict(os.environ)
    env["PYTHONUTF8"] = "1"
    env["PYTHONIOENCODING"] = "utf-8"
    env["PYTHONPATH"] = str(SRC) if not env.get("PYTHONPATH") else str(SRC) + os.pathsep + env["PYTHONPATH"]
    if args.artifacts_dir:
        env["SPARK_BDD_ARTIFACTS_DIR"] = args.artifacts_dir

    command = behave_command(args.shard, extra)
    if needs_xvfb(args.shard):
        command = ["bash", str(BDD_ROOT / "docker" / "xvfb-run-bdd.sh"), *command]
    print(f"[spark-bdd] {' '.join(command)}", flush=True)
    completed = subprocess.run(command, cwd=BDD_ROOT, env=env, check=False)
    return int(completed.returncode)


if __name__ == "__main__":
    sys.exit(main())
