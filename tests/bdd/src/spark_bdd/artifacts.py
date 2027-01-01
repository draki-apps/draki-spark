"""Per-scenario videos, traces, screenshots, logs, and the HTML review dashboard."""

from __future__ import annotations

import html
import json
import shutil
from dataclasses import asdict, dataclass
from pathlib import Path

VIDEOS_DIR = "videos"
TRACES_DIR = "traces"
SUCCESS_SUBDIR = "success"
FAILED_SUBDIR = "failed"
MANIFEST_FILE = "results.json"
REVIEW_HTML = "review.html"


def scenario_slug(name: str) -> str:
    slug = "".join(char if char.isalnum() or char in "-_" else "_" for char in name)
    return slug[:80] or "scenario"


@dataclass
class ScenarioRecord:
    feature: str
    scenario: str
    shard: str
    platform: str
    passed: bool
    duration_s: float
    frame_count: int
    click_count: int
    event_count: int
    video_rel: str | None
    trace_rel: str | None
    screenshot_rel: str | None
    log_rel: str | None
    error: str | None = None


class ScenarioArtifacts:
    """Owns the on-disk paths for one scenario's recording."""

    def __init__(self, root: Path, *, feature: str, scenario: str) -> None:
        self.root = root
        self.feature = feature
        self.scenario = scenario
        self.slug = scenario_slug(scenario)

    def log_path(self) -> Path:
        path = self.root / "logs" / f"{self.slug}.log"
        path.parent.mkdir(parents=True, exist_ok=True)
        return path

    def screenshot_path(self) -> Path:
        path = self.root / f"failure_{self.slug}.png"
        path.parent.mkdir(parents=True, exist_ok=True)
        return path

    def video_path(self, *, passed: bool) -> Path:
        sub = SUCCESS_SUBDIR if passed else FAILED_SUBDIR
        path = self.root / VIDEOS_DIR / sub / f"{self.slug}.mp4"
        path.parent.mkdir(parents=True, exist_ok=True)
        return path

    def trace_path(self, *, passed: bool) -> Path:
        sub = SUCCESS_SUBDIR if passed else FAILED_SUBDIR
        path = self.root / TRACES_DIR / sub / f"{self.slug}.draki-trace.json"
        path.parent.mkdir(parents=True, exist_ok=True)
        return path

    def route_video(self, source: Path, *, passed: bool) -> Path:
        """Move `source` into `videos/success/<slug>.mp4` or `videos/failed/<slug>.mp4`."""
        opposite = FAILED_SUBDIR if passed else SUCCESS_SUBDIR
        stale = self.root / VIDEOS_DIR / opposite / f"{self.slug}.mp4"
        if stale.exists() and stale.resolve() != source.resolve():
            stale.unlink()
        destination = self.video_path(passed=passed)
        if source.resolve() != destination.resolve():
            shutil.move(str(source), destination)
        return destination

    def drop_previous(self) -> None:
        for folder, suffix in ((VIDEOS_DIR, ".mp4"), (TRACES_DIR, ".draki-trace.json")):
            for sub in (SUCCESS_SUBDIR, FAILED_SUBDIR):
                candidate = self.root / folder / sub / f"{self.slug}{suffix}"
                if candidate.exists():
                    candidate.unlink()
        screenshot = self.root / f"failure_{self.slug}.png"
        if screenshot.exists():
            screenshot.unlink()

    def record_result(self, record: ScenarioRecord) -> None:
        manifest_path = self.root / MANIFEST_FILE
        entries: dict[str, dict[str, object]] = {}
        if manifest_path.exists():
            try:
                loaded = json.loads(manifest_path.read_text(encoding="utf-8"))
                if isinstance(loaded, dict):
                    entries = loaded
            except json.JSONDecodeError:
                entries = {}
        entries[f"{record.feature}::{record.scenario}"] = asdict(record)
        manifest_path.parent.mkdir(parents=True, exist_ok=True)
        manifest_path.write_text(json.dumps(entries, indent=2, sort_keys=True), encoding="utf-8")


def generate_review_html(artifacts_root: Path) -> Path:
    """Write a self-contained HTML5 dashboard for the captured MP4s."""
    manifest_path = artifacts_root / MANIFEST_FILE
    entries: dict[str, dict[str, object]] = {}
    if manifest_path.exists():
        loaded = json.loads(manifest_path.read_text(encoding="utf-8"))
        if isinstance(loaded, dict):
            entries = loaded
    rows = list(entries.values())
    total = len(rows)
    passed = sum(1 for row in rows if row.get("passed"))
    failed = total - passed
    cards = [_render_card(row) for row in sorted(rows, key=_row_sort_key)]
    body = "".join(cards) or '<p class="meta">No scenario recordings yet.</p>'
    document = _REVIEW_TEMPLATE.format(total=total, passed=passed, failed=failed, body=body)
    destination = artifacts_root / REVIEW_HTML
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text(document, encoding="utf-8")
    return destination


def _row_sort_key(item: dict[str, object]) -> tuple[str, str]:
    return (str(item.get("feature")), str(item.get("scenario")))


def _render_card(row: dict[str, object]) -> str:
    badge = '<span class="badge pass">PASS</span>' if row.get("passed") else '<span class="badge fail">FAIL</span>'
    video = row.get("video_rel")
    if video:
        src = html.escape(str(video))
        media = f'<video controls preload="metadata" playsinline src="{src}"></video>'
    else:
        media = '<div class="no-video">No video captured</div>'
    links: list[str] = []
    for key, label in (("trace_rel", "Trace"), ("screenshot_rel", "Failure PNG"), ("log_rel", "App log")):
        target = row.get(key)
        if target:
            links.append(f'<a href="{html.escape(str(target))}">{label}</a>')
    error = str(row.get("error") or "")
    error_block = f'<pre class="err">{html.escape(error)}</pre>' if error else ""
    meta = (
        f"{float(row.get('duration_s') or 0):.1f}s · "
        f"{int(row.get('frame_count') or 0)} frames · "
        f"{html.escape(str(row.get('platform') or ''))}"
    )
    feat = html.escape(str(row.get("feature")))
    scen = html.escape(str(row.get("scenario")))
    return (
        '<section class="card">'
        f'<div class="card-hdr"><span class="feat">{feat}</span>'
        f"<h2>{scen}</h2>{badge}</div>"
        f'{media}<p class="meta">{meta}</p>'
        f'<p class="links">{" · ".join(links)}</p>{error_block}</section>'
    )


_REVIEW_TEMPLATE = """<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<title>Draki Spark BDD Review</title>
<style>
  :root {{ color-scheme: dark; }}
  body {{ margin: 0; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
          background: #0b0f17; color: #e2e8f0; padding: 24px 32px; }}
  header {{ display: flex; justify-content: space-between; align-items: baseline;
            border-bottom: 1px solid #1e293b; padding-bottom: 16px; margin-bottom: 24px; }}
  h1 {{ margin: 0; font-size: 22px; }}
  h2 {{ margin: 4px 0 0; font-size: 17px; }}
  .summary {{ color: #94a3b8; font-size: 14px; }}
  .summary strong.ok {{ color: #34d399; }}
  .summary strong.bad {{ color: #f87171; }}
  .card {{ background: #111827; border: 1px solid #1f2937; border-radius: 14px; padding: 18px;
           margin-bottom: 20px; }}
  .card-hdr {{ margin-bottom: 12px; }}
  .feat {{ font-size: 12px; color: #38bdf8; font-family: ui-monospace, monospace; }}
  .badge {{ float: right; font-size: 11px; font-weight: 700; padding: 2px 8px; border-radius: 999px; }}
  .badge.pass {{ background: rgba(16, 185, 129, 0.2); color: #34d399; }}
  .badge.fail {{ background: rgba(239, 68, 68, 0.2); color: #f87171; }}
  video {{ width: 100%; max-width: 960px; border-radius: 8px; background: #000;
           border: 1px solid #334155; }}
  .no-video {{ height: 140px; display: flex; align-items: center; justify-content: center;
               background: #020617; border-radius: 8px; color: #64748b; }}
  .meta, .links {{ font-size: 12px; color: #94a3b8; }}
  .links a {{ color: #38bdf8; text-decoration: none; }}
  .err {{ white-space: pre-wrap; color: #fca5a5; background: #1f1115; border: 1px solid #7f1d1d;
          border-radius: 6px; padding: 8px; font-size: 11px; }}
</style>
</head>
<body>
<header>
  <h1>Draki Spark BDD Review</h1>
  <p class="summary">Runs: <strong>{total}</strong> · <strong class="ok">{passed} passed</strong>
  · <strong class="bad">{failed} failed</strong></p>
</header>
{body}
</body>
</html>
"""
