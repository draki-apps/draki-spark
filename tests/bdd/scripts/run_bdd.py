#!/usr/bin/env python3
"""Build the DevTools `spark` binary and run one Behave shard or the full suite."""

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
from spark_bdd.drivers._process import terminate_process  # noqa: E402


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


def cargo_build_spark() -> None:
    cmd = ["cargo", "build", "--features", "devtools", "--bin", "spark"]
    print(f"[spark-bdd] {' '.join(cmd)}", flush=True)
    subprocess.run(cmd, cwd=REPO_ROOT, check=True)


def codegen_devtools() -> None:
    cmd = ["draki", "build", "--codegen-only", "--devtools"]
    print(f"[spark-bdd] {' '.join(cmd)}", flush=True)
    subprocess.run(cmd, cwd=REPO_ROOT, check=True)


def needs_xvfb() -> bool:
    return sys.platform.startswith("linux") and not os.environ.get("DISPLAY")


def behave_command(shard: str | None, extra: list[str]) -> list[str]:
    command = [sys.executable, "-m", "behave"]
    if shard:
        command.extend(["--tags", f"@bdd_{shard}"])
    command.extend(extra)
    return command


def suite_timeout_seconds(shard: str | None) -> float:
    raw = os.environ.get("SPARK_BDD_SUITE_TIMEOUT", "").strip()
    if raw:
        return float(raw)
    return config.SHARD_SUITE_TIMEOUT if shard else config.FULL_SUITE_TIMEOUT


def run_bounded_suite(
    command: list[str],
    *,
    cwd: Path,
    env: dict[str, str],
    timeout_s: float,
) -> int:
    """Run `command` in an isolated process group and sweep all descendants on exit or timeout."""
    popen_kwargs: dict[str, object] = {"cwd": cwd, "env": env}
    if sys.platform == "win32":
        popen_kwargs["creationflags"] = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
    else:
        popen_kwargs["start_new_session"] = True
    proc = subprocess.Popen(command, **popen_kwargs)  # type: ignore[arg-type]
    try:
        return int(proc.wait(timeout=timeout_s))
    except subprocess.TimeoutExpired:
        print(
            f"[spark-bdd] ERROR: BDD suite timed out after {timeout_s:.1f}s; terminating process group",
            file=sys.stderr,
            flush=True,
        )
        terminate_process(proc)
        return 124
    finally:
        terminate_process(proc)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Run the Draki Spark recorded E2E Behave suite")
    parser.add_argument("--shard", choices=config.SHARDS)
    parser.add_argument("--native", action="store_true", help="Run directly on the host")
    parser.add_argument("--skip-codegen", action="store_true")
    parser.add_argument("--skip-build", action="store_true")
    parser.add_argument("--artifacts-dir")
    parser.add_argument("--suite-timeout", type=float, default=None)
    args, extra = parser.parse_known_args(argv)
    del args.native

    if not args.skip_build:
        ensure_wasm_plugins()
        if not args.skip_codegen:
            codegen_devtools()
        cargo_build_spark()

    env = dict(os.environ)
    env["PYTHONUTF8"] = "1"
    env["PYTHONIOENCODING"] = "utf-8"
    env["PYTHONPATH"] = str(SRC) if not env.get("PYTHONPATH") else str(SRC) + os.pathsep + env["PYTHONPATH"]
    if not env.get("CI"):
        env.setdefault("SPARK_BDD_UPDATE_STATUS", "1")
    if args.artifacts_dir:
        env["SPARK_BDD_ARTIFACTS_DIR"] = args.artifacts_dir

    command = behave_command(args.shard, extra)
    if needs_xvfb():
        command = ["bash", str(BDD_ROOT / "docker" / "xvfb-run-bdd.sh"), *command]
    timeout_s = args.suite_timeout if args.suite_timeout is not None else suite_timeout_seconds(args.shard)
    print(f"[spark-bdd] {' '.join(command)} (timeout={timeout_s:.0f}s)", flush=True)
    return run_bounded_suite(command, cwd=BDD_ROOT, env=env, timeout_s=timeout_s)


if __name__ == "__main__":
    sys.exit(main())
