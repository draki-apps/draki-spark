#!/usr/bin/env python3
"""Render a Markdown summary of Spark BDD results and captured videos."""

from __future__ import annotations

import json
import os
import sys
from pathlib import Path


def build_summary(results_path: Path, platform_label: str) -> str:
    if not results_path.is_file():
        return f"### Spark BDD ({platform_label})\n\nNo `results.json` produced.\n"
    data = json.loads(results_path.read_text(encoding="utf-8"))
    rows = [row for row in data.values() if isinstance(row, dict)] if isinstance(data, dict) else []
    if not rows:
        return f"### Spark BDD ({platform_label})\n\nEmpty `results.json`.\n"
    by_shard: dict[str, list[dict[str, object]]] = {}
    for row in rows:
        by_shard.setdefault(str(row.get("shard") or "unknown"), []).append(row)
    lines = [
        f"### Spark BDD ({platform_label})",
        "",
        "| Shard | Passed | Failed | Videos | Duration |",
        "| --- | ---: | ---: | ---: | ---: |",
    ]
    for shard in sorted(by_shard):
        shard_rows = by_shard[shard]
        passed = sum(1 for row in shard_rows if row.get("passed"))
        failed = len(shard_rows) - passed
        videos = sum(1 for row in shard_rows if row.get("video_rel"))
        duration = sum(float(row.get("duration_s") or 0) for row in shard_rows)
        lines.append(f"| `{shard}` | {passed}/{len(shard_rows)} | {failed} | {videos} | {duration:.1f}s |")
    failures = [row for row in rows if not row.get("passed")]
    if failures:
        lines.extend(["", "#### Failures", ""])
        for row in failures:
            headline = str(row.get("error") or "unknown failure").splitlines()[0]
            lines.append(f"- **{row.get('scenario')}**: `{headline}`")
    lines.append("")
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    args = list(sys.argv[1:] if argv is None else argv)
    results_path = Path(args[0]) if args else Path("tests/bdd/.tmp/results.json")
    platform_label = args[1] if len(args) > 1 else os.environ.get("RUNNER_OS", "local")
    summary = build_summary(results_path, platform_label)
    print(summary)
    summary_file = os.environ.get("GITHUB_STEP_SUMMARY", "").strip()
    if summary_file:
        with Path(summary_file).open("a", encoding="utf-8") as handle:
            handle.write(summary)
    return 0


if __name__ == "__main__":
    sys.exit(main())
